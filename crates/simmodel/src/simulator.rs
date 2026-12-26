use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use rayon::prelude::*;

use crate::charm_appraiser::{is_left_upper, upper_info_for};
use crate::charm_import::{parse_charms, CharmImport};
use crate::config::{LogicConfig, ViewConfig};
use crate::error::{SimError, SimResult};
use crate::file_operation::*;
use crate::model::*;
use crate::searcher::{CharmTrial, Searcher, SkillProbe};

pub struct Simulator {
    pub masters: Masters,
    pub logic: LogicConfig,
    pub view: ViewConfig,
    pub file: FileOperation,
    // Holds the equipment it started with, so it is dropped when some of it is removed.
    searcher: Option<Searcher>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CharmReplaceSummary {
    pub removed_my_sets: usize,
    pub removed_cludes: usize,
}

impl Simulator {
    pub fn load(root: impl Into<PathBuf>) -> SimResult<Simulator> {
        let root = root.into();
        let logic = LogicConfig::load(&root.join("conf").join("LogicConfig.csv"))?;
        let view = ViewConfig::load(&root.join("conf").join("viewConfig.csv"))?;
        let file = FileOperation::new(root, logic.clone());
        let masters = load_masters(&file, &logic)?;
        Ok(Simulator {
            masters,
            logic,
            view,
            file,
            searcher: None,
        })
    }

    pub fn is_best_charm_search(&self) -> bool {
        self.searcher
            .as_ref()
            .map(|searcher| searcher.condition.is_best_charm_search)
            .unwrap_or(false)
    }

    pub fn add_exclude(&mut self, name: &str) -> SimResult<Option<Clude>> {
        let equip = match self.masters.get_equip_by_name(name) {
            Some(equip) => equip.clone(),
            None => return Ok(None),
        };
        if equip.kind == EquipKind::Weapon && equip.weapon_type == WeaponType::None {
            return Ok(None);
        }
        let mut cludes = self.masters.cludes.clone();
        for clude in &mut cludes {
            if clude.name == equip.name {
                clude.kind = CludeKind::Exclude;
            }
        }
        if !cludes.iter().any(|clude| clude.name == equip.name) {
            cludes.push(Clude {
                name: equip.name.clone(),
                kind: CludeKind::Exclude,
            });
        }
        let result = cludes
            .iter()
            .find(|clude| clude.name == equip.name)
            .cloned();
        self.commit_cludes(cludes)?;
        Ok(result)
    }

    pub fn add_include(&mut self, name: &str) -> SimResult<Option<Clude>> {
        let equip = match self.masters.get_equip_by_name(name) {
            Some(equip) => equip.clone(),
            None => return Ok(None),
        };
        if equip.kind == EquipKind::Deco || equip.kind == EquipKind::Weapon {
            return Ok(None);
        }
        // Only one include per part, and stale includes are dropped, all in one save.
        let mut cludes: Vec<Clude> = self
            .masters
            .cludes
            .iter()
            .filter(|clude| {
                clude.kind == CludeKind::Exclude
                    || self
                        .masters
                        .get_equip_by_name(&clude.name)
                        .map(|old| old.kind != equip.kind)
                        .unwrap_or(false)
            })
            .cloned()
            .collect();
        for clude in &mut cludes {
            if clude.name == equip.name {
                clude.kind = CludeKind::Include;
            }
        }
        if !cludes.iter().any(|clude| clude.name == equip.name) {
            cludes.push(Clude {
                name: equip.name.clone(),
                kind: CludeKind::Include,
            });
        }
        let result = cludes
            .iter()
            .find(|clude| clude.name == equip.name)
            .cloned();
        self.file.save_clude_csv(&cludes)?;
        self.masters.cludes = cludes;
        Ok(result)
    }

    fn commit_cludes(&mut self, cludes: Vec<Clude>) -> SimResult<()> {
        self.file.save_clude_csv(&cludes)?;
        self.masters.cludes = cludes;
        Ok(())
    }

    pub fn delete_clude(&mut self, name: &str) -> SimResult<()> {
        self.commit_cludes(self.cludes_without(name))
    }

    fn cludes_without(&self, name: &str) -> Vec<Clude> {
        let cludes = self.masters.cludes.iter();
        cludes.filter(|clude| clude.name != name).cloned().collect()
    }

    pub fn delete_all_clude(&mut self) -> SimResult<()> {
        self.commit_cludes(Vec::new())
    }

    pub fn delete_all_armor_clude(&mut self) -> SimResult<()> {
        let cludes: Vec<Clude> = self
            .masters
            .cludes
            .iter()
            .filter(|clude| {
                self.masters
                    .get_equip_by_name(&clude.name)
                    .map(|equip| equip.kind == EquipKind::Weapon)
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        self.commit_cludes(cludes)
    }

    pub fn delete_all_weapon_clude(&mut self) -> SimResult<()> {
        let cludes: Vec<Clude> = self
            .masters
            .cludes
            .iter()
            .filter(|clude| {
                self.masters
                    .get_equip_by_name(&clude.name)
                    .map(|equip| equip.kind != EquipKind::Weapon)
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        self.commit_cludes(cludes)
    }

    pub fn add_my_set(&mut self, mut set: EquipSet) -> SimResult<Option<EquipSet>> {
        if !set.charm.name.is_empty()
            && !self
                .masters
                .charms
                .iter()
                .chain(self.masters.additional_charms.iter())
                .any(|c| c.name == set.charm.name)
        {
            return Ok(None);
        }
        if !set.weapon.name.is_empty()
            && !self
                .masters
                .weapons
                .iter()
                .chain(self.masters.artians.iter())
                .any(|w| w.name == set.weapon.name)
        {
            return Ok(None);
        }
        if set.name.is_empty() {
            set.name = self.logic.default_my_set_name.clone();
        }
        let mut my_sets = self.masters.my_sets.clone();
        my_sets.push(set.clone());
        self.commit_my_sets(my_sets)?;
        Ok(Some(set))
    }

    pub fn delete_my_set_at(&mut self, index: usize) -> SimResult<()> {
        if index >= self.masters.my_sets.len() {
            return Ok(());
        }
        let mut my_sets = self.masters.my_sets.clone();
        my_sets.remove(index);
        self.commit_my_sets(my_sets)
    }

    pub fn move_my_set(&mut self, drop_index: usize, target_index: usize) -> SimResult<()> {
        let count = self.masters.my_sets.len();
        if drop_index >= count || target_index >= count || drop_index == target_index {
            return Ok(());
        }
        let mut my_sets = self.masters.my_sets.clone();
        let set = my_sets.remove(drop_index);
        my_sets.insert(target_index, set);
        self.commit_my_sets(my_sets)
    }

    pub fn change_name_of_my_set(&mut self, name: &str, index: usize) -> SimResult<()> {
        if name.is_empty() || index >= self.masters.my_sets.len() {
            return Ok(());
        }
        if self.masters.my_sets[index].name == name {
            return Ok(());
        }
        let mut my_sets = self.masters.my_sets.clone();
        my_sets[index].name = name.to_string();
        self.commit_my_sets(my_sets)
    }

    fn commit_my_sets(&mut self, my_sets: Vec<EquipSet>) -> SimResult<()> {
        let charms = self.masters.additional_charms.clone();
        let artians = self.masters.artians.clone();
        self.commit_all(charms, artians, my_sets, self.masters.cludes.clone())
    }

    // These files refer to each other, so they are saved together: when one cannot
    // be written the others get their old bytes back.
    fn commit_all(
        &mut self,
        charms: Vec<Equipment>,
        artians: Vec<Equipment>,
        my_sets: Vec<EquipSet>,
        cludes: Vec<Clude>,
    ) -> SimResult<()> {
        let file = &self.file;
        let masters = &mut self.masters;
        let before = [ADDITIONAL_CHARM_CSV, ARTIAN_CSV, MY_SET_CSV, CLUDE_CSV].map(|name| {
            let path = file.root.join(name);
            let bytes = std::fs::read(&path);
            (path, bytes)
        });
        let saved = file
            .save_additional_charm_csv(&charms, &my_sets)
            .and_then(|_| file.save_artian_csv(&artians, &my_sets))
            .and_then(|_| file.save_my_set_csv(&my_sets))
            .and_then(|_| file.save_clude_csv(&cludes));
        if let Err(error) = saved {
            for (path, bytes) in before {
                let _ = match bytes {
                    Ok(bytes) => write_atomic(&path, &bytes),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        std::fs::remove_file(&path)
                    }
                    Err(error) => Err(error),
                };
            }
            return Err(error);
        }
        masters.additional_charms = charms;
        masters.artians = artians;
        masters.my_sets = my_sets;
        masters.cludes = cludes;
        Ok(())
    }

    pub fn take_searcher(&mut self) -> Option<Searcher> {
        self.searcher.take()
    }

    pub fn adopt_searcher(&mut self, searcher: Searcher) -> Vec<EquipSet> {
        let result = searcher.result_sets.clone();
        self.searcher = Some(searcher);
        result
    }

    pub fn current_condition(&self) -> Option<SearchCondition> {
        self.searcher
            .as_ref()
            .map(|searcher| searcher.condition.clone())
    }

    pub fn update_recent_skill(&mut self, skills: &[Skill]) -> SimResult<()> {
        let mut new_names: Vec<String> = Vec::new();
        for skill in skills {
            new_names.push(skill.name.clone());
        }
        for old_name in &self.masters.recent_skill_names {
            if self.logic.max_recent_skill_count <= new_names.len() as i32 {
                break;
            }
            if !new_names.iter().any(|name| name == old_name) {
                new_names.push(old_name.clone());
            }
        }
        self.file.save_recent_skill_csv(&new_names)?;
        self.masters.recent_skill_names = new_names;
        Ok(())
    }

    pub fn add_my_condition(&mut self, condition: SearchCondition) -> SimResult<()> {
        let mut conditions = self.masters.my_conditions.clone();
        conditions.push(condition);
        self.file.save_my_condition_csv(&conditions)?;
        self.masters.my_conditions = conditions;
        Ok(())
    }

    pub fn delete_my_condition_at(&mut self, index: usize) -> SimResult<()> {
        if index >= self.masters.my_conditions.len() {
            return Ok(());
        }
        let mut conditions = self.masters.my_conditions.clone();
        conditions.remove(index);
        self.file.save_my_condition_csv(&conditions)?;
        self.masters.my_conditions = conditions;
        Ok(())
    }

    pub fn change_name_of_my_condition(&mut self, name: &str, index: usize) -> SimResult<()> {
        if name.is_empty() || index >= self.masters.my_conditions.len() {
            return Ok(());
        }
        if self.masters.my_conditions[index].disp_name.as_deref() == Some(name) {
            return Ok(());
        }
        let mut conditions = self.masters.my_conditions.clone();
        conditions[index].disp_name = Some(name.to_string());
        self.file.save_my_condition_csv(&conditions)?;
        self.masters.my_conditions = conditions;
        Ok(())
    }

    pub fn save_deco_count(&mut self, deco_name: &str, count: i32) -> SimResult<()> {
        if count < 0 || !self.masters.decos.iter().any(|d| d.name == deco_name) {
            return Ok(());
        }
        let mut decos = self.masters.decos.to_vec();
        for deco in &mut decos {
            if deco.name == deco_name {
                deco.deco_count = count;
            }
        }
        self.file.save_deco_count_json(&decos)?;
        self.masters.decos = Arc::new(decos);
        Ok(())
    }

    pub fn set_all_deco_count(&mut self, count: i32) -> SimResult<()> {
        if count < 0 {
            return Ok(());
        }
        let mut decos = self.masters.decos.to_vec();
        for deco in &mut decos {
            deco.deco_count = count;
        }
        self.file.save_deco_count_json(&decos)?;
        self.masters.decos = Arc::new(decos);
        Ok(())
    }

    pub fn add_charm(&mut self, charm: Equipment) -> SimResult<()> {
        if self
            .masters
            .additional_charms
            .iter()
            .any(|c| c.name == charm.name)
        {
            return Ok(());
        }
        if let Some(name) = duplicate_skill_name(&charm) {
            return Err(SimError(format!("スキル {} が重複しています。", name)));
        }
        let mut charms = self.masters.additional_charms.clone();
        if self.logic.use_calc_upper_charm {
            let decos = &self.masters.decos;
            // The added charm's own upper is searched against the old list, and
            // each existing charm only needs a pair check against the addition,
            // not a re-search over the whole list.
            let added_upper = upper_info_for(decos, &charm, &charms)?;
            let mut added = charm;
            added.upper = added_upper;
            for old in charms.iter_mut() {
                if !is_left_upper(decos, &added, old)? {
                    continue;
                }
                let mutual = is_left_upper(decos, old, &added)?;
                let strict = !mutual;
                let replace = match &old.upper {
                    None => true,
                    Some(_) => strict,
                };
                if replace {
                    old.upper = Some(UpperInfo {
                        name: added.name.clone(),
                        disp_name: added.disp_name().to_string(),
                        is_full_upper: strict,
                    });
                }
            }
            charms.push(added);
        } else {
            charms.push(charm);
        }
        self.file
            .save_additional_charm_csv(&charms, &self.masters.my_sets)?;
        self.masters.additional_charms = charms;
        Ok(())
    }

    pub fn read_charms(&self, text: &str) -> SimResult<CharmImport> {
        let charms = parse_charms(
            text,
            self.masters.skill_lookup(),
            self.logic.max_charm_skill_count,
            self.logic.max_slot_size,
        )?;
        let mut unknown_skills: Vec<String> = Vec::new();
        for skill in charms.iter().flat_map(|charm| &charm.skills) {
            if !self.masters.is_skill_name(&skill.name) && !unknown_skills.contains(&skill.name) {
                unknown_skills.push(skill.name.clone());
            }
        }
        Ok(CharmImport {
            charms,
            unknown_skills,
        })
    }

    pub fn replace_charms(&mut self, mut charms: Vec<Equipment>) -> SimResult<CharmReplaceSummary> {
        for charm in &charms {
            if let Some(name) = duplicate_skill_name(charm) {
                return Err(SimError(format!("スキル {} が重複しています。", name)));
            }
        }
        let referenced_names: HashSet<String> = self
            .masters
            .my_sets
            .iter()
            .map(|set| set.charm.name.clone())
            .chain(self.masters.cludes.iter().map(|clude| clude.name.clone()))
            .collect();
        preserve_imported_charm_names(
            &self.masters.additional_charms,
            &mut charms,
            &referenced_names,
        );
        let uppers = calc_charm_uppers(&self.masters.decos, &charms, &self.logic)?;
        for (charm, upper) in charms.iter_mut().zip(uppers) {
            charm.upper = upper;
        }

        let imported_names: HashSet<String> =
            charms.iter().map(|charm| charm.name.clone()).collect();
        let removed_names: HashSet<String> = self
            .masters
            .additional_charms
            .iter()
            .filter(|charm| !imported_names.contains(&charm.name))
            .map(|charm| charm.name.clone())
            .collect();
        let mut my_sets = self.masters.my_sets.clone();
        let old_my_set_count = my_sets.len();
        my_sets.retain(|set| !removed_names.contains(&set.charm.name));
        let mut cludes = self.masters.cludes.clone();
        let old_clude_count = cludes.len();
        cludes.retain(|clude| !removed_names.contains(&clude.name));

        let summary = CharmReplaceSummary {
            removed_my_sets: old_my_set_count - my_sets.len(),
            removed_cludes: old_clude_count - cludes.len(),
        };
        self.commit_all(charms, self.masters.artians.clone(), my_sets, cludes)?;
        self.searcher = None;
        Ok(summary)
    }

    pub fn delete_charm(&mut self, name: &str) -> SimResult<()> {
        if !self
            .masters
            .additional_charms
            .iter()
            .any(|c| c.name == name)
        {
            return Ok(());
        }
        let mut charms: Vec<Equipment> = self
            .masters
            .additional_charms
            .iter()
            .filter(|c| c.name != name)
            .cloned()
            .collect();
        let my_sets: Vec<EquipSet> = self
            .masters
            .my_sets
            .iter()
            .filter(|set| set.charm.name != name)
            .cloned()
            .collect();
        if self.logic.use_calc_upper_charm {
            let decos = &self.masters.decos;
            // Only charms that named the deleted one need a fresh upper search.
            for index in 0..charms.len() {
                if charms[index].upper.as_ref().map(|u| u.name.as_str()) != Some(name) {
                    continue;
                }
                let (before, rest) = charms.split_at_mut(index);
                let (charm, after) = rest.split_first_mut().unwrap();
                let candidates: Vec<Equipment> =
                    before.iter().chain(after.iter()).cloned().collect();
                charm.upper = upper_info_for(decos, charm, &candidates)?;
            }
        }
        let cludes = self.cludes_without(name);
        self.commit_all(charms, self.masters.artians.clone(), my_sets, cludes)?;
        self.searcher = None;
        Ok(())
    }

    pub fn move_charm(&mut self, drop_index: usize, target_index: usize) -> SimResult<()> {
        let count = self.masters.additional_charms.len();
        if drop_index >= count || target_index >= count || drop_index == target_index {
            return Ok(());
        }
        let mut charms = self.masters.additional_charms.clone();
        let charm = charms.remove(drop_index);
        charms.insert(target_index, charm);
        self.file
            .save_additional_charm_csv(&charms, &self.masters.my_sets)?;
        self.masters.additional_charms = charms;
        Ok(())
    }

    pub fn add_artian(&mut self, artian: Equipment) -> SimResult<()> {
        if self.masters.artians.iter().any(|a| a.name == artian.name) {
            return Ok(());
        }
        if let Some(name) = duplicate_skill_name(&artian) {
            return Err(SimError(format!("スキル {} が重複しています。", name)));
        }
        let mut artians = self.masters.artians.clone();
        artians.push(artian);
        self.file.save_artian_csv(&artians, &self.masters.my_sets)?;
        self.masters.artians = artians;
        Ok(())
    }

    pub fn delete_artian(&mut self, name: &str) -> SimResult<()> {
        if !self.masters.artians.iter().any(|a| a.name == name) {
            return Ok(());
        }
        let artians: Vec<Equipment> = self
            .masters
            .artians
            .iter()
            .filter(|a| a.name != name)
            .cloned()
            .collect();
        let my_sets: Vec<EquipSet> = self
            .masters
            .my_sets
            .iter()
            .filter(|set| set.weapon.name != name)
            .cloned()
            .collect();
        let charms = self.masters.additional_charms.clone();
        self.commit_all(charms, artians, my_sets, self.cludes_without(name))?;
        self.searcher = None;
        Ok(())
    }

    pub fn move_artian(&mut self, drop_index: usize, target_index: usize) -> SimResult<()> {
        let count = self.masters.artians.len();
        if drop_index >= count || target_index >= count || drop_index == target_index {
            return Ok(());
        }
        let mut artians = self.masters.artians.clone();
        let artian = artians.remove(drop_index);
        artians.insert(target_index, artian);
        self.file.save_artian_csv(&artians, &self.masters.my_sets)?;
        self.masters.artians = artians;
        Ok(())
    }
}

fn duplicate_skill_name(equip: &Equipment) -> Option<&str> {
    let mut seen = HashSet::new();
    equip
        .skills
        .iter()
        .find(|skill| !seen.insert(skill.name.as_str()))
        .map(|skill| skill.name.as_str())
}

type CharmIdentity = (Vec<(String, i32)>, Vec<(i32, i32)>);

fn charm_identity(charm: &Equipment) -> CharmIdentity {
    let mut skills = charm
        .skills
        .iter()
        .map(|skill| (skill.name.clone(), skill.level))
        .collect::<Vec<_>>();
    skills.sort();
    let mut slots = [
        (charm.slot1, charm.slot_type1),
        (charm.slot2, charm.slot_type2),
        (charm.slot3, charm.slot_type3),
    ]
    .into_iter()
    .filter(|(size, _)| *size > 0)
    .collect::<Vec<_>>();
    slots.sort();
    (skills, slots)
}

fn preserve_imported_charm_names(
    existing: &[Equipment],
    imported: &mut [Equipment],
    referenced: &HashSet<String>,
) {
    let mut names: HashMap<CharmIdentity, VecDeque<String>> = HashMap::new();
    for charm in existing {
        names
            .entry(charm_identity(charm))
            .or_default()
            .push_back(charm.name.clone());
    }
    for candidates in names.values_mut() {
        let mut ordered = candidates.iter().cloned().collect::<Vec<_>>();
        ordered.sort_by_key(|name| !referenced.contains(name));
        *candidates = ordered.into_iter().collect();
    }
    for charm in imported {
        if let Some(candidates) = names.get_mut(&charm_identity(charm)) {
            if let Some(name) = candidates.pop_front() {
                charm.name = name;
            }
        }
    }
}

fn calc_charm_uppers(
    decos: &[Equipment],
    charms: &[Equipment],
    logic: &LogicConfig,
) -> SimResult<Vec<Option<UpperInfo>>> {
    if !logic.use_calc_upper_charm {
        return Ok(vec![None; charms.len()]);
    }
    let compute = || {
        charms
            .par_iter()
            .map(|charm| upper_info_for(decos, charm, charms))
            .collect::<SimResult<Vec<Option<UpperInfo>>>>()
    };
    run_parallel(logic, compute)
}

fn run_parallel<T: Send>(
    logic: &LogicConfig,
    run: impl FnOnce() -> SimResult<T> + Send,
) -> SimResult<T> {
    match logic.max_degree_of_parallelism {
        n if n > 0 => {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(n as usize)
                .build()
                .map_err(|error| SimError(error.to_string()))?;
            pool.install(run)
        }
        _ => run(),
    }
}

fn load_masters(file: &FileOperation, logic: &LogicConfig) -> SimResult<Masters> {
    let mut masters = Masters::default();
    masters.def_upgrades = file.load_def_upgrade_csv()?;
    let raw_skills = file.load_skill_csv()?;
    let raw_lookup = SkillLookup::new(&raw_skills);
    let heads = file.load_equip_csv(
        HEAD_CSV,
        EquipKind::Head,
        Some(&masters.def_upgrades),
        &raw_lookup,
    )?;
    let bodys = file.load_equip_csv(
        BODY_CSV,
        EquipKind::Body,
        Some(&masters.def_upgrades),
        &raw_lookup,
    )?;
    let arms = file.load_equip_csv(
        ARM_CSV,
        EquipKind::Arm,
        Some(&masters.def_upgrades),
        &raw_lookup,
    )?;
    let waists = file.load_equip_csv(
        WAIST_CSV,
        EquipKind::Waist,
        Some(&masters.def_upgrades),
        &raw_lookup,
    )?;
    let legs = file.load_equip_csv(
        LEG_CSV,
        EquipKind::Leg,
        Some(&masters.def_upgrades),
        &raw_lookup,
    )?;
    let charms = file.load_equip_csv(CHARM_CSV, EquipKind::Charm, None, &raw_lookup)?;
    let decos = file.load_deco_csv(&raw_lookup)?;
    let weapons = file.load_weapon_csv(&raw_lookup)?;

    let mut used_names: HashMap<&str, ()> = HashMap::new();
    for equip in weapons
        .iter()
        .chain(heads.iter())
        .chain(bodys.iter())
        .chain(arms.iter())
        .chain(waists.iter())
        .chain(legs.iter())
        .chain(charms.iter())
        .chain(decos.iter())
    {
        for skill in &equip.skills {
            used_names.insert(skill.name.as_str(), ());
        }
    }
    let filtered_skills: Vec<Skill> = raw_skills
        .iter()
        .filter(|skill| used_names.contains_key(skill.name.as_str()))
        .cloned()
        .collect();
    masters.set_skills(filtered_skills);
    let lookup = masters.skill_lookup().clone();

    masters.heads = Arc::new(heads);
    masters.bodys = Arc::new(bodys);
    masters.arms = Arc::new(arms);
    masters.waists = Arc::new(waists);
    masters.legs = Arc::new(legs);
    masters.charms = charms;
    masters.decos = Arc::new(decos);
    masters.weapons = weapons;

    masters.shining_charm_combos = file.load_shining_charm_combo_csv()?;
    masters.shining_charm_groups = file.load_shining_charm_group_csv(&lookup)?;

    file.make_save_folder()?;
    masters.additional_charms = file.load_additional_charm_csv(&lookup)?;
    masters.artians = file.load_artian_csv(&lookup)?;
    masters.cludes = file.load_clude_csv()?;
    masters.recent_skill_names = file.load_recent_skill_csv()?;
    masters.my_conditions = file.load_my_condition_csv(&lookup)?;

    let mut all_equips: Vec<Equipment> = Vec::new();
    all_equips.extend(masters.weapons.iter().cloned());
    all_equips.extend(masters.artians.iter().cloned());
    all_equips.extend(masters.heads.iter().cloned());
    all_equips.extend(masters.bodys.iter().cloned());
    all_equips.extend(masters.arms.iter().cloned());
    all_equips.extend(masters.waists.iter().cloned());
    all_equips.extend(masters.legs.iter().cloned());
    all_equips.extend(masters.charms.iter().cloned());
    all_equips.extend(masters.additional_charms.iter().cloned());
    all_equips.extend(masters.decos.iter().cloned());
    masters.my_sets = file.load_my_set_csv(&all_equips)?;

    for condition in &mut masters.my_conditions {
        if let Some(weapon_name) = &condition.weapon_name {
            if let Some(artian) = masters.artians.iter().find(|a| a.name == *weapon_name) {
                condition.weapon_disp_name = Some(artian.disp_name().to_string());
            }
        }
    }

    let uppers = calc_charm_uppers(&masters.decos, &masters.additional_charms, logic)?;
    for (charm, upper) in masters.additional_charms.iter_mut().zip(uppers) {
        charm.upper = upper;
    }
    Ok(masters)
}

pub fn search_extra_skill_impl(
    masters: &Masters,
    logic: &LogicConfig,
    condition: &SearchCondition,
    cancel: &AtomicBool,
    progress: Option<&AtomicUsize>,
) -> SimResult<Vec<Skill>> {
    let probe = SkillProbe::new(condition, masters)?;
    let search = |skill: &Skill| {
        let known = condition.skills.iter().find(|s| s.name == skill.name);
        let mut levels = Vec::new();
        if !cancel.load(Ordering::Relaxed) && !known.is_some_and(|s| s.is_fixed) {
            // Levels that never activate (e.g. the gaps in a group or series
            // skill) are not offered.
            let start = known.map_or(1, |s| s.level.max(0) + 1);
            levels.extend((start..=skill.level).filter(|l| !skill.is_hide_level(Some(*l))));
            let highest = probe.highest(&skill.name, &levels, cancel);
            levels.retain(|level| highest.is_some_and(|highest| *level <= highest));
        }
        if let Some(progress) = progress {
            progress.fetch_add(1, Ordering::Relaxed);
        }
        levels
            .into_iter()
            .map(|level| masters.make_skill(&skill.name, level))
            .collect::<Vec<_>>()
    };
    let results: Vec<Vec<Skill>> = run_parallel(logic, || {
        Ok(masters.skills.par_iter().map(search).collect())
    })?;
    Ok(results.into_iter().flatten().collect())
}

pub fn search_charm_impl(
    masters: &Masters,
    logic: &LogicConfig,
    condition: &SearchCondition,
    cancel: &AtomicBool,
    progress: Option<&AtomicUsize>,
) -> SimResult<Vec<EquipSet>> {
    let target_charms =
        condition.make_related_charms(&masters.shining_charm_combos, &masters.shining_charm_groups);
    let mut condition = condition.copy_for_search();
    // The candidates replace the charms of the range, so none are made for it.
    condition.is_best_charm_search = false;
    let trial = CharmTrial::new(&condition, build_search_range(&condition, masters))?;
    run_parallel(logic, || {
        let enough: Vec<&Equipment> = target_charms
            .par_iter()
            .filter(|charm| {
                let enough = trial.is_enough(charm, cancel);
                if let Some(progress) = progress {
                    progress.fetch_add(1, Ordering::Relaxed);
                }
                enough
            })
            .collect();
        // Drop a charm when a lesser one already does the job. Of equivalent
        // charms the earlier one stays.
        let mut kept = Vec::new();
        for (index, charm) in enough.iter().enumerate() {
            let mut needed = true;
            for (other_index, other) in enough.iter().enumerate() {
                if index != other_index
                    && is_left_upper(&[], charm, other)?
                    && (index > other_index || !is_left_upper(&[], other, charm)?)
                {
                    needed = false;
                    break;
                }
            }
            if needed {
                kept.push(*charm);
            }
        }
        Ok(kept
            .par_iter()
            .filter_map(|charm| trial.best_set(charm, cancel))
            .collect())
    })
}
