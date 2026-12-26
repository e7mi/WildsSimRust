use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::{SimError, SimResult};
use crate::model::*;
use crate::solver::{Answer, Deco, Goal, Item, Model, Part, Solver, PARTS, SIZES, SLOT_ROWS};

const MAX_DECO_COUNT: i32 = 7;
// Seven parts with three slots each.
const MAX_SLOTS: i32 = 21;
// Numbers typed in or read from files are cut to this. It is far beyond any total
// in the game, and keeps the solver's sums inside its integers.
const MAX_VALUE: i32 = 10_000;
const WEAPON: usize = 0;
const CHARM: usize = 6;

pub struct Searcher {
    pub condition: SearchCondition,
    pub result_sets: Vec<EquipSet>,
    equips: Equips,
    solver: Solver,
}

impl Searcher {
    pub fn new(condition: SearchCondition, range: SearchRange) -> SimResult<Searcher> {
        let cludes = range.cludes.clone();
        let equips = Equips::new(range);
        equips.check()?;
        check_skills(&condition)?;
        let model = Layout::new(&condition, &equips, &cludes, Goal::Best).model(&equips);
        Ok(Searcher {
            condition,
            result_sets: Vec::new(),
            equips,
            solver: Solver::new(model, Goal::Best),
        })
    }

    // Adds up to `limit` results and tells whether every result was found.
    pub fn exec_search(&mut self, limit: i32, cancel: Option<&AtomicBool>) -> bool {
        // Match the C# behavior: a limit of zero or less adds no results.
        if limit <= 0 {
            return false;
        }
        let target = self.result_sets.len() + limit as usize;
        let stop = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
        while self.result_sets.len() < target {
            let Some(answer) = self.solver.next(stop) else {
                return self.solver.is_done();
            };
            let set = self
                .equips
                .make_set(&answer, self.condition.is_transcending);
            self.remove_duplicate_set(&set);
            self.result_sets.push(set);
        }
        false
    }

    fn remove_duplicate_set(&mut self, new_set: &EquipSet) {
        // The solver never repeats a set, so only one with an empty part can stand
        // for an earlier one.
        if new_set.existing_equips_without_decos().len() == PARTS {
            return;
        }
        self.result_sets.retain(|set| {
            !(is_duplicate_equip_name(&new_set.weapon.name, &set.weapon.name)
                && is_duplicate_equip_name(&new_set.head.name, &set.head.name)
                && is_duplicate_equip_name(&new_set.body.name, &set.body.name)
                && is_duplicate_equip_name(&new_set.arm.name, &set.arm.name)
                && is_duplicate_equip_name(&new_set.waist.name, &set.waist.name)
                && is_duplicate_equip_name(&new_set.leg.name, &set.leg.name)
                && is_duplicate_equip_name(&new_set.charm.name, &set.charm.name))
        });
    }
}

fn is_duplicate_equip_name(new_name: &str, old_name: &str) -> bool {
    new_name.trim().is_empty() || new_name == old_name
}

// Tries many charms on one condition. Everything but the charm is prepared once.
pub(crate) struct CharmTrial<'a> {
    condition: &'a SearchCondition,
    cludes: Vec<Clude>,
    equips: Equips,
    best: Model,
    exists: Model,
}

impl<'a> CharmTrial<'a> {
    pub fn new(condition: &'a SearchCondition, mut range: SearchRange) -> SimResult<Self> {
        range.charms.clear();
        let cludes = range.cludes.clone();
        let equips = Equips::new(range);
        equips.check()?;
        check_skills(condition)?;
        let model = |goal| Layout::new(condition, &equips, &cludes, goal).model(&equips);
        Ok(CharmTrial {
            best: model(Goal::Best),
            exists: model(Goal::Exists),
            condition,
            cludes,
            equips,
        })
    }

    pub fn is_enough(&self, charm: &Equipment, cancel: &AtomicBool) -> bool {
        self.run(charm, Goal::Exists, cancel).is_some()
    }

    pub fn best_set(&self, charm: &Equipment, cancel: &AtomicBool) -> Option<EquipSet> {
        let answer = self.run(charm, Goal::Best, cancel)?;
        let mut equips = self.equips.clone();
        equips.0[CHARM] = Arc::new(vec![charm.clone()]);
        Some(equips.make_set(&answer, self.condition.is_transcending))
    }

    fn run(&self, charm: &Equipment, goal: Goal, cancel: &AtomicBool) -> Option<Answer> {
        let layout = Layout::new(self.condition, &self.equips, &self.cludes, goal);
        let mut model = match goal {
            Goal::Best => self.best.clone(),
            Goal::Exists => self.exists.clone(),
        };
        model.parts[CHARM] = Arc::new(Part::new(vec![layout.item(0, charm)], goal));
        model.forced[CHARM] = true;
        Solver::new(model, goal).next(|| cancel.load(Ordering::Relaxed))
    }
}

// Finds how far one more skill can be raised on top of a condition. Only items
// that no other item beats for the condition, and items with the skill, matter.
pub(crate) struct SkillProbe<'a> {
    condition: &'a SearchCondition,
    masters: &'a Masters,
    cludes: Vec<Clude>,
    equips: Equips,
    front: [Vec<usize>; PARTS],
    with_skill: HashMap<String, Vec<(usize, usize)>>,
}

impl<'a> SkillProbe<'a> {
    pub fn new(condition: &'a SearchCondition, masters: &'a Masters) -> SimResult<Self> {
        let range = build_search_range(condition, masters);
        let cludes = range.cludes.clone();
        let equips = Equips::new(range);
        equips.check()?;
        check_skills(condition)?;
        let layout = Layout::new(condition, &equips, &cludes, Goal::Exists);
        let model = layout.model(&equips);
        let mut with_skill: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        for (part, list) in equips.0[..PARTS].iter().enumerate() {
            for id in layout.allowed(list).0 {
                for skill in &list[id].skills {
                    with_skill
                        .entry(skill.name.clone())
                        .or_default()
                        .push((part, id));
                }
            }
        }
        Ok(SkillProbe {
            condition,
            masters,
            front: model.parts.each_ref().map(|part| part.ids().collect()),
            cludes,
            equips,
            with_skill,
        })
    }

    // The highest of `levels` (ascending) that still has an answer. A lower level
    // never asks for more, so every level up to it has one too.
    pub fn highest(&self, name: &str, levels: &[i32], cancel: &AtomicBool) -> Option<i32> {
        let mut condition = self.condition.copy_for_search();
        condition.add_skill(&self.masters.make_skill(name, *levels.last()?));
        let row = condition.skills.iter().position(|s| s.name == name)?;
        let layout = Layout::new(&condition, &self.equips, &self.cludes, Goal::Exists);
        let forced = layout.forced(&self.equips);
        let mut ids = self.front.clone();
        for (part, id) in self.with_skill.get(name).into_iter().flatten() {
            if !ids[*part].contains(id) {
                ids[*part].push(*id);
            }
        }
        let mut items: Vec<Vec<Item>> = ids
            .iter()
            .zip(&self.equips.0)
            .map(|(ids, list)| ids.iter().map(|id| layout.item(*id, &list[*id])).collect())
            .collect();
        // The ideal charms and weapons depend on the skill under test.
        if condition.is_best_charm_search && !forced[CHARM] {
            let charms = condition.make_related_charms(
                &self.masters.shining_charm_combos,
                &self.masters.shining_charm_groups,
            );
            items[CHARM].extend(charms.iter().map(|charm| layout.item(0, charm)));
        }
        if condition.is_best_artian_search && !forced[WEAPON] {
            let artians = condition.make_related_artians();
            items[WEAPON].extend(artians.iter().map(|artian| layout.item(0, artian)));
        }
        let mut items = items.into_iter();
        let mut model = Model {
            parts: std::array::from_fn(|_| {
                Arc::new(Part::new(items.next().unwrap(), Goal::Exists))
            }),
            forced,
            ..layout.decos_only(&self.equips)
        };
        levels.iter().rev().copied().find(|level| {
            model.need[row] = *level;
            Solver::new(model.clone(), Goal::Exists)
                .next(|| cancel.load(Ordering::Relaxed))
                .is_some()
        })
    }
}

// Equipment by part, then the decos.
#[derive(Clone)]
struct Equips([Arc<Vec<Equipment>>; PARTS + 1]);

impl Equips {
    fn new(range: SearchRange) -> Equips {
        Equips([
            Arc::new(range.weapons),
            range.heads,
            range.bodys,
            range.arms,
            range.waists,
            range.legs,
            Arc::new(range.charms),
            range.decos,
        ])
    }

    fn check(&self) -> SimResult<()> {
        let mut names = HashSet::new();
        for equip in self.0.iter().flat_map(|list| list.iter()) {
            check_slots(equip)?;
            if !names.insert(equip.name.as_str()) {
                return Err(SimError(format!(
                    "装備名 {} が重複しています。",
                    equip.name
                )));
            }
        }
        for deco in self.0[PARTS].iter() {
            // The solver counts on every deco taking a slot and lowering nothing.
            if deco.slot1 == 0 || deco.skills.iter().any(|skill| skill.level < 0) {
                return Err(SimError(format!(
                    "装飾品 {} のスロットサイズかスキル値が不正です。",
                    deco.name
                )));
            }
        }
        Ok(())
    }

    fn make_set(&self, answer: &Answer, transcending: bool) -> EquipSet {
        let mut set = EquipSet::new();
        set.is_transcending = transcending;
        for (part, id) in &answer.items {
            let place = [
                &mut set.weapon,
                &mut set.head,
                &mut set.body,
                &mut set.arm,
                &mut set.waist,
                &mut set.leg,
                &mut set.charm,
            ];
            *place[*part] = self.0[*part][*id].clone();
        }
        let mut decos = answer.decos.clone();
        decos.sort_unstable();
        for (id, count) in decos {
            for _ in 0..count {
                set.decos.push(self.0[PARTS][id].clone());
            }
        }
        set.sort_decos();
        set
    }
}

pub(crate) fn check_slots(equip: &Equipment) -> SimResult<()> {
    for size in [equip.slot1, equip.slot2, equip.slot3] {
        if !(0..=SIZES as i32).contains(&size) {
            return Err(SimError(format!(
                "装備 {} のスロットサイズ {} が不正です。0 から 4 の範囲で指定してください。",
                equip.name, size
            )));
        }
    }
    Ok(())
}

fn check_skills(condition: &SearchCondition) -> SimResult<()> {
    let mut names = HashSet::new();
    for skill in &condition.skills {
        if !names.insert(skill.name.as_str()) {
            return Err(SimError(format!(
                "スキル {} が重複しています。",
                skill.name
            )));
        }
    }
    Ok(())
}

// How a condition maps to solver rows: skills, then upper limits, then stats.
struct Layout<'a> {
    condition: &'a SearchCondition,
    excluded: HashSet<&'a str>,
    included: HashSet<&'a str>,
    // A deco fixed by hand in clude.csv means exactly one: a skill only it has.
    fixed_decos: Vec<&'a str>,
    // Skill row and the highest total allowed for it.
    limits: Vec<(usize, i32)>,
    stats: [Option<i32>; 7],
    goal: Goal,
}

impl<'a> Layout<'a> {
    fn new(
        condition: &'a SearchCondition,
        equips: &'a Equips,
        cludes: &'a [Clude],
        goal: Goal,
    ) -> Layout<'a> {
        let names = |kind| {
            cludes
                .iter()
                .filter(move |clude| clude.kind == kind)
                .map(|clude| clude.name.as_str())
                .collect::<HashSet<_>>()
        };
        let included = names(CludeKind::Include);
        let decos = equips.0[PARTS].iter().map(|deco| deco.name.as_str());
        let fixed_decos: Vec<&str> = decos.filter(|name| included.contains(name)).collect();
        let skills = condition.skills.iter().enumerate();
        let mut limits: Vec<(usize, i32)> = skills
            .filter_map(|(row, skill)| Some((row, upper_level(skill)?)))
            .collect();
        limits.extend((0..fixed_decos.len()).map(|index| (condition.skills.len() + index, 1)));
        Layout {
            condition,
            excluded: names(CludeKind::Exclude),
            included,
            fixed_decos,
            limits,
            stats: [
                condition.def,
                condition.min_attack,
                condition.fire,
                condition.water,
                condition.thunder,
                condition.ice,
                condition.dragon,
            ],
            goal,
        }
    }

    // Usable items of one part, and whether the part has to be filled.
    fn allowed(&self, list: &[Equipment]) -> (Vec<usize>, bool) {
        let fixed = list
            .iter()
            .filter(|equip| self.included.contains(equip.name.as_str()))
            .count();
        // A nameless item cannot be shown or excluded, so it is never picked.
        let ids = (0..list.len()).filter(|id| {
            let name = list[*id].name.as_str();
            !name.trim().is_empty()
                && !self.excluded.contains(name)
                && (fixed == 0 || fixed == 1 && self.included.contains(name))
        });
        (ids.collect(), fixed > 0)
    }

    fn forced(&self, equips: &Equips) -> [bool; PARTS] {
        std::array::from_fn(|part| {
            self.allowed(&equips.0[part]).1 || part == WEAPON && self.condition.is_specific_weapon
        })
    }

    fn model(&self, equips: &Equips) -> Model {
        Model {
            parts: std::array::from_fn(|part| {
                let list = &equips.0[part];
                let ids = self.allowed(list).0.into_iter();
                let items = ids.map(|id| self.item(id, &list[id])).collect();
                Arc::new(Part::new(items, self.goal))
            }),
            forced: self.forced(equips),
            ..self.decos_only(equips)
        }
    }

    fn decos_only(&self, equips: &Equips) -> Model {
        let mut need: Vec<i32> = self.condition.skills.iter().map(|s| s.level).collect();
        need.extend(self.fixed_decos.iter().map(|_| 1));
        let skills = need.len();
        // An upper limit is the lower limit of the negated level.
        need.extend(self.limits.iter().map(|(_, upper)| -upper));
        let filled = need.len();
        need.extend(self.stats.iter().flatten());
        for need in &mut need {
            *need = cut(*need);
        }
        let empty = Arc::new(Part::new(Vec::new(), self.goal));
        let decos = equips.0[PARTS].iter().enumerate();
        Model {
            parts: std::array::from_fn(|_| empty.clone()),
            forced: [false; PARTS],
            decos: decos
                .filter(|(_, deco)| self.is_useful(deco))
                .map(|(id, deco)| self.deco(id, deco))
                .collect(),
            need,
            skills,
            filled,
        }
    }

    fn is_useful(&self, deco: &Equipment) -> bool {
        let name = deco.name.as_str();
        let wanted = |skill: &Skill| self.condition.skills.iter().any(|s| s.name == skill.name);
        !self.excluded.contains(name)
            && (deco.skills.iter().any(wanted) || self.fixed_decos.contains(&name))
    }

    fn levels(&self, equip: &Equipment) -> Vec<i32> {
        let skills = self.condition.skills.iter();
        let mut row: Vec<i32> = skills
            .map(|skill| level_of(equip, &skill.name))
            .chain(self.fixed_decos.iter().map(|n| (equip.name == *n) as i32))
            .collect();
        for (skill, _) in &self.limits {
            row.push(-row[*skill]);
        }
        row
    }

    fn deco(&self, id: usize, deco: &Equipment) -> Deco {
        let count = if self.condition.has_all_decos {
            MAX_DECO_COUNT
        } else {
            deco.deco_count
        };
        Deco {
            ids: vec![(id, count.clamp(0, MAX_SLOTS))],
            size: deco.slot1 as usize,
            uses: deco_uses(deco.slot_type1),
            row: self.levels(deco),
        }
    }

    fn item(&self, id: usize, equip: &Equipment) -> Item {
        let def = if self.condition.is_transcending {
            equip.transcending_def()
        } else {
            equip.maxdef
        };
        let values = [
            def,
            equip.attack,
            equip.fire,
            equip.water,
            equip.thunder,
            equip.ice,
            equip.dragon,
        ];
        let slots = slot_rows(equip, self.condition.is_transcending);
        let mut row = self.levels(equip);
        let stats = self.stats.iter().zip(values);
        row.extend(stats.filter_map(|(stat, value)| stat.map(|_| cut(value))));
        row.extend(slots);
        Item {
            id,
            score: match self.goal {
                Goal::Best => def as i64 * 20 * 80 + slot_score(equip),
                Goal::Exists => slots[2 * SIZES..].iter().map(|v| *v as i64).sum(),
            },
            row,
            group: (equip.is_one_set && equip.kind.is_armor()).then_some(equip.row_no),
        }
    }
}

// Repeated names add up, as they do in `EquipSet::skills`.
pub(crate) fn level_of(equip: &Equipment, name: &str) -> i32 {
    let skills = equip.skills.iter().filter(|skill| skill.name == name);
    skills.map(|skill| cut(skill.level)).sum()
}

fn cut(value: i32) -> i32 {
    value.clamp(-MAX_VALUE, MAX_VALUE)
}

// Uses the untranscended slots, like the C# original.
pub(crate) fn slot_score(equip: &Equipment) -> i64 {
    let slots = [equip.slot1, equip.slot2, equip.slot3];
    let score: i32 = slots.iter().map(|size| size.signum() * 80 + size).sum();
    score as i64
}

// Which slot rows a deco takes: type 2 fits any slot, type 3 needs a slot open to
// both weapon and armor decos.
pub(crate) fn deco_uses(slot_type: i32) -> [bool; 3] {
    [matches!(slot_type, 1 | 3), matches!(slot_type, 0 | 3), true]
}

// Highest level a fixed skill may reach. Group and series skills show no change
// until their next named level, so anything below that still counts as fixed.
fn upper_level(skill: &Skill) -> Option<i32> {
    if !skill.is_fixed {
        return None;
    }
    if DISPLAY_RESTRICT_CATEGORIES.contains(&skill.category.as_str()) {
        let next = skill.specific_names.keys().find(|key| **key > skill.level);
        return next.map(|key| key - 1);
    }
    Some(skill.level)
}

// For each size, how many slots of at least that size take weapon decos, armor
// decos, and any deco.
pub(crate) fn slot_rows(equip: &Equipment, transcending: bool) -> [i32; SLOT_ROWS] {
    let sizes = if transcending {
        [
            equip.transcending_slot1(),
            equip.transcending_slot2(),
            equip.transcending_slot3(),
        ]
    } else {
        [equip.slot1, equip.slot2, equip.slot3]
    };
    let types = [equip.slot_type1, equip.slot_type2, equip.slot_type3];
    let mut rows = [0; SLOT_ROWS];
    for (size, slot_type) in sizes.into_iter().zip(types) {
        for step in 0..size as usize {
            rows[step] += (slot_type != 0) as i32;
            rows[SIZES + step] += (slot_type != 1) as i32;
            rows[2 * SIZES + step] += 1;
        }
    }
    rows
}
