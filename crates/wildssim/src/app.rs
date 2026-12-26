use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use simmodel::parse_util::parse_i32;
use simmodel::*;

const APP_VERSION: &str = "20260904.0";
const SEARCH_WEAPON: &str = "指定しない(全武器から検索する)";
const SLOT_ONLY: &str = "武器はスロットのみ指定";
const CALC_WEAPON: &str = "武器も計算に含める";
const RESULT_HEADERS: [&str; 15] = [
    "防御",
    "武器",
    "頭",
    "胴",
    "腕",
    "腰",
    "足",
    "護石",
    "火",
    "水",
    "雷",
    "氷",
    "龍",
    "装飾品",
    "発動スキル",
];
const MYSET_HEADERS: [&str; 16] = [
    "防御",
    "武器",
    "名前",
    "発動スキル",
    "火",
    "水",
    "雷",
    "氷",
    "龍",
    "頭",
    "胴",
    "腕",
    "腰",
    "足",
    "護石",
    "装飾品",
];
const RESULT_DEFENSE_WIDTH: f32 = 55.0;
const RESULT_COLUMN_WIDTH: f32 = 125.0;
const GRID_ROW_HEIGHT: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GridId {
    Result,
    MySet,
}

#[derive(Clone, Copy, Debug)]
struct ColumnDrag {
    grid: GridId,
    column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeaderMenuAction {
    // Stores the column id, not its position, so a menu opened before a drag
    // still moves the column it was opened for.
    MoveLeft(usize),
    MoveRight(usize),
    Reset,
}

const DECO_COMBO_WIDTH: f32 = 54.0;
const DECO_ITEM_MARGIN: f32 = 4.0;

#[derive(Default)]
struct ColumnDragState {
    active: Option<ColumnDrag>,
    hovered: Option<ColumnDrag>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Skill,
    Result,
    Clude,
    Charm,
    Artian,
    Deco,
    MySet,
    License,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubTab {
    Recent,
    Extra,
    Condition,
    Special,
}

#[derive(Clone, Default)]
struct SkillChoice {
    level: i32,
    fixed: bool,
}

#[derive(Clone)]
struct SkillSelectorState {
    name: String,
    level: i32,
    levels: Vec<(i32, String)>,
    group_only: bool,
    series_only: bool,
}

struct SkillNameLists {
    all: Vec<String>,
    group: Vec<String>,
    series: Vec<String>,
}

impl SkillNameLists {
    fn new(masters: &Masters) -> SkillNameLists {
        let mut lists = SkillNameLists {
            all: Vec::new(),
            group: Vec::new(),
            series: Vec::new(),
        };
        for skill in &masters.skills {
            lists.all.push(skill.name.clone());
            if skill.can_with_artian && skill.category == "グループスキル" {
                lists.group.push(skill.name.clone());
            }
            if skill.can_with_artian && skill.category == "シリーズスキル" {
                lists.series.push(skill.name.clone());
            }
        }
        lists
    }

    fn for_selector(&self, selector: &SkillSelectorState) -> &[String] {
        if selector.group_only && selector.series_only {
            &[]
        } else if selector.group_only {
            &self.group
        } else if selector.series_only {
            &self.series
        } else {
            &self.all
        }
    }
}

enum ConfirmAction {
    ResetCondition,
    DeleteCharm(String),
    DeleteArtian(String),
    DeleteMySet(usize),
    DeleteMyCondition(usize),
    ImportCharms(CharmImport),
}

// The box the charm export of the web simulator is pasted into.
#[derive(Default)]
struct CharmPaste {
    text: String,
    error: String,
    focused: bool,
}

struct ConfirmDialog {
    title: &'static str,
    message: String,
    action: ConfirmAction,
    focused: bool,
}

enum Action {
    ApplySkill(String, i32, bool),
    ApplyRecent(String, i32),
    SetCalcMode(usize),
    SetWeaponType(String),
    SetWeapon(String),
    SetSlotWeapon(String),
    ToggleBestCharm(bool),
    ToggleBestArtian(bool),
    StartSearch,
    StartExtraSearch,
    StartSearchMore,
    StartCharmSearch,
    AddMySet,
    SelectResult(usize),
    AddExclude(String),
    AddInclude(String),
    DeleteClude(String),
    DeleteAllClude,
    DeleteAllArmorClude,
    DeleteAllWeaponClude,
    AddMyCondition,
    ApplyMyCondition(usize),
    BeginRenameCondition(usize),
    CommitRenameCondition,
    CancelRenameCondition,
    DeleteMyCondition(usize),
    AddCharm,
    ImportCharms,
    DeleteCharm(String),
    MoveCharm(usize, usize),
    SetCharmSkillName(usize, String),
    SetCharmSkillLevel(usize, i32),
    ClearCharmSkill(usize),
    ClearCharmSlot(usize),
    AddArtian,
    DeleteArtian(String),
    MoveArtian(usize, usize),
    SetArtianSkillName(usize, String),
    ClearArtianSkill(usize),
    SetDecoCount(String, i32),
    SetAllDeco(i32),
    SelectMySet(usize),
    DeleteMySet,
    InputMySetCondition,
    ChangeMySetName,
    MoveMySet(usize, usize),
    SetSubTab(SubTab),
    SetCludeTab(usize),
    Confirm(ConfirmAction),
}

struct CludeRowCache {
    tab: usize,
    filter: String,
    only: bool,
    cludes: Vec<Clude>,
    rows: Vec<RowSpec>,
}

pub struct App {
    sim: Simulator,
    tab: Tab,
    status: String,
    job: Option<Job>,
    searching_more: bool,
    confirm: Option<ConfirmDialog>,
    charm_paste: Option<CharmPaste>,
    error: Option<String>,
    skill_choices: HashMap<String, SkillChoice>,
    skill_categories: Vec<(String, Vec<String>)>,
    skill_names: SkillNameLists,
    skill_sub: SubTab,
    calc_mode: usize,
    slot_weapons: Vec<String>,
    slot_weapon: String,
    weapon_type: String,
    weapon_choices: Vec<(String, String)>,
    selected_weapon: String,
    min_attack: String,
    def: String,
    fire: String,
    water: String,
    thunder: String,
    ice: String,
    dragon: String,
    limit: String,
    transcending: bool,
    best_charm: bool,
    best_artian: bool,
    rename_index: Option<usize>,
    rename_input: String,
    extra_skills: Vec<Skill>,
    results: Vec<EquipSet>,
    selected_result: Option<usize>,
    remaining: bool,
    no_result: bool,
    last_limit: i32,
    clude_tab: usize,
    clude_filter_name: String,
    clude_only: bool,
    charm_skills: Vec<SkillSelectorState>,
    charm_slot_sizes: [String; 3],
    charm_slot_types: [String; 3],
    artian_type: String,
    artian_name: String,
    artian_skills: Vec<SkillSelectorState>,
    deco_filter_name: String,
    deco_filter_skill: String,
    my_selected: Option<usize>,
    my_name_input: String,
    skill_levels: HashMap<String, Vec<(i32, String)>>,
    clude_rows: Option<CludeRowCache>,
    result_order: Vec<usize>,
    myset_order: Vec<usize>,
    column_drag: ColumnDragState,
    data_root: PathBuf,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, sim: Simulator, data_root: PathBuf) -> App {
        install_fonts(&cc.egui_ctx);
        let mut skill_choices = HashMap::new();
        let mut skill_categories: Vec<(String, Vec<String>)> = Vec::new();
        for skill in &sim.masters.skills {
            skill_choices.insert(skill.name.clone(), SkillChoice::default());
            if let Some((_, names)) = skill_categories
                .iter_mut()
                .find(|(category, _)| *category == skill.category)
            {
                names.push(skill.name.clone());
            } else {
                skill_categories.push((skill.category.clone(), vec![skill.name.clone()]));
            }
        }
        let weapon_type = WEAPON_TYPES[0].as_str().to_string();
        let slot_weapons = sim
            .masters
            .weapons
            .iter()
            .filter(|w| w.weapon_type == WeaponType::None)
            .map(|w| w.name.clone())
            .collect::<Vec<_>>();
        let slot_weapon = slot_weapons.first().cloned().unwrap_or_default();
        let limit = sim.view.default_limit.clone();
        let default_limit = parse_i32(&limit, 100);
        let my_selected = if sim.masters.my_sets.is_empty() {
            None
        } else {
            Some(0)
        };
        let my_name_input = my_selected
            .and_then(|index| sim.masters.my_sets.get(index))
            .map(|set| set.name.clone())
            .unwrap_or_default();
        let artian_type = WEAPON_TYPES[0].as_str().to_string();
        let charm_skill_count = sim.logic.max_charm_skill_count.max(0) as usize;
        let artian_skill_count = sim.logic.artian_skill_count.max(0) as usize;
        let skill_levels = sim
            .masters
            .skills
            .iter()
            .map(|skill| (skill.name.clone(), sim.masters.level_labels(&skill.name)))
            .collect();
        let skill_names = SkillNameLists::new(&sim.masters);
        let orders = if sim.view.use_saved_column_indexes {
            GridOrders::load(&data_root.join(GRID_CONFIG_CSV))
        } else {
            GridOrders::identity(0, 0)
        };
        let result_order = orders.result_or_default(RESULT_HEADERS.len());
        let myset_order = orders.myset_or_default(MYSET_HEADERS.len());
        let mut app = App {
            sim,
            tab: Tab::Skill,
            status: "モンハンワイルズスキルシミュレータ for Windows".to_string(),
            job: None,
            searching_more: false,
            confirm: None,
            charm_paste: None,
            error: None,
            skill_choices,
            skill_categories,
            skill_names,
            skill_sub: SubTab::Recent,
            calc_mode: 0,
            slot_weapons,
            slot_weapon,
            weapon_type: weapon_type.clone(),
            weapon_choices: Vec::new(),
            selected_weapon: SEARCH_WEAPON.to_string(),
            min_attack: String::new(),
            def: String::new(),
            fire: String::new(),
            water: String::new(),
            thunder: String::new(),
            ice: String::new(),
            dragon: String::new(),
            limit,
            transcending: true,
            best_charm: false,
            best_artian: false,
            rename_index: None,
            rename_input: String::new(),
            extra_skills: Vec::new(),
            results: Vec::new(),
            selected_result: None,
            remaining: false,
            no_result: false,
            last_limit: default_limit,
            clude_tab: 0,
            clude_filter_name: String::new(),
            clude_only: false,
            charm_skills: (0..charm_skill_count).map(|_| normal_selector()).collect(),
            charm_slot_sizes: ["0".to_string(), "0".to_string(), "0".to_string()],
            charm_slot_types: [
                "防具用".to_string(),
                "防具用".to_string(),
                "防具用".to_string(),
            ],
            artian_type,
            artian_name: String::new(),
            artian_skills: (0..artian_skill_count)
                .map(|index| artian_selector(index, artian_skill_count))
                .collect(),
            deco_filter_name: String::new(),
            deco_filter_skill: String::new(),
            my_selected,
            my_name_input,
            skill_levels,
            clude_rows: None,
            result_order,
            myset_order,
            column_drag: ColumnDragState::default(),
            data_root,
        };
        app.rebuild_weapon_choices(false);
        app
    }

    fn save_grid_orders(&mut self) {
        if !self.sim.view.use_saved_column_indexes {
            return;
        }
        let orders = GridOrders {
            result: self.result_order.clone(),
            myset: self.myset_order.clone(),
        };
        if let Err(error) = orders.save(&self.data_root.join(GRID_CONFIG_CSV)) {
            self.status = format!("エラー: {}", error);
        }
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn poll_job(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        match job.poll() {
            JobState::Running => {}
            JobState::Done(result) => {
                self.job = None;
                self.finish_job(result);
            }
            JobState::Lost => {
                self.job = None;
                self.status = "エラー: 検索スレッドが異常終了しました".to_string();
            }
        }
    }

    fn finish_job(&mut self, result: JobResult) {
        let canceled = result.canceled;
        let done = match result.output {
            Ok(JobOutput::Search { searcher, all }) => {
                let skills = searcher.condition.skills.clone();
                let sets = self.sim.adopt_searcher(*searcher);
                self.show_results(sets);
                self.remaining = canceled || !all;
                self.no_result =
                    !self.remaining && self.results.is_empty() && !self.sim.is_best_charm_search();
                self.tab = Tab::Result;
                if !self.searching_more {
                    if let Err(error) = self.sim.update_recent_skill(&skills) {
                        self.status = format!("エラー: {}", error);
                        return;
                    }
                }
                let name = if self.searching_more {
                    "もっと検索"
                } else {
                    "検索"
                };
                format!("{}完了：{}件", name, self.results.len())
            }
            Ok(JobOutput::Extra(skills)) => {
                self.extra_skills = skills;
                self.skill_sub = SubTab::Extra;
                "追加スキル検索完了".to_string()
            }
            Ok(JobOutput::Charm(sets)) => {
                self.show_results(sets);
                self.remaining = false;
                self.no_result = false;
                "護石検索完了".to_string()
            }
            Err(error) => {
                self.status = format!("エラー: {}", error);
                self.error = Some(error.to_string());
                return;
            }
        };
        self.status = if canceled {
            "処理中断：中断時の検索状態を表示します".to_string()
        } else {
            done
        };
    }

    fn show_results(&mut self, sets: Vec<EquipSet>) {
        self.selected_result = (!sets.is_empty()).then_some(0);
        self.results = sets;
    }

    fn rebuild_weapon_choices(&mut self, preserve: bool) {
        let previous = self.selected_weapon.clone();
        let mut choices = vec![(SEARCH_WEAPON.to_string(), SEARCH_WEAPON.to_string())];
        for weapon in self
            .sim
            .masters
            .weapons
            .iter()
            .chain(self.sim.masters.artians.iter())
        {
            if weapon.weapon_type.as_str() == self.weapon_type {
                choices.push((weapon.name.clone(), weapon.disp_name().to_string()));
            }
        }
        self.weapon_choices = choices;
        if preserve && self.weapon_choices.iter().any(|(v, _)| *v == previous) {
            self.selected_weapon = previous;
        } else {
            self.selected_weapon = self.weapon_choices[0].0.clone();
        }
    }

    fn make_condition(&self) -> SearchCondition {
        let mut condition = SearchCondition::new();
        for (_, names) in &self.skill_categories {
            for name in names {
                let choice = match self.skill_choices.get(name) {
                    Some(choice) => choice,
                    None => continue,
                };
                if choice.level == 0 && !choice.fixed {
                    continue;
                }
                let mut skill = self.sim.masters.make_skill(name, choice.level);
                skill.is_fixed = choice.fixed;
                condition.skills.push(skill);
            }
        }
        if self.calc_mode == 0 {
            condition.is_specific_weapon = true;
            condition.weapon_name = Some(self.slot_weapon.clone());
            condition.weapon_type = WeaponType::None;
        } else if self.selected_weapon == SEARCH_WEAPON {
            condition.is_specific_weapon = false;
            condition.weapon_type = WeaponType::parse(&self.weapon_type).unwrap_or_default();
            condition.min_attack = parse_optional(&self.min_attack);
        } else {
            condition.is_specific_weapon = true;
            condition.weapon_type = WeaponType::parse(&self.weapon_type).unwrap_or_default();
            condition.weapon_name = Some(self.selected_weapon.clone());
            if let Some(artian) = self
                .sim
                .masters
                .artians
                .iter()
                .find(|a| a.name == self.selected_weapon)
            {
                condition.weapon_disp_name = Some(artian.disp_name().to_string());
            }
        }
        condition.def = parse_optional(&self.def);
        condition.fire = parse_optional(&self.fire);
        condition.water = parse_optional(&self.water);
        condition.thunder = parse_optional(&self.thunder);
        condition.ice = parse_optional(&self.ice);
        condition.dragon = parse_optional(&self.dragon);
        condition.is_transcending = self.transcending;
        condition.id = Some(Uuid::new_v4().to_string());
        condition.disp_name = Some("検索条件".to_string());
        condition.is_best_charm_search = self.best_charm;
        condition.is_best_artian_search = self.best_artian;
        condition
    }

    fn start_search(&mut self) {
        if self.busy() {
            return;
        }
        let limit = parse_i32(&self.limit, parse_i32(&self.sim.view.default_limit, 100));
        if limit <= 0 {
            self.status = "エラー: 頑張り度は 1 以上を指定してください".to_string();
            return;
        }
        self.last_limit = limit;
        self.searching_more = false;
        match self.sim.start_search(self.make_condition(), limit) {
            Ok(job) => {
                self.job = Some(job);
                self.status = "検索開始・・・".to_string();
            }
            Err(error) => self.status = format!("エラー: {}", error),
        }
    }

    fn start_search_more(&mut self) {
        if self.busy() {
            return;
        }
        self.job = self.sim.start_search_more(self.last_limit);
        self.searching_more = true;
        self.status = if self.job.is_some() {
            "もっと検索開始・・・".to_string()
        } else {
            self.remaining = false;
            "検索状態がありません。再度検索してください".to_string()
        };
    }

    fn start_extra_search(&mut self) {
        if self.busy() {
            return;
        }
        self.job = Some(self.sim.start_extra_search(self.make_condition()));
        self.status = "追加スキル検索開始・・・".to_string();
    }

    fn start_charm_search(&mut self) {
        if self.busy() {
            return;
        }
        self.job = self.sim.start_charm_search();
        self.status = if self.job.is_some() {
            "護石検索開始・・・".to_string()
        } else {
            "通常の検索を行う前に護石検索が実行されました。".to_string()
        };
    }

    fn clear_choices(&mut self) {
        for choice in self.skill_choices.values_mut() {
            choice.level = 0;
            choice.fixed = false;
        }
    }

    fn apply_skill(&mut self, name: &str, level: i32, fixed: bool) {
        let valid = self.sim.masters.valid_level(name, level);
        if let Some(choice) = self.skill_choices.get_mut(name) {
            choice.level = valid;
            choice.fixed = fixed;
        }
    }

    fn clear_numeric_conditions(&mut self) {
        self.def.clear();
        self.fire.clear();
        self.water.clear();
        self.thunder.clear();
        self.ice.clear();
        self.dragon.clear();
    }

    // A stored weapon that no longer exists (deleted artian, empty name) must not
    // become a specific-weapon search, which would only return zero results.
    fn restore_weapon(&mut self, weapon_type: WeaponType, name: &str) {
        let exists = self.sim.masters.has_weapon(weapon_type, name);
        if exists && weapon_type != WeaponType::None {
            self.calc_mode = 1;
            self.weapon_type = weapon_type.as_str().to_string();
            self.rebuild_weapon_choices(false);
            self.selected_weapon = name.to_string();
        } else {
            self.calc_mode = 0;
            self.slot_weapon = if exists {
                name
            } else {
                "スロットのみ_0-0-0"
            }
            .to_string();
        }
    }

    fn apply_my_set_condition(&mut self, index: usize) {
        let set = match self.sim.masters.my_sets.get(index) {
            Some(set) => set.clone(),
            None => return,
        };
        self.clear_choices();
        for skill in set.skills() {
            self.apply_skill(&skill.name, skill.level, false);
        }
        self.restore_weapon(set.weapon.weapon_type, &set.weapon.name);
        // A my set stores no numeric conditions.
        self.min_attack.clear();
        self.clear_numeric_conditions();
        self.transcending = set.is_transcending;
        self.tab = Tab::Skill;
        self.status = format!("マイセット反映完了：{}", set.name);
    }

    fn apply_my_condition(&mut self, index: usize) {
        let condition = match self.sim.masters.my_conditions.get(index) {
            Some(condition) => condition.clone(),
            None => return,
        };
        self.clear_choices();
        for skill in &condition.skills {
            self.apply_skill(&skill.name, skill.level, skill.is_fixed);
        }
        if condition.is_specific_weapon {
            self.restore_weapon(
                condition.weapon_type,
                condition.weapon_name.as_deref().unwrap_or_default(),
            );
            self.min_attack.clear();
        } else {
            self.calc_mode = 1;
            self.weapon_type = condition.weapon_type.as_str().to_string();
            self.rebuild_weapon_choices(false);
            self.selected_weapon = SEARCH_WEAPON.to_string();
            self.min_attack = condition
                .min_attack
                .map(|v| v.to_string())
                .unwrap_or_default();
        }
        self.def = condition.def.map(|v| v.to_string()).unwrap_or_default();
        self.fire = condition.fire.map(|v| v.to_string()).unwrap_or_default();
        self.water = condition.water.map(|v| v.to_string()).unwrap_or_default();
        self.thunder = condition.thunder.map(|v| v.to_string()).unwrap_or_default();
        self.ice = condition.ice.map(|v| v.to_string()).unwrap_or_default();
        self.dragon = condition.dragon.map(|v| v.to_string()).unwrap_or_default();
        self.transcending = condition.is_transcending;
        self.status = format!(
            "マイ検索条件反映完了：{}",
            condition.disp_name.unwrap_or_default()
        );
    }

    fn add_my_condition(&mut self) {
        let mut condition = self.make_condition();
        let name = self.sim.masters.new_condition_name();
        condition.disp_name = Some(name.clone());
        match self.sim.add_my_condition(condition) {
            Ok(()) => self.status = format!("マイ検索条件登録完了：{}", name),
            Err(error) => self.status = format!("エラー: {}", error),
        }
    }

    fn add_my_set(&mut self) {
        let set = match self
            .selected_result
            .and_then(|index| self.results.get(index))
        {
            Some(set) => set.clone(),
            None => return,
        };
        match self.sim.add_my_set(set) {
            Ok(Some(added)) => {
                self.status = format!("マイセット登録完了：{}", added.name);
                self.my_selected = Some(self.sim.masters.my_sets.len().saturating_sub(1));
                self.my_name_input = added.name;
            }
            Ok(None) => {
                self.status =
                    "登録されていない護石か武器を使うため、マイセットに登録できません".to_string()
            }
            Err(error) => self.status = format!("エラー: {}", error),
        }
    }

    fn apply_action(&mut self, action: Action) {
        match action {
            Action::ApplySkill(name, level, fixed) => self.apply_skill(&name, level, fixed),
            Action::ApplyRecent(name, level) => self.apply_skill(&name, level, false),
            Action::SetCalcMode(mode) => {
                self.calc_mode = mode;
            }
            Action::SetWeaponType(weapon_type) => {
                self.weapon_type = weapon_type;
                self.rebuild_weapon_choices(false);
            }
            Action::SetWeapon(weapon) => self.selected_weapon = weapon,
            Action::SetSlotWeapon(weapon) => self.slot_weapon = weapon,
            Action::ToggleBestCharm(value) => self.best_charm = value,
            Action::ToggleBestArtian(value) => {
                self.best_artian = value;
                if value {
                    self.calc_mode = 1;
                    self.selected_weapon = SEARCH_WEAPON.to_string();
                }
            }
            Action::StartSearch => self.start_search(),
            Action::StartExtraSearch => self.start_extra_search(),
            Action::StartSearchMore => self.start_search_more(),
            Action::StartCharmSearch => self.start_charm_search(),
            Action::AddMySet => self.add_my_set(),
            Action::SelectResult(index) => {
                self.selected_result = Some(index);
            }
            Action::AddExclude(name) => {
                let disp = self
                    .sim
                    .masters
                    .get_equip_by_name(&name)
                    .map(|equip| equip.disp_name().to_string())
                    .unwrap_or_else(|| name.clone());
                self.clude_rows = None;
                self.status = match self.sim.add_exclude(&name) {
                    Ok(Some(_)) => format!("除外登録完了：{}", disp),
                    Ok(None) => format!("{}は除外できません", disp),
                    Err(error) => format!("エラー: {}", error),
                };
            }
            Action::AddInclude(name) => {
                let disp = self
                    .sim
                    .masters
                    .get_equip_by_name(&name)
                    .map(|equip| equip.disp_name().to_string())
                    .unwrap_or_else(|| name.clone());
                self.clude_rows = None;
                self.status = match self.sim.add_include(&name) {
                    Ok(Some(_)) => format!("固定登録完了：{}", disp),
                    Ok(None) => format!("{}は固定できません", disp),
                    Err(error) => format!("エラー: {}", error),
                };
            }
            Action::DeleteClude(name) => {
                self.clude_rows = None;
                self.status = match self.sim.delete_clude(&name) {
                    Ok(()) => "除外・固定解除完了".to_string(),
                    Err(error) => format!("エラー: {}", error),
                };
            }
            Action::DeleteAllClude => {
                self.clude_filter_name.clear();
                self.clude_only = false;
                self.clude_rows = None;
                self.status = match self.sim.delete_all_clude() {
                    Ok(()) => "固定・除外の全解除完了".to_string(),
                    Err(error) => format!("エラー: {}", error),
                };
            }
            Action::DeleteAllArmorClude => {
                self.clude_filter_name.clear();
                self.clude_only = false;
                self.clude_rows = None;
                self.status = match self.sim.delete_all_armor_clude() {
                    Ok(()) => "固定・除外の全解除完了".to_string(),
                    Err(error) => format!("エラー: {}", error),
                };
            }
            Action::DeleteAllWeaponClude => {
                self.clude_filter_name.clear();
                self.clude_only = false;
                self.clude_rows = None;
                self.status = match self.sim.delete_all_weapon_clude() {
                    Ok(()) => "固定・除外の全解除完了".to_string(),
                    Err(error) => format!("エラー: {}", error),
                };
            }
            Action::AddMyCondition => self.add_my_condition(),
            Action::ApplyMyCondition(index) => self.apply_my_condition(index),
            Action::BeginRenameCondition(index) => {
                let name = self
                    .sim
                    .masters
                    .my_conditions
                    .get(index)
                    .and_then(|c| c.disp_name.clone())
                    .unwrap_or_default();
                self.rename_index = Some(index);
                self.rename_input = name;
            }
            Action::CommitRenameCondition => {
                if let Some(index) = self.rename_index.take() {
                    let name = self.rename_input.clone();
                    self.status = match self.sim.change_name_of_my_condition(&name, index) {
                        Ok(()) => "マイ検索条件名前変更完了".to_string(),
                        Err(error) => format!("エラー: {}", error),
                    };
                }
            }
            Action::CancelRenameCondition => {
                self.rename_index = None;
            }
            Action::DeleteMyCondition(index) => self.ask(ConfirmAction::DeleteMyCondition(index)),
            Action::AddCharm => self.add_charm(),
            Action::ImportCharms => {
                if !self.refuse_while_busy() {
                    self.charm_paste = Some(CharmPaste::default());
                }
            }
            Action::DeleteCharm(name) => self.ask(ConfirmAction::DeleteCharm(name)),
            Action::MoveCharm(from, to) => {
                self.clude_rows = None;
                if let Err(error) = self.sim.move_charm(from, to) {
                    self.status = format!("エラー: {}", error);
                }
            }
            Action::SetCharmSkillName(index, name) => {
                if let Some(selector) = self.charm_skills.get_mut(index) {
                    set_selector_name(selector, &name, false, &self.sim);
                }
            }
            Action::SetCharmSkillLevel(index, level) => {
                if let Some(selector) = self.charm_skills.get_mut(index) {
                    selector.level = level;
                }
            }
            Action::ClearCharmSkill(index) => {
                if let Some(selector) = self.charm_skills.get_mut(index) {
                    selector.name.clear();
                    selector.level = 0;
                    selector.levels = vec![(0, String::new())];
                }
            }
            Action::ClearCharmSlot(index) => {
                if index < 3 {
                    self.charm_slot_sizes[index] = "0".to_string();
                    self.charm_slot_types[index] = "防具用".to_string();
                }
            }
            Action::AddArtian => {
                self.add_artian();
                self.rebuild_weapon_choices(true);
            }
            Action::DeleteArtian(name) => self.ask(ConfirmAction::DeleteArtian(name)),
            Action::MoveArtian(from, to) => {
                self.clude_rows = None;
                if let Err(error) = self.sim.move_artian(from, to) {
                    self.status = format!("エラー: {}", error);
                }
            }
            Action::SetArtianSkillName(index, name) => {
                if let Some(selector) = self.artian_skills.get_mut(index) {
                    set_selector_name(selector, &name, true, &self.sim);
                }
            }
            Action::ClearArtianSkill(index) => {
                if let Some(selector) = self.artian_skills.get_mut(index) {
                    selector.name.clear();
                    selector.level = 0;
                    selector.levels = vec![(0, String::new())];
                }
            }
            Action::SetDecoCount(name, count) => {
                if let Err(error) = self.sim.save_deco_count(&name, count) {
                    self.status = format!("エラー: {}", error);
                }
            }
            Action::SetAllDeco(count) => {
                self.deco_filter_name.clear();
                self.deco_filter_skill.clear();
                if let Err(error) = self.sim.set_all_deco_count(count) {
                    self.status = format!("エラー: {}", error);
                }
            }
            Action::SelectMySet(index) => {
                self.my_selected = Some(index);
                self.my_name_input = self
                    .sim
                    .masters
                    .my_sets
                    .get(index)
                    .map(|set| set.name.clone())
                    .unwrap_or_default();
            }
            Action::DeleteMySet => {
                if let Some(index) = self.my_selected {
                    self.ask(ConfirmAction::DeleteMySet(index));
                }
            }
            Action::InputMySetCondition => {
                if let Some(index) = self.my_selected {
                    self.apply_my_set_condition(index);
                }
            }
            Action::ChangeMySetName => {
                if let Some(index) = self.my_selected {
                    let name = self.my_name_input.clone();
                    if name.trim().is_empty() {
                        self.status = "マイセット名を入力してください".to_string();
                        return;
                    }
                    self.status = match self.sim.change_name_of_my_set(&name, index) {
                        Ok(()) => format!("マイセット名前変更完了：{}", name),
                        Err(error) => format!("エラー: {}", error),
                    };
                }
            }
            Action::MoveMySet(from, to) => match self.sim.move_my_set(from, to) {
                Err(error) => {
                    self.status = format!("エラー: {}", error);
                }
                Ok(()) if self.my_selected == Some(from) => {
                    self.my_selected = Some(to);
                }
                Ok(()) => {}
            },
            Action::SetSubTab(tab) => self.skill_sub = tab,
            Action::SetCludeTab(index) => self.clude_tab = index,
            Action::Confirm(action) => self.ask(action),
        }
    }

    // A running search would bring removed equipment back.
    fn refuse_while_busy(&mut self) -> bool {
        if self.busy() {
            self.status =
                "エラー: 検索処理中は護石とアーティア武器を削除・置換できません".to_string();
        }
        self.busy()
    }

    fn ask(&mut self, action: ConfirmAction) {
        let removes = matches!(
            action,
            ConfirmAction::DeleteCharm(_) | ConfirmAction::DeleteArtian(_)
        );
        if removes && self.refuse_while_busy() {
            return;
        }
        let title = match &action {
            ConfirmAction::ResetCondition => "検索条件リセット",
            ConfirmAction::DeleteCharm(_) => "護石削除",
            ConfirmAction::DeleteArtian(_) => "アーティア武器削除",
            ConfirmAction::DeleteMySet(_) => "マイセット削除",
            ConfirmAction::DeleteMyCondition(_) => "マイ検索条件削除",
            ConfirmAction::ImportCharms(_) => "護石インポート",
        };
        self.confirm = Some(ConfirmDialog {
            title,
            message: self.confirm_message(&action),
            action,
            focused: false,
        });
    }

    fn confirm_message(&self, action: &ConfirmAction) -> String {
        let my_sets = &self.sim.masters.my_sets;
        match action {
            ConfirmAction::ResetCondition => {
                "選択中の検索条件を全てリセットします。\nよろしいですか？".to_string()
            }
            ConfirmAction::DeleteCharm(name) => {
                if my_sets.iter().any(|set| set.charm.name == *name) {
                    "この護石を利用しているマイセットが存在します。\n削除すると該当のマイセットも同時に削除されます。\nよろしいですか？".to_string()
                } else {
                    "護石を削除します。\nよろしいですか？".to_string()
                }
            }
            ConfirmAction::DeleteArtian(name) => {
                if my_sets.iter().any(|set| set.weapon.name == *name) {
                    "このアーティア武器を利用しているマイセットが存在します。\n削除すると該当のマイセットも同時に削除されます。\nよろしいですか？".to_string()
                } else {
                    "アーティア武器を削除します。\nよろしいですか？".to_string()
                }
            }
            ConfirmAction::DeleteMySet(index) => {
                let name = my_sets.get(*index).map_or("", |set| set.name.as_str());
                format!("マイセット「{}」を削除します。\nよろしいですか？", name)
            }
            ConfirmAction::DeleteMyCondition(_) => {
                "マイ検索条件を削除します。\nよろしいですか？".to_string()
            }
            ConfirmAction::ImportCharms(import) => {
                let mut message = format!(
                    "{} 件の護石を読み込みます。\n現在の追加護石 {} 件は置き換えられます。\n削除対象の護石を使うマイセットと除外・固定設定も削除されます。\nよろしいですか？",
                    import.charms.len(),
                    self.sim.masters.additional_charms.len()
                );
                if !import.unknown_skills.is_empty() {
                    message.push_str(&format!(
                        "\n警告: マスタに無いスキルがあります。: {}",
                        import.unknown_skills.join(", ")
                    ));
                }
                message
            }
        }
    }

    fn execute_confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::ResetCondition => {
                self.clear_choices();
                self.calc_mode = 0;
                self.weapon_type = WEAPON_TYPES[0].as_str().to_string();
                self.rebuild_weapon_choices(false);
                if let Some(first) = self.slot_weapons.first().cloned() {
                    self.slot_weapon = first;
                }
                self.min_attack.clear();
                self.clear_numeric_conditions();
                self.best_charm = false;
                self.best_artian = false;
            }
            ConfirmAction::DeleteCharm(name) => {
                self.clude_rows = None;
                self.status = match self.sim.delete_charm(&name) {
                    Ok(()) => {
                        self.drop_results(|set| set.charm.name == name);
                        "護石削除完了".to_string()
                    }
                    Err(error) => format!("エラー: {}", error),
                };
                self.reset_my_selection();
            }
            ConfirmAction::DeleteArtian(name) => {
                self.clude_rows = None;
                self.status = match self.sim.delete_artian(&name) {
                    Ok(()) => {
                        self.drop_results(|set| set.weapon.name == name);
                        "アーティア削除完了".to_string()
                    }
                    Err(error) => format!("エラー: {}", error),
                };
                self.reset_my_selection();
                self.rebuild_weapon_choices(true);
            }
            ConfirmAction::DeleteMySet(index) => {
                self.status = match self.sim.delete_my_set_at(index) {
                    Ok(()) => "マイセット削除完了".to_string(),
                    Err(error) => format!("エラー: {}", error),
                };
                self.reset_my_selection();
            }
            ConfirmAction::DeleteMyCondition(index) => {
                // Deleting shifts indexes, so any in-progress rename would hit
                // the wrong condition and overwrite its name.
                self.rename_index = None;
                self.rename_input.clear();
                self.status = match self.sim.delete_my_condition_at(index) {
                    Ok(()) => "マイ検索条件削除完了".to_string(),
                    Err(error) => format!("エラー: {}", error),
                };
            }
            ConfirmAction::ImportCharms(import) => {
                let count = import.charms.len();
                self.clude_rows = None;
                self.status = match self.sim.replace_charms(import.charms) {
                    Ok(summary) => {
                        self.drop_results(|_| true);
                        let mut status = format!("護石インポート完了：{}件", count);
                        for (removed, label, unit) in [
                            (summary.removed_my_sets, "マイセット", "件を削除"),
                            (summary.removed_cludes, "除外・固定", "件を削除"),
                            (import.unknown_skills.len(), "不明なスキル", "種"),
                        ] {
                            if removed > 0 {
                                status.push_str(&format!("、{}{}{}", label, removed, unit));
                            }
                        }
                        status
                    }
                    Err(error) => format!("エラー: {}", error),
                };
                self.reset_my_selection();
            }
        }
        if let Some(index) = self.my_selected {
            if let Some(set) = self.sim.masters.my_sets.get(index) {
                self.my_name_input = set.name.clone();
            }
        }
    }

    fn reset_my_selection(&mut self) {
        self.my_selected = if self.sim.masters.my_sets.is_empty() {
            None
        } else {
            Some(0)
        };
    }

    // The simulator has forgotten its last search too, so neither "more" nor the
    // charm search can go on from here.
    fn drop_results(&mut self, gone: impl Fn(&EquipSet) -> bool) {
        let selected = self
            .selected_result
            .filter(|index| !gone(&self.results[*index]));
        let place = selected.map(|index| {
            let before = self.results[..index].iter();
            before.filter(|set| !gone(set)).count()
        });
        let mut sets = std::mem::take(&mut self.results);
        sets.retain(|set| !gone(set));
        self.show_results(sets);
        self.selected_result = place.or(self.selected_result);
        self.remaining = false;
        self.no_result = false;
    }

    fn draw_charm_paste(&mut self, ctx: &egui::Context) {
        let Some(paste) = &mut self.charm_paste else {
            return;
        };
        let (mut read, mut close) = (false, false);
        egui::Modal::new(egui::Id::unique("charm_paste")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.strong("護石インポート");
            ui.label("泣シミュの「お守りコピペ」でエクスポートした内容を貼り付けてください。");
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    let edit = egui::TextEdit::multiline(&mut paste.text)
                        .desired_rows(12)
                        .desired_width(f32::INFINITY);
                    let response = ui.add(edit);
                    if !std::mem::replace(&mut paste.focused, true) {
                        response.request_focus();
                    }
                });
            if !paste.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &paste.error);
            }
            ui.horizontal(|ui| {
                read = ui.button("読み込む").clicked();
                if ui.button("ファイルから読み込む").clicked() {
                    let path = rfd::FileDialog::new()
                        .add_filter("泣シミュ形式の護石データ", &["txt", "csv"])
                        .pick_file();
                    if let Some(path) = path {
                        match simmodel::file_operation::read_text(&path) {
                            Ok(text) => {
                                paste.text = text;
                                read = true;
                            }
                            Err(error) => {
                                paste.error = format!(
                                    "ファイル {} の読み込みに失敗しました。: {}",
                                    path.display(),
                                    error
                                );
                            }
                        }
                    }
                }
                close = ui.button("キャンセル").clicked();
            });
        });
        if read {
            match self.sim.read_charms(&paste.text) {
                Ok(import) => {
                    self.charm_paste = None;
                    self.ask(ConfirmAction::ImportCharms(import));
                }
                Err(error) => paste.error = error.to_string(),
            }
        } else if close {
            self.charm_paste = None;
        }
    }

    fn add_charm(&mut self) {
        let mut charm = Equipment::new(EquipKind::Charm);
        charm.name = Uuid::new_v4().to_string();
        for selector in &self.charm_skills {
            if selector.name.is_empty() || selector.level <= 0 {
                continue;
            }
            if self.sim.masters.is_skill_name(&selector.name) {
                let skill = self.sim.masters.make_skill(&selector.name, selector.level);
                charm.skills.push(skill);
            }
        }
        charm.slot1 = parse_i32(&self.charm_slot_sizes[0], 0);
        charm.slot2 = parse_i32(&self.charm_slot_sizes[1], 0);
        charm.slot3 = parse_i32(&self.charm_slot_sizes[2], 0);
        charm.slot_type1 = if self.charm_slot_types[0] == "武器用" {
            1
        } else {
            0
        };
        charm.slot_type2 = if self.charm_slot_types[1] == "武器用" {
            1
        } else {
            0
        };
        charm.slot_type3 = if self.charm_slot_types[2] == "武器用" {
            1
        } else {
            0
        };
        charm.set_charm_disp_name();
        let disp = charm.disp_name().to_string();
        self.clude_rows = None;
        self.status = match self.sim.add_charm(charm) {
            Ok(()) => format!("護石追加完了：{}", disp),
            Err(error) => format!("エラー: {}", error),
        };
    }

    fn add_artian(&mut self) {
        let mut artian = Equipment::new_weapon();
        artian.init_artian();
        artian.name = Uuid::new_v4().to_string();
        artian.weapon_type = WeaponType::parse(&self.artian_type).unwrap_or_default();
        let disp_name = if self.artian_name.trim().is_empty() {
            self.sim.masters.new_artian_name(artian.weapon_type)
        } else {
            self.artian_name.clone()
        };
        artian.disp_name = Some(disp_name.clone());
        for selector in &self.artian_skills {
            if selector.name.is_empty() {
                continue;
            }
            if self
                .sim
                .masters
                .skills
                .iter()
                .any(|s| s.name == selector.name)
            {
                let skill = self.sim.masters.make_skill(&selector.name, selector.level);
                artian.skills.push(skill);
            }
        }
        self.clude_rows = None;
        self.status = match self.sim.add_artian(artian) {
            Ok(()) => format!("アーティア追加完了：{}", disp_name),
            Err(error) => format!("エラー: {}", error),
        };
    }

    fn draw_tabs(&mut self, ui: &mut egui::Ui) {
        let tabs = [
            (Tab::Skill, "スキル選択"),
            (Tab::Result, "検索結果"),
            (Tab::Clude, "除外・固定設定"),
            (Tab::Charm, "護石設定"),
            (Tab::Artian, "アーティア設定"),
            (Tab::Deco, "装飾品設定"),
            (Tab::MySet, "マイセット"),
            (Tab::License, "ライセンス・謝辞"),
        ];
        ui.horizontal(|ui| {
            for (tab, name) in tabs {
                if ui
                    .selectable_label(self.tab == tab, egui::RichText::new(name).size(16.0))
                    .clicked()
                {
                    self.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                ui.label(format!("v{}", APP_VERSION));
            });
        });
    }

    fn draw_status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(job) = &self.job {
                    match job.progress() {
                        Some(fraction) => {
                            ui.add(
                                egui::ProgressBar::new(fraction)
                                    .desired_width(180.0)
                                    .show_percentage(),
                            );
                        }
                        None => {
                            ui.spinner();
                        }
                    }
                    if ui.button("処理中断").clicked() {
                        job.cancel();
                    }
                } else {
                    ui.add_space(220.0);
                }
            });
        });
    }

    fn draw_skill_tab(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        egui::Panel::right("skill_side")
            .resizable(false)
            .default_size(300.0)
            .show(ui, |ui| {
                self.draw_skill_side(ui, &mut actions);
            });
        egui::Panel::bottom("skill_controls").show(ui, |ui| {
            self.draw_skill_controls(ui, &mut actions);
        });
        egui::ScrollArea::vertical()
            .id_salt("skill_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (category, names) in &self.skill_categories {
                    egui::CollapsingHeader::new(category)
                        .default_open(true)
                        .show(ui, |ui| {
                            let spacing_x = ui.spacing().item_spacing.x;
                            let skill_width = 210.0;
                            let fix_width = 65.0;
                            let entry_width = skill_width + spacing_x + fix_width;
                            let columns = ((ui.available_width() + spacing_x)
                                / (entry_width + spacing_x))
                                .floor()
                                .max(1.0) as usize;
                            for row in names.chunks(columns) {
                                ui.horizontal(|ui| {
                                    for name in row {
                                        let choice =
                                            self.skill_choices.entry(name.clone()).or_default();
                                        let selected = choice.level != 0 || choice.fixed;
                                        let levels: &[(i32, String)] = self
                                            .skill_levels
                                            .get(name.as_str())
                                            .map(|v| v.as_slice())
                                            .unwrap_or(&[]);
                                        let current = levels
                                            .iter()
                                            .find(|(level, _)| *level == choice.level)
                                            .map(|(_, label)| label.clone())
                                            .unwrap_or_else(|| {
                                                format!("{}Lv{}", name, choice.level)
                                            });
                                        let mut current = egui::RichText::new(current);
                                        if selected {
                                            current =
                                                current.color(egui::Color32::from_rgb(255, 140, 0));
                                        }
                                        ui.horizontal(|ui| {
                                            egui::ComboBox::from_id_salt(("skilllevel", name))
                                                .width(skill_width)
                                                .truncate()
                                                .selected_text(current)
                                                .show_ui(ui, |ui| {
                                                    for (level, label) in levels {
                                                        if ui
                                                            .selectable_label(
                                                                choice.level == *level,
                                                                label,
                                                            )
                                                            .clicked()
                                                        {
                                                            actions.push(Action::ApplySkill(
                                                                name.clone(),
                                                                *level,
                                                                choice.fixed,
                                                            ));
                                                        }
                                                    }
                                                });
                                            let fix_text =
                                                if choice.fixed { "固定" } else { "以上" };
                                            egui::ComboBox::from_id_salt(("skillfix", name))
                                                .width(fix_width)
                                                .selected_text(fix_text)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_label(!choice.fixed, "以上")
                                                        .clicked()
                                                    {
                                                        actions.push(Action::ApplySkill(
                                                            name.clone(),
                                                            choice.level,
                                                            false,
                                                        ));
                                                    }
                                                    if ui
                                                        .selectable_label(choice.fixed, "固定")
                                                        .clicked()
                                                    {
                                                        actions.push(Action::ApplySkill(
                                                            name.clone(),
                                                            choice.level,
                                                            true,
                                                        ));
                                                    }
                                                });
                                        });
                                    }
                                });
                            }
                        });
                }
            });
        for action in actions {
            self.apply_action(action);
        }
    }

    fn draw_skill_controls(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.separator();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("武器設定");
                    egui::ComboBox::from_id_salt("calcweapon")
                        .width(210.0)
                        .selected_text(if self.calc_mode == 0 {
                            SLOT_ONLY
                        } else {
                            CALC_WEAPON
                        })
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(self.calc_mode == 0, SLOT_ONLY)
                                .clicked()
                            {
                                actions.push(Action::SetCalcMode(0));
                            }
                            if ui
                                .selectable_label(self.calc_mode == 1, CALC_WEAPON)
                                .clicked()
                            {
                                actions.push(Action::SetCalcMode(1));
                            }
                        });
                });
                if self.calc_mode == 0 {
                    ui.horizontal(|ui| {
                        ui.label("武器選択");
                        egui::ComboBox::from_id_salt("slotweapon")
                            .width(210.0)
                            .selected_text(&self.slot_weapon)
                            .show_ui(ui, |ui| {
                                for weapon in &self.slot_weapons {
                                    if ui
                                        .selectable_label(&self.slot_weapon == weapon, weapon)
                                        .clicked()
                                    {
                                        actions.push(Action::SetSlotWeapon(weapon.clone()));
                                    }
                                }
                            });
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label("武器種選択");
                        egui::ComboBox::from_id_salt("weapontype")
                            .width(210.0)
                            .selected_text(&self.weapon_type)
                            .show_ui(ui, |ui| {
                                for weapon_type in WeaponType::names_without_none() {
                                    if ui
                                        .selectable_label(
                                            self.weapon_type == weapon_type,
                                            weapon_type,
                                        )
                                        .clicked()
                                    {
                                        actions
                                            .push(Action::SetWeaponType(weapon_type.to_string()));
                                    }
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("武器指定");
                        let display = self
                            .weapon_choices
                            .iter()
                            .find(|(value, _)| *value == self.selected_weapon)
                            .map(|(_, disp)| disp.clone())
                            .unwrap_or_else(|| self.selected_weapon.clone());
                        egui::ComboBox::from_id_salt("weapon")
                            .width(210.0)
                            .selected_text(display)
                            .show_ui(ui, |ui| {
                                for (value, disp) in &self.weapon_choices {
                                    if ui
                                        .selectable_label(self.selected_weapon == *value, disp)
                                        .clicked()
                                    {
                                        actions.push(Action::SetWeapon(value.clone()));
                                    }
                                }
                            });
                    });
                    if self.selected_weapon == SEARCH_WEAPON {
                        ui.horizontal(|ui| {
                            ui.label("最低攻撃力");
                            ui.text_edit_singleline(&mut self.min_attack);
                        });
                    }
                }
            });
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("防御力");
                    ui.add_sized([50.0, 20.0], egui::TextEdit::singleline(&mut self.def));
                });
                ui.horizontal(|ui| {
                    for (label, value) in [
                        ("火", &mut self.fire),
                        ("水", &mut self.water),
                        ("雷", &mut self.thunder),
                        ("氷", &mut self.ice),
                        ("龍", &mut self.dragon),
                    ] {
                        ui.label(label);
                        ui.add_sized([35.0, 20.0], egui::TextEdit::singleline(value));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("頑張り度");
                    ui.add_sized([100.0, 20.0], egui::TextEdit::singleline(&mut self.limit));
                });
                ui.checkbox(&mut self.transcending, "限界突破強化を使用する");
            });
            ui.vertical(|ui| {
                if ui.button("検索する").clicked() {
                    actions.push(Action::StartSearch);
                }
                if ui.button("追加スキル検索する").clicked() {
                    actions.push(Action::StartExtraSearch);
                }
                if ui.button("検索条件をリセット").clicked() {
                    actions.push(Action::Confirm(ConfirmAction::ResetCondition));
                }
            });
        });
    }

    fn draw_skill_side(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.horizontal_wrapped(|ui| {
            for (tab, name) in [
                (SubTab::Recent, "最近使ったスキル"),
                (SubTab::Extra, "追加スキル検索結果"),
                (SubTab::Condition, "マイ検索条件"),
                (SubTab::Special, "特殊検索オプション"),
            ] {
                if ui.selectable_label(self.skill_sub == tab, name).clicked() {
                    actions.push(Action::SetSubTab(tab));
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("skill_side_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.skill_sub {
                SubTab::Recent => {
                    let names = self.sim.masters.recent_skill_names.clone();
                    for name in names {
                        let levels = match self.skill_levels.get(&name) {
                            Some(levels) => levels,
                            None => continue,
                        };
                        ui.label(&name);
                        ui.horizontal_wrapped(|ui| {
                            for (level, _) in levels {
                                if *level == 0 {
                                    continue;
                                }
                                if ui.small_button(level.to_string()).clicked() {
                                    actions.push(Action::ApplyRecent(name.clone(), *level));
                                }
                            }
                        });
                    }
                }
                SubTab::Extra => {
                    let mut grouped: Vec<(String, Vec<i32>)> = Vec::new();
                    for skill in &self.extra_skills {
                        match grouped.last_mut() {
                            Some((name, levels)) if *name == skill.name => {
                                levels.push(skill.level)
                            }
                            _ => grouped.push((skill.name.clone(), vec![skill.level])),
                        }
                    }
                    for (name, levels) in grouped {
                        // search_extra_skill_impl already skips hidden levels,
                        // so every level here gets a button.
                        ui.label(&name);
                        ui.horizontal_wrapped(|ui| {
                            for level in levels {
                                if ui.small_button(level.to_string()).clicked() {
                                    actions.push(Action::ApplyRecent(name.clone(), level));
                                }
                            }
                        });
                    }
                }
                SubTab::Condition => {
                    if ui.button("現在の検索条件を保存する").clicked() {
                        actions.push(Action::AddMyCondition);
                    }
                    let conditions = self.sim.masters.my_conditions.clone();
                    for (index, condition) in conditions.iter().enumerate() {
                        if self.rename_index == Some(index) {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [120.0, 20.0],
                                    egui::TextEdit::singleline(&mut self.rename_input),
                                );
                                if ui.button("確定").clicked() {
                                    actions.push(Action::CommitRenameCondition);
                                }
                                if ui.button("キャンセル").clicked() {
                                    actions.push(Action::CancelRenameCondition);
                                }
                            });
                        } else {
                            ui.label(condition.disp_name.clone().unwrap_or_default());
                        }
                        ui.horizontal(|ui| {
                            if ui.button("適用").clicked() {
                                actions.push(Action::ApplyMyCondition(index));
                            }
                            if ui.button("名前変更").clicked() {
                                actions.push(Action::BeginRenameCondition(index));
                            }
                            if ui.button("削除").clicked() {
                                actions.push(Action::DeleteMyCondition(index));
                            }
                        });
                        egui::CollapsingHeader::new("詳細")
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.label(condition.description());
                            });
                        ui.separator();
                    }
                }
                SubTab::Special => {
                    let mut charm = self.best_charm;
                    if ui
                        .checkbox(&mut charm, "理論値護石検索(光おま)")
                        .changed()
                    {
                        actions.push(Action::ToggleBestCharm(charm));
                    }
                    ui.label(
                        "出現し得る護石を全て所持している仮定で検索を行います。\nこの機能で検索結果に出る理論値護石は、除外・固定・マイセット登録ができません。",
                    );
                    ui.separator();
                    let mut artian = self.best_artian;
                    if ui.checkbox(&mut artian, "理論値アーティア検索").changed() {
                        actions.push(Action::ToggleBestArtian(artian));
                    }
                    ui.label(
                        "出現し得るアーティア武器を全て所持している仮定で検索を行います。\n通常の検索条件を優先するため、「武器設定」が「武器を計算に含める」、「武器指定」が「指定しない(全武器から検索する)」の場合にのみ有効です。",
                    );
                }
            });
    }

    fn draw_result_tab(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        egui::Panel::right("result_detail")
            .resizable(false)
            .default_size(250.0)
            .show(ui, |ui| {
                if ui.button("この装備をマイセットに登録する").clicked() {
                    actions.push(Action::AddMySet);
                }
                let set = self
                    .selected_result
                    .and_then(|index| self.results.get(index))
                    .cloned();
                if let Some(set) = &set {
                    if ui.button("この装備をコピー").clicked() {
                        ui.ctx().copy_text(set.description());
                        self.status = "装備詳細をコピーしました".to_string();
                    }
                }
                if let Some(set) = set {
                    for equip in set.equipments() {
                        draw_equip_row(ui, equip, &mut actions);
                    }
                    ui.separator();
                    let description = set.description();
                    egui::ScrollArea::vertical()
                        .id_salt("result_description")
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(description).wrap());
                        });
                }
            });
        egui::Panel::bottom("result_buttons").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.remaining && ui.button("もっと検索する").clicked() {
                    actions.push(Action::StartSearchMore);
                }
                if self.no_result && ui.button("護石検索").clicked() {
                    actions.push(Action::StartCharmSearch);
                }
                if ui
                    .add_enabled(
                        !self.results.is_empty(),
                        egui::Button::new("検索結果をコピー"),
                    )
                    .on_hover_text("表示中の列順でTSV形式のテキストをクリップボードにコピーします")
                    .clicked()
                {
                    ui.ctx()
                        .copy_text(results_to_tsv(&self.results, &self.result_order));
                    self.status = format!("検索結果をコピーしました：{}件", self.results.len());
                }
                if self.remaining {
                    ui.label("結果が多い、または中断を行ったため検索を打ち切りました。");
                } else if self.no_result {
                    ui.label("検索結果は0件でした。どんな護石があれば実現できるか検索できます。");
                }
            });
        });
        let row_height = GRID_ROW_HEIGHT;
        let mut reordered = false;
        {
            let results = &self.results;
            let result_order = &mut self.result_order;
            let column_drag = &mut self.column_drag;
            let selected_result = self.selected_result;
            egui::ScrollArea::horizontal()
                .id_salt("result_h")
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let mut header_rects: Vec<(usize, egui::Rect)> = Vec::new();
                            let mut menu_action = None;
                            let column_count = result_order.len();
                            for (position, &column) in result_order.iter().enumerate() {
                                let width = if column == 0 {
                                    RESULT_DEFENSE_WIDTH
                                } else {
                                    RESULT_COLUMN_WIDTH
                                };
                                let response =
                                    header_response(ui, RESULT_HEADERS[column], Some(width));
                                track_column_header(
                                    ui.ctx(),
                                    column_drag,
                                    GridId::Result,
                                    column,
                                    &response,
                                    &mut header_rects,
                                );
                                header_context_menu(
                                    &response,
                                    column,
                                    position,
                                    column_count,
                                    &mut menu_action,
                                );
                            }
                            if let Some(action) = menu_action {
                                if apply_header_menu(action, result_order) {
                                    reordered = true;
                                }
                            }
                            if finish_column_drag(
                                ui.ctx(),
                                column_drag,
                                GridId::Result,
                                &header_rects,
                                result_order,
                            ) {
                                reordered = true;
                            }
                            paint_column_drag_target(
                                ui,
                                column_drag,
                                GridId::Result,
                                &header_rects,
                            );
                        });
                        egui::ScrollArea::vertical()
                            .id_salt("result_v")
                            .auto_shrink([false, false])
                            .show_rows(ui, row_height, results.len(), |ui, range| {
                                for index in range {
                                    let set = &results[index];
                                    let selected = selected_result == Some(index);
                                    let response = ui.horizontal(|ui| {
                                        for &column in result_order.iter() {
                                            if column == 0 {
                                                if ui
                                                    .add_sized(
                                                        [RESULT_DEFENSE_WIDTH, row_height],
                                                        egui::Button::selectable(
                                                            selected,
                                                            set.maxdef().to_string(),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(Action::SelectResult(index));
                                                }
                                            } else {
                                                ui.add_sized(
                                                    [RESULT_COLUMN_WIDTH, row_height],
                                                    egui::Label::new(result_cell_text(set, column))
                                                        .truncate(),
                                                );
                                            }
                                        }
                                    });
                                    if response.response.interact(egui::Sense::click()).clicked() {
                                        actions.push(Action::SelectResult(index));
                                    }
                                }
                            });
                    });
                });
        }
        if reordered {
            self.save_grid_orders();
        }
        for action in actions {
            self.apply_action(action);
        }
    }

    fn draw_clude_tab(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label("フィルタ");
                ui.horizontal(|ui| {
                    ui.label("名前：");
                    ui.add_sized(
                        [150.0, 20.0],
                        egui::TextEdit::singleline(&mut self.clude_filter_name),
                    );
                });
                ui.checkbox(
                    &mut self.clude_only,
                    "除外・固定が設定されている装備のみに絞る",
                );
                if ui.button("クリア").clicked() {
                    self.clude_filter_name.clear();
                    self.clude_only = false;
                }
            });
            ui.vertical(|ui| {
                ui.label("特殊操作(フィルタは解除されます)");
                if ui.button("除外・固定を全て解除").clicked() {
                    actions.push(Action::DeleteAllClude);
                }
                if ui.button("防具の除外・固定を全て解除").clicked() {
                    actions.push(Action::DeleteAllArmorClude);
                }
                if ui.button("武器の除外・固定を全て解除").clicked() {
                    actions.push(Action::DeleteAllWeaponClude);
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.selectable_label(self.clude_tab == 0, "防具").clicked() {
                actions.push(Action::SetCludeTab(0));
            }
            if ui.selectable_label(self.clude_tab == 1, "武器").clicked() {
                actions.push(Action::SetCludeTab(1));
            }
        });
        let cludes: HashMap<String, CludeKind> = self
            .sim
            .masters
            .cludes
            .iter()
            .map(|clude| (clude.name.clone(), clude.kind))
            .collect();
        let headers: Vec<String> = if self.clude_tab == 0 {
            ["頭", "胴", "腕", "腰", "足", "護石", "装飾品"]
                .iter()
                .map(|h| h.to_string())
                .collect()
        } else {
            WEAPON_TYPES
                .iter()
                .map(|w| w.as_str().to_string())
                .collect()
        };
        // Rows are rebuilt only when the tab, filter or clude list changes;
        // rebuilding a ~1000-row table every frame was the tab's main cost.
        let stale = match &self.clude_rows {
            Some(cache) => {
                cache.tab != self.clude_tab
                    || cache.filter != self.clude_filter_name
                    || cache.only != self.clude_only
                    || cache.cludes != self.sim.masters.cludes
            }
            None => true,
        };
        if stale {
            let rows = if self.clude_tab == 0 {
                build_armor_rows(
                    &self.sim.masters,
                    &self.clude_filter_name,
                    self.clude_only,
                    &cludes,
                )
            } else {
                build_weapon_rows(
                    &self.sim.masters,
                    &self.clude_filter_name,
                    self.clude_only,
                    &cludes,
                )
            };
            self.clude_rows = Some(CludeRowCache {
                tab: self.clude_tab,
                filter: self.clude_filter_name.clone(),
                only: self.clude_only,
                cludes: self.sim.masters.cludes.clone(),
                rows,
            });
        }
        let rows = &self.clude_rows.as_ref().unwrap().rows;
        let row_height = 66.0;
        egui::ScrollArea::horizontal()
            .id_salt("clude_h")
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        for header in &headers {
                            ui.add_sized(
                                [145.0, 16.0],
                                egui::Label::new(egui::RichText::new(header).strong()),
                            );
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("clude_rows")
                        .auto_shrink([false, false])
                        .show_rows(ui, row_height, rows.len(), |ui, range| {
                            for row in &rows[range] {
                                ui.horizontal(|ui| {
                                    for cell in &row.cells {
                                        clude_cell(ui, cell, &cludes, &mut actions);
                                    }
                                });
                            }
                        });
                });
            });
        for action in actions {
            self.apply_action(action);
        }
    }

    fn draw_charm_tab(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        egui::Panel::left("charm_form")
            .resizable(false)
            .default_size(280.0)
            .show(ui, |ui| {
                for index in 0..self.charm_skills.len() {
                    let names = self.skill_names.for_selector(&self.charm_skills[index]);
                    draw_skill_selector(
                        ui,
                        &mut self.charm_skills[index],
                        &self.sim.view.no_skill_name,
                        names,
                        &mut actions,
                        index,
                        true,
                    );
                }
                for index in 0..3 {
                    ui.horizontal(|ui| {
                        ui.label(format!("スロット{}", index + 1));
                        egui::ComboBox::from_id_salt(("charmsize", index))
                            .width(40.0)
                            .selected_text(&self.charm_slot_sizes[index])
                            .show_ui(ui, |ui| {
                                let max = self.sim.logic.max_slot_size;
                                for size in 0..=max {
                                    let text = size.to_string();
                                    if ui
                                        .selectable_label(
                                            self.charm_slot_sizes[index] == text,
                                            &text,
                                        )
                                        .clicked()
                                    {
                                        self.charm_slot_sizes[index] = text.clone();
                                    }
                                }
                            });
                        egui::ComboBox::from_id_salt(("charmtype", index))
                            .width(70.0)
                            .selected_text(&self.charm_slot_types[index])
                            .show_ui(ui, |ui| {
                                for slot_type in ["防具用", "武器用"] {
                                    if ui
                                        .selectable_label(
                                            self.charm_slot_types[index] == slot_type,
                                            slot_type,
                                        )
                                        .clicked()
                                    {
                                        self.charm_slot_types[index] = slot_type.to_string();
                                    }
                                }
                            });
                        if ui.small_button("クリア").clicked() {
                            actions.push(Action::ClearCharmSlot(index));
                        }
                    });
                }
                if ui.button("登録する").clicked() {
                    actions.push(Action::AddCharm);
                }
                ui.separator();
                if ui
                    .button("護石インポート")
                    .on_hover_text("泣シミュの「お守りコピペ」でエクスポートした内容を読み込みます")
                    .clicked()
                {
                    actions.push(Action::ImportCharms);
                }
            });
        let charms = &self.sim.masters.additional_charms;
        egui::ScrollArea::vertical()
            .id_salt("charm_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        egui::Grid::new("charmgrid")
                            .striped(true)
                            .spacing([8.0, 6.0])
                            .show(ui, |ui| {
                                ui.strong("詳細");
                                ui.strong("操作");
                                ui.strong("");
                                ui.end_row();
                                for (index, charm) in charms.iter().enumerate() {
                                    ui.label(charm.disp_name());
                                    ui.horizontal(|ui| {
                                        if ui.small_button("削除").clicked() {
                                            actions.push(Action::DeleteCharm(charm.name.clone()));
                                        }
                                        if index > 0 && ui.small_button("上へ").clicked() {
                                            actions.push(Action::MoveCharm(index, index - 1));
                                        }
                                        if index + 1 < charms.len()
                                            && ui.small_button("下へ").clicked()
                                        {
                                            actions.push(Action::MoveCharm(index, index + 1));
                                        }
                                    });
                                    ui.label(charm_upper_text(charm));
                                    ui.end_row();
                                }
                            });
                    });
            });
        for action in actions {
            self.apply_action(action);
        }
    }

    fn draw_artian_tab(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        egui::Panel::left("artian_form")
            .resizable(false)
            .default_size(280.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("武器種：");
                    egui::ComboBox::from_id_salt("artiantype")
                        .width(120.0)
                        .selected_text(&self.artian_type)
                        .show_ui(ui, |ui| {
                            for weapon_type in WeaponType::names_without_none() {
                                if ui
                                    .selectable_label(self.artian_type == weapon_type, weapon_type)
                                    .clicked()
                                {
                                    self.artian_type = weapon_type.to_string();
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("名前：");
                    ui.add_sized(
                        [120.0, 20.0],
                        egui::TextEdit::singleline(&mut self.artian_name),
                    );
                });
                for index in 0..self.artian_skills.len() {
                    let names = self.skill_names.for_selector(&self.artian_skills[index]);
                    draw_skill_selector(
                        ui,
                        &mut self.artian_skills[index],
                        &self.sim.view.no_skill_name,
                        names,
                        &mut actions,
                        index,
                        false,
                    );
                }
                if ui.button("登録する").clicked() {
                    actions.push(Action::AddArtian);
                }
            });
        let artians = &self.sim.masters.artians;
        egui::ScrollArea::vertical()
            .id_salt("artian_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        egui::Grid::new("artiangrid")
                            .striped(true)
                            .spacing([8.0, 6.0])
                            .show(ui, |ui| {
                                ui.strong("武器種");
                                ui.strong("名前");
                                ui.strong("スキル");
                                ui.strong("操作");
                                ui.end_row();
                                for (index, artian) in artians.iter().enumerate() {
                                    ui.label(artian.weapon_type.to_string());
                                    ui.label(artian.disp_name());
                                    ui.label(
                                        artian
                                            .skills
                                            .iter()
                                            .map(|s| s.name.clone())
                                            .collect::<Vec<_>>()
                                            .join(", "),
                                    );
                                    ui.horizontal(|ui| {
                                        if ui.small_button("削除").clicked() {
                                            actions.push(Action::DeleteArtian(artian.name.clone()));
                                        }
                                        if index > 0 && ui.small_button("上へ").clicked() {
                                            actions.push(Action::MoveArtian(index, index - 1));
                                        }
                                        if index + 1 < artians.len()
                                            && ui.small_button("下へ").clicked()
                                        {
                                            actions.push(Action::MoveArtian(index, index + 1));
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
            });
        for action in actions {
            self.apply_action(action);
        }
    }

    fn draw_deco_tab(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label("フィルタ");
                ui.horizontal(|ui| {
                    ui.label("装飾品名：");
                    ui.add_sized(
                        [150.0, 20.0],
                        egui::TextEdit::singleline(&mut self.deco_filter_name),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("スキル名：");
                    ui.add_sized(
                        [150.0, 20.0],
                        egui::TextEdit::singleline(&mut self.deco_filter_skill),
                    );
                });
                if ui.button("クリア").clicked() {
                    self.deco_filter_name.clear();
                    self.deco_filter_skill.clear();
                }
            });
            ui.vertical(|ui| {
                ui.label("特殊操作(フィルタは解除されます)");
                if ui.button("全装飾品を0に").clicked() {
                    actions.push(Action::SetAllDeco(0));
                }
                if ui.button("全装飾品を7に").clicked() {
                    actions.push(Action::SetAllDeco(7));
                }
            });
        });
        ui.separator();
        let mut groups: Vec<(String, Vec<&Equipment>)> = Vec::new();
        for deco in self.sim.masters.decos.iter() {
            if !self.deco_filter_name.is_empty()
                && !deco.disp_name().contains(&self.deco_filter_name)
            {
                continue;
            }
            if !self.deco_filter_skill.is_empty()
                && !deco
                    .skills
                    .iter()
                    .any(|s| s.name.contains(&self.deco_filter_skill))
            {
                continue;
            }
            let category = deco.deco_category();
            if let Some((_, list)) = groups.iter_mut().find(|(name, _)| *name == category) {
                list.push(deco);
            } else {
                groups.push((category, vec![deco]));
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("deco_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (category, decos) in groups {
                    egui::CollapsingHeader::new(category)
                        .default_open(true)
                        .show(ui, |ui| {
                            draw_deco_items(ui, &decos, &mut actions);
                        });
                }
            });
        for action in actions {
            self.apply_action(action);
        }
    }

    fn draw_myset_tab(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        egui::Panel::right("myset_detail")
            .resizable(false)
            .default_size(250.0)
            .show(ui, |ui| {
                if ui.button("この装備をマイセットから削除する").clicked() {
                    actions.push(Action::DeleteMySet);
                }
                if ui.button("この装備のスキルを検索条件に入力する").clicked() {
                    actions.push(Action::InputMySetCondition);
                }
                ui.horizontal(|ui| {
                    ui.label("名前：");
                    ui.add_sized(
                        [100.0, 20.0],
                        egui::TextEdit::singleline(&mut self.my_name_input),
                    );
                    if ui.button("名前変更").clicked() {
                        actions.push(Action::ChangeMySetName);
                    }
                });
                if let Some(index) = self.my_selected {
                    ui.horizontal(|ui| {
                        if index > 0 && ui.small_button("上へ").clicked() {
                            actions.push(Action::MoveMySet(index, index - 1));
                        }
                        let count = self.sim.masters.my_sets.len();
                        if index + 1 < count && ui.small_button("下へ").clicked() {
                            actions.push(Action::MoveMySet(index, index + 1));
                        }
                    });
                }
                let set = self
                    .my_selected
                    .and_then(|index| self.sim.masters.my_sets.get(index).cloned());
                if let Some(set) = set {
                    if ui.button("この装備をコピー").clicked() {
                        ui.ctx().copy_text(set.description());
                        self.status = "装備詳細をコピーしました".to_string();
                    }
                    for equip in set.equipments() {
                        draw_equip_row(ui, equip, &mut actions);
                    }
                    ui.separator();
                    let description = set.description();
                    egui::ScrollArea::vertical()
                        .id_salt("myset_description")
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(description).wrap());
                        });
                }
            });
        let sets = &self.sim.masters.my_sets;
        let mut reordered = false;
        {
            let myset_order = &mut self.myset_order;
            let column_drag = &mut self.column_drag;
            let my_selected = self.my_selected;
            egui::ScrollArea::both()
                .id_salt("myset_list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("mysetgrid").striped(true).show(ui, |ui| {
                        let mut header_rects: Vec<(usize, egui::Rect)> = Vec::new();
                        let mut menu_action = None;
                        let column_count = myset_order.len();
                        for (position, &column) in myset_order.iter().enumerate() {
                            let response = header_response(ui, MYSET_HEADERS[column], None);
                            track_column_header(
                                ui.ctx(),
                                column_drag,
                                GridId::MySet,
                                column,
                                &response,
                                &mut header_rects,
                            );
                            header_context_menu(
                                &response,
                                column,
                                position,
                                column_count,
                                &mut menu_action,
                            );
                        }
                        ui.end_row();
                        if let Some(action) = menu_action {
                            if apply_header_menu(action, myset_order) {
                                reordered = true;
                            }
                        }
                        if finish_column_drag(
                            ui.ctx(),
                            column_drag,
                            GridId::MySet,
                            &header_rects,
                            myset_order,
                        ) {
                            reordered = true;
                        }
                        paint_column_drag_target(ui, column_drag, GridId::MySet, &header_rects);
                        for (index, set) in sets.iter().enumerate() {
                            for &column in myset_order.iter() {
                                if column == 2 {
                                    if ui
                                        .selectable_label(my_selected == Some(index), &set.name)
                                        .clicked()
                                    {
                                        actions.push(Action::SelectMySet(index));
                                    }
                                } else {
                                    ui.label(myset_cell_text(set, column));
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
        }
        if reordered {
            self.save_grid_orders();
        }
        for action in actions {
            self.apply_action(action);
        }
    }

    fn draw_license_tab(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("license")
            .show(ui, |ui| {
                ui.heading("WildsSim Rust");
                ui.label("オリジナル: https://github.com/EXXXI/WildsSim (MIT License)");
                ui.separator();
                ui.columns(2, |columns| {
                    columns[0].label(license_text());
                    columns[1].label(LICENSE_EXPLANATION);
                });
                ui.separator();
                ui.label(format!("データフォルダ: {}", self.data_root.display()));
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_job();
        if self.busy() {
            // Most searches end within a frame or two, so waiting longer would show.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        egui::Panel::top("tabs").show(ui, |ui| self.draw_tabs(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.draw_status(ui));
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Skill => self.draw_skill_tab(ui),
            Tab::Result => self.draw_result_tab(ui),
            Tab::Clude => self.draw_clude_tab(ui),
            Tab::Charm => self.draw_charm_tab(ui),
            Tab::Artian => self.draw_artian_tab(ui),
            Tab::Deco => self.draw_deco_tab(ui),
            Tab::MySet => self.draw_myset_tab(ui),
            Tab::License => self.draw_license_tab(ui),
        });
        self.draw_charm_paste(&ctx);
        self.draw_confirm(&ctx);
        self.draw_error(&ctx);
    }
}

impl App {
    fn draw_confirm(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &mut self.confirm else {
            return;
        };
        // Modal: moving a set behind the question would make its index name another one.
        let mut answer = None;
        let response = egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.strong(confirm.title);
            ui.label(&confirm.message);
            ui.horizontal(|ui| {
                if ui.button("はい").clicked() {
                    answer = Some(true);
                }
                let no = ui.button("いいえ");
                // Focus would stay on the button behind, out of reach of the Tab key.
                if !std::mem::replace(&mut confirm.focused, true) {
                    no.request_focus();
                }
                if no.clicked() {
                    answer = Some(false);
                }
            });
        });
        if response.should_close() {
            answer = answer.or(Some(false));
        }
        if let Some(yes) = answer {
            let confirm = self.confirm.take();
            if let Some(confirm) = confirm.filter(|_| yes) {
                self.execute_confirm(confirm.action);
            }
        }
    }

    fn draw_error(&mut self, ctx: &egui::Context) {
        let mut close = false;
        if let Some(message) = &self.error {
            egui::Window::new("エラー")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(message);
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                });
        }
        if close {
            self.error = None;
        }
    }
}

struct CellSpec {
    name: Option<String>,
    disp: String,
    kind: Option<EquipKind>,
}

struct RowSpec {
    cells: Vec<CellSpec>,
}

fn make_cell(equip: Option<&Equipment>) -> CellSpec {
    match equip {
        Some(equip) => CellSpec {
            name: Some(equip.name.clone()),
            disp: equip.disp_name().to_string(),
            kind: Some(equip.kind),
        },
        None => CellSpec {
            name: None,
            disp: String::new(),
            kind: None,
        },
    }
}

fn filtered_equips<'a>(
    equips: &'a [Equipment],
    filter: &str,
    only: bool,
    cludes: &HashMap<String, CludeKind>,
) -> Vec<&'a Equipment> {
    equips
        .iter()
        .filter(|equip| {
            (filter.is_empty() || equip.disp_name().contains(filter))
                && (!only || cludes.contains_key(&equip.name))
        })
        .collect()
}

fn build_armor_rows(
    masters: &Masters,
    filter: &str,
    only: bool,
    cludes: &HashMap<String, CludeKind>,
) -> Vec<RowSpec> {
    let armors = [
        filtered_equips(&masters.heads, filter, only, cludes),
        filtered_equips(&masters.bodys, filter, only, cludes),
        filtered_equips(&masters.arms, filter, only, cludes),
        filtered_equips(&masters.waists, filter, only, cludes),
        filtered_equips(&masters.legs, filter, only, cludes),
    ];
    let mut charm_list: Vec<&Equipment> = masters.charms.iter().collect();
    charm_list.extend(masters.additional_charms.iter());
    let charm_list = charm_list
        .into_iter()
        .filter(|equip| {
            (filter.is_empty() || equip.disp_name().contains(filter))
                && (!only || cludes.contains_key(&equip.name))
        })
        .collect::<Vec<_>>();
    let deco_list = filtered_equips(&masters.decos, filter, only, cludes);
    let mut row_nos: Vec<i32> = Vec::new();
    for list in &armors {
        for equip in list {
            if !row_nos.contains(&equip.row_no) {
                row_nos.push(equip.row_no);
            }
        }
    }
    row_nos.sort();
    let mut rows: Vec<RowSpec> = Vec::new();
    for row_no in row_nos {
        let lists: Vec<Vec<&Equipment>> = armors
            .iter()
            .map(|list| {
                list.iter()
                    .filter(|e| e.row_no == row_no)
                    .copied()
                    .collect()
            })
            .collect();
        let max = lists.iter().map(|list| list.len()).max().unwrap_or(0);
        for i in 0..max {
            let mut cells = Vec::new();
            for list in &lists {
                cells.push(make_cell(list.get(i).copied()));
            }
            cells.push(make_cell(charm_list.get(rows.len()).copied()));
            cells.push(make_cell(deco_list.get(rows.len()).copied()));
            rows.push(RowSpec { cells });
        }
    }
    while rows.len() < charm_list.len().max(deco_list.len()) {
        let index = rows.len();
        let mut cells = vec![
            make_cell(None),
            make_cell(None),
            make_cell(None),
            make_cell(None),
            make_cell(None),
        ];
        cells.push(make_cell(charm_list.get(index).copied()));
        cells.push(make_cell(deco_list.get(index).copied()));
        rows.push(RowSpec { cells });
    }
    rows
}

fn build_weapon_rows(
    masters: &Masters,
    filter: &str,
    only: bool,
    cludes: &HashMap<String, CludeKind>,
) -> Vec<RowSpec> {
    let mut lists: Vec<Vec<&Equipment>> = Vec::new();
    for weapon_type in WEAPON_TYPES {
        let list = masters
            .weapons
            .iter()
            .chain(masters.artians.iter())
            .filter(|weapon| weapon.weapon_type == weapon_type)
            .filter(|equip| {
                (filter.is_empty() || equip.disp_name().contains(filter))
                    && (!only || cludes.contains_key(&equip.name))
            })
            .collect::<Vec<_>>();
        lists.push(list);
    }
    let mut row_nos: Vec<i32> = Vec::new();
    for list in &lists {
        for equip in list {
            if !row_nos.contains(&equip.row_no) {
                row_nos.push(equip.row_no);
            }
        }
    }
    row_nos.sort();
    let mut rows = Vec::new();
    for row_no in row_nos {
        let lists: Vec<Vec<&Equipment>> = lists
            .iter()
            .map(|list| {
                list.iter()
                    .filter(|e| e.row_no == row_no)
                    .copied()
                    .collect()
            })
            .collect();
        let max = lists.iter().map(|list| list.len()).max().unwrap_or(0);
        for i in 0..max {
            let cells = lists
                .iter()
                .map(|list| make_cell(list.get(i).copied()))
                .collect();
            rows.push(RowSpec { cells });
        }
    }
    rows
}

fn clude_cell(
    ui: &mut egui::Ui,
    cell: &CellSpec,
    cludes: &HashMap<String, CludeKind>,
    actions: &mut Vec<Action>,
) {
    ui.vertical(|ui| {
        ui.add_sized([145.0, 16.0], egui::Label::new(&cell.disp).truncate());
        if let Some(name) = &cell.name {
            let kind = cludes.get(name).copied();
            let mut exclude = kind == Some(CludeKind::Exclude);
            let mut include = kind == Some(CludeKind::Include);
            if ui.checkbox(&mut exclude, "除外").changed() {
                if exclude {
                    actions.push(Action::AddExclude(name.clone()));
                } else {
                    actions.push(Action::DeleteClude(name.clone()));
                }
            }
            let can_include = !matches!(cell.kind, Some(EquipKind::Deco) | Some(EquipKind::Weapon));
            if ui
                .add_enabled(can_include, egui::Checkbox::new(&mut include, "固定"))
                .changed()
            {
                if include {
                    actions.push(Action::AddInclude(name.clone()));
                } else {
                    actions.push(Action::DeleteClude(name.clone()));
                }
            }
        } else {
            ui.label("");
            ui.label("");
        }
    });
}

fn result_cell_text(set: &EquipSet, column: usize) -> String {
    match column {
        0 => set.maxdef().to_string(),
        1 => set.weapon.disp_name().to_string(),
        2 => set.head.disp_name().to_string(),
        3 => set.body.disp_name().to_string(),
        4 => set.arm.disp_name().to_string(),
        5 => set.waist.disp_name().to_string(),
        6 => set.leg.disp_name().to_string(),
        7 => set.charm.disp_name().to_string(),
        8 => set.fire().to_string(),
        9 => set.water().to_string(),
        10 => set.thunder().to_string(),
        11 => set.ice().to_string(),
        12 => set.dragon().to_string(),
        13 => set.deco_name_csv(),
        14 => set.skills_disp(),
        _ => String::new(),
    }
}

fn myset_cell_text(set: &EquipSet, column: usize) -> String {
    match column {
        0 => set.maxdef().to_string(),
        1 => set.weapon.disp_name().to_string(),
        2 => set.name.clone(),
        3 => set.skills_disp(),
        4 => set.fire().to_string(),
        5 => set.water().to_string(),
        6 => set.thunder().to_string(),
        7 => set.ice().to_string(),
        8 => set.dragon().to_string(),
        9 => set.head.disp_name().to_string(),
        10 => set.body.disp_name().to_string(),
        11 => set.arm.disp_name().to_string(),
        12 => set.waist.disp_name().to_string(),
        13 => set.leg.disp_name().to_string(),
        14 => set.charm.disp_name().to_string(),
        15 => set.deco_name_csv(),
        _ => String::new(),
    }
}

fn results_to_tsv(results: &[EquipSet], order: &[usize]) -> String {
    let mut lines = Vec::with_capacity(results.len() + 1);
    lines.push(
        order
            .iter()
            .map(|&column| RESULT_HEADERS.get(column).copied().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\t"),
    );
    for set in results {
        lines.push(
            order
                .iter()
                .map(|&column| tsv_cell(&result_cell_text(set, column)))
                .collect::<Vec<_>>()
                .join("\t"),
        );
    }
    lines.join("\r\n")
}

fn tsv_cell(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}

fn header_response(ui: &mut egui::Ui, title: &str, width: Option<f32>) -> egui::Response {
    let label =
        egui::Label::new(egui::RichText::new(title).strong()).sense(egui::Sense::click_and_drag());
    let response = match width {
        Some(width) => ui.add_sized([width, GRID_ROW_HEIGHT], label),
        None => ui.add(label),
    };
    response.on_hover_text("ドラッグで列を並べ替え / 右クリックでメニュー")
}

fn header_context_menu(
    response: &egui::Response,
    column: usize,
    position: usize,
    column_count: usize,
    action: &mut Option<HeaderMenuAction>,
) {
    response.context_menu(|ui| {
        if ui
            .add_enabled(position > 0, egui::Button::new("左へ移動"))
            .clicked()
        {
            *action = Some(HeaderMenuAction::MoveLeft(column));
            ui.close();
        }
        if ui
            .add_enabled(position + 1 < column_count, egui::Button::new("右へ移動"))
            .clicked()
        {
            *action = Some(HeaderMenuAction::MoveRight(column));
            ui.close();
        }
        ui.separator();
        if ui.button("列順を初期化").clicked() {
            *action = Some(HeaderMenuAction::Reset);
            ui.close();
        }
    });
}

// Returns true when the order should be saved.
fn apply_header_menu(action: HeaderMenuAction, order: &mut Vec<usize>) -> bool {
    match action {
        HeaderMenuAction::MoveLeft(column) => {
            let Some(position) = order.iter().position(|&c| c == column) else {
                return false;
            };
            if position == 0 {
                return false;
            }
            order.swap(position - 1, position);
            true
        }
        HeaderMenuAction::MoveRight(column) => {
            let Some(position) = order.iter().position(|&c| c == column) else {
                return false;
            };
            if position + 1 >= order.len() {
                return false;
            }
            order.swap(position, position + 1);
            true
        }
        // Always save so a corrupt gridConfig.csv is replaced with a valid one.
        HeaderMenuAction::Reset => {
            *order = (0..order.len()).collect();
            true
        }
    }
}

fn track_column_header(
    ctx: &egui::Context,
    state: &mut ColumnDragState,
    grid: GridId,
    column: usize,
    response: &egui::Response,
    rects: &mut Vec<(usize, egui::Rect)>,
) {
    if response.drag_started_by(egui::PointerButton::Primary) {
        state.active = Some(ColumnDrag { grid, column });
        egui::Popup::close_all(ctx);
    }
    rects.push((column, response.rect));
}

// Returns true when the order changed.
fn finish_column_drag(
    ctx: &egui::Context,
    state: &mut ColumnDragState,
    grid: GridId,
    rects: &[(usize, egui::Rect)],
    order: &mut Vec<usize>,
) -> bool {
    let Some(active) = state.active else {
        return false;
    };
    if active.grid != grid {
        state.active = None;
        state.hovered = None;
        return false;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let hovered_column = pointer.and_then(|pos| column_at(rects, pos));
    state.hovered = hovered_column.map(|column| ColumnDrag { grid, column });
    let cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    // Also stop when the button is no longer held: a release outside the window
    // can arrive without a release event.
    let released = ctx.input(|i| {
        i.pointer.button_released(egui::PointerButton::Primary) || !i.pointer.primary_down()
    });
    if !cancel && !released {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        return false;
    }
    state.active = None;
    state.hovered = None;
    if cancel {
        return false;
    }
    match hovered_column {
        Some(target) => move_column(order, active.column, target),
        None => false,
    }
}

// Header labels are left-aligned at their column's start, so the span up to the
// next header covers the whole column even when the body cells are much wider
// than the label (for example the my-set skill column).
fn column_at(rects: &[(usize, egui::Rect)], pos: egui::Pos2) -> Option<usize> {
    let first = rects.first()?;
    let row_top = rects
        .iter()
        .map(|(_, rect)| rect.min.y)
        .fold(f32::INFINITY, f32::min);
    let row_bottom = rects
        .iter()
        .map(|(_, rect)| rect.max.y)
        .fold(f32::NEG_INFINITY, f32::max);
    if pos.y < row_top - 4.0 || pos.y > row_bottom + 8.0 || pos.x < first.1.left() - 30.0 {
        return None;
    }
    for (index, (column, rect)) in rects.iter().enumerate() {
        let next_left = rects.get(index + 1).map(|(_, next)| next.left());
        if pos.x >= rect.left() && next_left.is_none_or(|next| pos.x < next) {
            return Some(*column);
        }
    }
    // Left margin before the first header belongs to the first column.
    Some(first.0)
}

fn paint_column_drag_target(
    ui: &egui::Ui,
    state: &ColumnDragState,
    grid: GridId,
    rects: &[(usize, egui::Rect)],
) {
    let Some(hovered) = state.hovered else {
        return;
    };
    if hovered.grid != grid {
        return;
    }
    if let Some((_, rect)) = rects.iter().find(|(column, _)| *column == hovered.column) {
        ui.painter().rect_filled(
            *rect,
            2.0,
            ui.visuals().widgets.hovered.bg_fill.gamma_multiply(0.5),
        );
        ui.painter().rect_stroke(
            *rect,
            2.0,
            egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
}

fn normal_selector() -> SkillSelectorState {
    SkillSelectorState {
        name: String::new(),
        level: 0,
        levels: vec![(0, String::new())],
        group_only: false,
        series_only: false,
    }
}

fn artian_selector(index: usize, count: usize) -> SkillSelectorState {
    SkillSelectorState {
        name: String::new(),
        level: 0,
        levels: vec![(0, String::new())],
        group_only: count >= 2 && index == 0,
        series_only: count >= 2 && index == 1,
    }
}

fn set_selector_name(selector: &mut SkillSelectorState, name: &str, artian: bool, sim: &Simulator) {
    selector.name = name.to_string();
    let master = sim.masters.skills.iter().find(|s| s.name == name);
    let master = match master {
        Some(master) => master,
        None => {
            selector.level = 0;
            selector.levels = vec![(0, String::new())];
            return;
        }
    };
    if selector.group_only && (master.category != "グループスキル" || !master.can_with_artian)
    {
        selector.level = 0;
        selector.levels = vec![(0, String::new())];
        return;
    }
    if selector.series_only && (master.category != "シリーズスキル" || !master.can_with_artian)
    {
        selector.level = 0;
        selector.levels = vec![(0, String::new())];
        return;
    }
    if artian {
        selector.levels = vec![(1, "1".to_string())];
        selector.level = 1;
    } else {
        selector.levels = (0..=master.level)
            .rev()
            .map(|level| (level, level.to_string()))
            .collect();
        selector.level = master.level;
    }
}

// Lay out complete name + count pairs per row. egui's horizontal_wrapped
// can split a label from its combo or clip a nested row at the right edge.
fn draw_deco_items(ui: &mut egui::Ui, decos: &[&Equipment], actions: &mut Vec<Action>) {
    let spacing = ui.spacing().item_spacing.x;
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let text_color = ui.visuals().text_color();
    let available = ui.available_width().max(1.0);
    let max_name_width = (available - spacing - DECO_COMBO_WIDTH - DECO_ITEM_MARGIN).max(16.0);
    let mut row: Vec<&Equipment> = Vec::new();
    let mut row_width = 0.0_f32;
    let flush = |ui: &mut egui::Ui, row: &mut Vec<&Equipment>, actions: &mut Vec<Action>| {
        if row.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            for deco in row.drain(..) {
                draw_deco_item(ui, deco, actions, max_name_width);
            }
        });
    };
    for &deco in decos {
        let name_width = ui
            .painter()
            .layout_no_wrap(deco.disp_name().to_string(), font_id.clone(), text_color)
            .size()
            .x;
        let item_width =
            name_width.min(max_name_width) + spacing + DECO_COMBO_WIDTH + DECO_ITEM_MARGIN;
        if !row.is_empty() && row_width + spacing + item_width > available {
            flush(ui, &mut row, actions);
            row_width = 0.0;
        }
        row_width = if row.is_empty() {
            item_width
        } else {
            row_width + spacing + item_width
        };
        row.push(deco);
    }
    flush(ui, &mut row, actions);
}

fn draw_deco_item(
    ui: &mut egui::Ui,
    deco: &Equipment,
    actions: &mut Vec<Action>,
    max_name_width: f32,
) {
    let name = deco.disp_name();
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let name_width = ui
        .painter()
        .layout_no_wrap(name.to_string(), font_id, ui.visuals().text_color())
        .size()
        .x;
    if name_width > max_name_width {
        ui.add_sized(
            [max_name_width, ui.spacing().interact_size.y],
            egui::Label::new(name).truncate(),
        )
        .on_hover_text(name);
    } else {
        ui.label(name);
    }
    egui::ComboBox::from_id_salt(("decocount", deco.name.clone()))
        .width(40.0)
        .selected_text(deco.deco_count.to_string())
        .show_ui(ui, |ui| {
            for count in 0..=7 {
                if ui
                    .selectable_label(deco.deco_count == count, count.to_string())
                    .clicked()
                {
                    actions.push(Action::SetDecoCount(deco.name.clone(), count));
                }
            }
        });
}

fn draw_skill_selector(
    ui: &mut egui::Ui,
    selector: &mut SkillSelectorState,
    no_skill_name: &str,
    names: &[String],
    actions: &mut Vec<Action>,
    index: usize,
    charm: bool,
) {
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("selectorname", charm, index))
            .width(115.0)
            .selected_text(if selector.name.is_empty() {
                if selector.group_only {
                    "グループスキル"
                } else if selector.series_only {
                    "シリーズスキル"
                } else {
                    no_skill_name
                }
            } else {
                selector.name.as_str()
            })
            .show_ui(ui, |ui| {
                for name in names {
                    if ui
                        .selectable_label(selector.name == name.as_str(), name)
                        .clicked()
                    {
                        let value = name.clone();
                        if charm {
                            actions.push(Action::SetCharmSkillName(index, value));
                        } else {
                            actions.push(Action::SetArtianSkillName(index, value));
                        }
                    }
                }
            });
        if charm {
            egui::ComboBox::from_id_salt(("selectorlevel", index))
                .width(45.0)
                .selected_text(selector.level.to_string())
                .show_ui(ui, |ui| {
                    for (level, label) in &selector.levels {
                        if ui
                            .selectable_label(selector.level == *level, label)
                            .clicked()
                        {
                            actions.push(Action::SetCharmSkillLevel(index, *level));
                        }
                    }
                });
        } else {
            ui.label(selector.level.to_string());
        }
        if ui.small_button("クリア").clicked() {
            if charm {
                actions.push(Action::ClearCharmSkill(index));
            } else {
                actions.push(Action::ClearArtianSkill(index));
            }
        }
    });
}

fn draw_equip_row(ui: &mut egui::Ui, equip: &Equipment, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.add_sized([40.0, 18.0], egui::Label::new(equip.kind.str_with_colon()));
        ui.add_sized([95.0, 18.0], egui::Label::new(equip.disp_name()).truncate());
        if ui.small_button("除外").clicked() {
            actions.push(Action::AddExclude(equip.name.clone()));
        }
        let can_include = equip.kind != EquipKind::Deco && equip.kind != EquipKind::Weapon;
        if ui
            .add_enabled(can_include, egui::Button::new("固定").small())
            .clicked()
        {
            actions.push(Action::AddInclude(equip.name.clone()));
        }
    });
}

fn charm_upper_text(charm: &Equipment) -> String {
    match &charm.upper {
        Some(upper) => {
            if upper.is_full_upper {
                format!("上位互換の護石が存在します：{}", upper.disp_name)
            } else {
                format!("同値の護石が存在します：{}", upper.disp_name)
            }
        }
        None => String::new(),
    }
}

fn parse_optional(value: &str) -> Option<i32> {
    value.trim().parse::<i32>().ok()
}

fn install_fonts(ctx: &egui::Context) {
    let windir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let mut dirs = vec![windir.join("Fonts")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    let candidates = [
        "meiryo.ttc",
        "msgothic.ttc",
        "YuGothM.ttc",
        "YuGothR.ttc",
        "BIZ-UDGothicR.ttc",
        "NotoSansJP-VF.ttf",
        "NotoSansCJKjp-Regular.otf",
    ];
    'dirs: for dir in &dirs {
        for name in candidates {
            if let Ok(bytes) = std::fs::read(dir.join(name)) {
                let mut fonts = egui::FontDefinitions::default();
                fonts.font_data.insert(
                    "jp".to_string(),
                    Arc::new(egui::FontData::from_owned(bytes)),
                );
                if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                    family.insert(0, "jp".to_string());
                }
                if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                    family.push("jp".to_string());
                }
                ctx.set_fonts(fonts);
                break 'dirs;
            }
        }
    }
}

fn license_text() -> String {
    format!(
        "■バージョン\n{}{}\n\n■MIT License 全文\n{}",
        APP_VERSION,
        LICENSE_BODY,
        include_str!("../../../LICENSE")
    )
}

const LICENSE_BODY: &str = "\n\n■このシミュのライセンス\nMIT License\n\n■使わせていただいたOSS\n・Google OR-Tools (original)\nhttps://github.com/google/or-tools\n\n・CSV (original)\nhttps://github.com/stevehansen/csv/\n\n・Prism.Wpf (original)\nhttps://github.com/PrismLibrary/Prism\n\n・ReactiveProperty (original)\nhttps://github.com/runceel/ReactiveProperty\n\n・NLog (original)\nhttps://nlog-project.org/\n\n・DotNetKit.Wpf.AutoCompleteComboBox (original)\nhttps://github.com/vain0x/DotNetKit.Wpf.AutoCompleteComboBox/\n\n■Rust port\n・egui / eframe\nhttps://github.com/emilk/egui\n\n・csv\nhttps://github.com/BurntSushi/rust-csv\n\n・serde_json\nhttps://github.com/serde-rs/json\n\n・rayon\nhttps://github.com/rayon-rs/rayon\n\n・uuid\nhttps://github.com/uuid-rs/uuid\n\n・rfd\nhttps://github.com/PolyMeilex/rfd\n\n■スペシャルサンクス\n・5chモンハン板シミュスレの方々\nhttps://github.com/13-480/lp-doc\n\n・先人のシミュ作成者様\n特に頑シミュ様に大きく影響を受けています";

const LICENSE_EXPLANATION: &str = "■ライセンスって何？\n普通にスキルシミュとして使う分には気にしないでOK\n\n■もっと詳しく\nこういう使い方までならOKだよ、ってのを定める取り決め\n今回のは大体こんな感じ\n・基本は好きに使ってOK\n・このシミュのせいで何か起きても開発者は責任取らんよ\n・改変や再配布するときだけはよく調べてルールに従ってね";

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(name: &str, level: i32) -> Skill {
        Skill {
            name: name.to_string(),
            level,
            max_level: level,
            ..Skill::default()
        }
    }

    fn masters_with_skills(skills: Vec<Skill>) -> Masters {
        let mut masters = Masters::default();
        masters.skills = skills;
        masters
    }

    fn weapon(name: &str, weapon_type: WeaponType) -> Equipment {
        let mut equip = Equipment::new_weapon();
        equip.name = name.to_string();
        equip.weapon_type = weapon_type;
        equip
    }

    #[test]
    fn weapon_rows_align_by_row_no() {
        let mut masters = Masters::default();
        let mut gs1 = weapon("gs1", WeaponType::GreatSword);
        gs1.row_no = 2;
        let mut gs2 = weapon("gs2", WeaponType::GreatSword);
        gs2.row_no = 2;
        let mut ls1 = weapon("ls1", WeaponType::LongSword);
        ls1.row_no = 1;
        masters.weapons = vec![gs1, gs2, ls1];
        let cludes = HashMap::new();

        let rows = build_weapon_rows(&masters, "", false, &cludes);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].cells[1].name.as_deref(), Some("ls1"));
        assert_eq!(rows[1].cells[0].name.as_deref(), Some("gs1"));
        assert_eq!(rows[2].cells[0].name.as_deref(), Some("gs2"));

        let only: HashMap<String, CludeKind> = [("gs2".to_string(), CludeKind::Exclude)]
            .into_iter()
            .collect();
        let rows = build_weapon_rows(&masters, "", true, &only);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].cells[0].name.as_deref(), Some("gs2"));
    }

    #[test]
    fn armor_rows_carry_charm_and_deco_columns() {
        let mut masters = Masters::default();
        let mut head = Equipment::new(EquipKind::Head);
        head.name = "h1".to_string();
        head.row_no = 1;
        masters.heads = Arc::new(vec![head]);
        let mut charm = Equipment::new(EquipKind::Charm);
        charm.name = "c1".to_string();
        masters.charms = vec![charm];
        let cludes = HashMap::new();

        let rows = build_armor_rows(&masters, "", false, &cludes);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].cells.len(), 7);
        assert_eq!(rows[0].cells[0].name.as_deref(), Some("h1"));
        assert_eq!(rows[0].cells[5].name.as_deref(), Some("c1"));
        assert_eq!(rows[0].cells[6].name, None);
    }

    #[test]
    fn results_to_tsv_follows_column_order_and_sanitizes_tabs() {
        let mut set = EquipSet::new();
        set.weapon = weapon("w1", WeaponType::GreatSword);
        set.name = "set".to_string();
        let tsv = results_to_tsv(&[set.clone()], &[0, 1, 14, 13]);
        let lines: Vec<&str> = tsv.split("\r\n").collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "防御\t武器\t発動スキル\t装飾品");
        assert_eq!(lines[1], "0\tw1\t\t");
        assert_eq!(result_cell_text(&set, 1), "w1");
        assert_eq!(myset_cell_text(&set, 2), "set");
        assert_eq!(tsv_cell("a\tb\nc\rd"), "a b c d");
    }

    #[test]
    fn column_at_uses_nearest_header_in_row() {
        let rects = vec![
            (
                0,
                egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(55.0, 20.0)),
            ),
            (
                1,
                egui::Rect::from_min_size(egui::pos2(55.0, 0.0), egui::vec2(125.0, 20.0)),
            ),
        ];
        assert_eq!(column_at(&rects, egui::pos2(10.0, 10.0)), Some(0));
        assert_eq!(column_at(&rects, egui::pos2(180.0, 10.0)), Some(1));
        assert_eq!(column_at(&rects, egui::pos2(200.0, 10.0)), Some(1));
        assert_eq!(column_at(&rects, egui::pos2(10.0, 26.0)), Some(0));
        assert_eq!(column_at(&rects, egui::pos2(10.0, 30.0)), None);
        assert_eq!(column_at(&rects, egui::pos2(500.0, 10.0)), Some(1));
        assert_eq!(column_at(&rects, egui::pos2(-100.0, 10.0)), None);
        assert_eq!(column_at(&[], egui::pos2(0.0, 0.0)), None);
        // A narrow header label still owns the wide column under it.
        let wide = vec![
            (
                0,
                egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(20.0, 20.0)),
            ),
            (
                1,
                egui::Rect::from_min_size(egui::pos2(300.0, 0.0), egui::vec2(20.0, 20.0)),
            ),
        ];
        assert_eq!(column_at(&wide, egui::pos2(200.0, 10.0)), Some(0));
        assert_eq!(column_at(&wide, egui::pos2(450.0, 10.0)), Some(1));
    }

    #[test]
    fn header_menu_moves_columns_and_resets_order() {
        let mut order = vec![0, 1, 2, 3];
        assert!(apply_header_menu(HeaderMenuAction::MoveLeft(1), &mut order));
        assert_eq!(order, vec![1, 0, 2, 3]);
        assert!(apply_header_menu(
            HeaderMenuAction::MoveRight(0),
            &mut order
        ));
        assert_eq!(order, vec![1, 2, 0, 3]);
        assert!(apply_header_menu(HeaderMenuAction::MoveLeft(0), &mut order));
        assert_eq!(order, vec![1, 0, 2, 3]);
        assert!(!apply_header_menu(
            HeaderMenuAction::MoveLeft(1),
            &mut order
        ));
        assert!(!apply_header_menu(
            HeaderMenuAction::MoveRight(3),
            &mut order
        ));
        assert!(!apply_header_menu(
            HeaderMenuAction::MoveLeft(9),
            &mut order
        ));
        // The menu action follows the column even if a drag reorders it first.
        order = vec![2, 0, 1, 3];
        assert!(apply_header_menu(HeaderMenuAction::MoveLeft(1), &mut order));
        assert_eq!(order, vec![2, 1, 0, 3]);
        order = vec![2, 0, 1, 3];
        assert!(apply_header_menu(HeaderMenuAction::Reset, &mut order));
        assert_eq!(order, vec![0, 1, 2, 3]);
        assert!(apply_header_menu(HeaderMenuAction::Reset, &mut order));
        assert_eq!(order, vec![0, 1, 2, 3]);
    }

    #[test]
    fn skill_name_lists_filter_group_and_series() {
        let mut group = skill("group", 3);
        group.category = "グループスキル".to_string();
        group.can_with_artian = true;
        let mut group_ng = skill("group_ng", 3);
        group_ng.category = "グループスキル".to_string();
        let mut series = skill("series", 3);
        series.category = "シリーズスキル".to_string();
        series.can_with_artian = true;
        let plain = skill("plain", 3);
        let masters = masters_with_skills(vec![group, group_ng, series, plain]);
        let lists = SkillNameLists::new(&masters);
        assert_eq!(lists.all, vec!["group", "group_ng", "series", "plain"]);
        assert_eq!(lists.group, vec!["group"]);
        assert_eq!(lists.series, vec!["series"]);
        let mut selector = normal_selector();
        assert_eq!(lists.for_selector(&selector), lists.all.as_slice());
        selector.group_only = true;
        assert_eq!(lists.for_selector(&selector), lists.group.as_slice());
        selector.group_only = false;
        selector.series_only = true;
        assert_eq!(lists.for_selector(&selector), lists.series.as_slice());
        selector.group_only = true;
        assert!(lists.for_selector(&selector).is_empty());
    }

    #[test]
    fn license_text_uses_app_version() {
        let text = license_text();
        assert!(text.starts_with(&format!("■バージョン\n{}", APP_VERSION)));
        assert!(text.contains("■このシミュのライセンス"));
        assert!(text.contains("Copyright (c) 2025 EXXXI"));
        assert!(text.contains("Permission is hereby granted"));
    }

    // The app without a window. Every step draws a few frames.
    struct Screen {
        app: App,
        ctx: egui::Context,
        _root: crate::data::tests::TempDir,
    }

    impl Screen {
        fn new() -> Screen {
            let root = crate::data::tests::temp_root();
            crate::data::prepare(&root.0).unwrap();
            let ctx = egui::Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let sim = Simulator::load(&root.0).unwrap();
            let app = App::new(&cc, sim, root.0.clone());
            let mut screen = Screen {
                app,
                ctx,
                _root: root,
            };
            screen.frames(vec![]);
            screen
        }

        // Focus and modal layers take effect a frame later.
        fn frames(&mut self, events: Vec<egui::Event>) {
            for events in [events, vec![], vec![]] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 860.0),
                    )),
                    events,
                    ..Default::default()
                };
                let mut frame = eframe::Frame::_new_kittest();
                let app = &mut self.app;
                let mut output = self
                    .ctx
                    .run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
                // egui insists that textures nobody draws are given up on purpose.
                output.textures_delta.clear();
            }
        }

        fn click(&mut self, pos: egui::Pos2) {
            self.frames(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frames(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        }

        fn add_my_set(&mut self, name: &str) {
            let mut set = EquipSet::new();
            set.name = name.to_string();
            self.app.sim.add_my_set(set).unwrap().unwrap();
        }
    }

    #[test]
    fn paste_lands_in_the_import_box() {
        let mut screen = Screen::new();
        screen.app.apply_action(Action::ImportCharms);
        screen.frames(vec![]);
        let text = "攻撃,1,,0,,0,1,0,0,0,0,0\n";
        screen.frames(vec![egui::Event::Paste(text.to_string())]);
        assert_eq!(screen.app.charm_paste.as_ref().unwrap().text, text);
    }

    #[test]
    fn questions_work_from_the_keyboard() {
        let mut screen = Screen::new();
        let key = |key| {
            [true, false].map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        };
        // Leaves the focus on something behind the question.
        screen.frames(key(egui::Key::Tab).to_vec());
        assert!(screen.ctx.memory(|memory| memory.focused()).is_some());
        for (tabs, left) in [(0, 1), (1, 0)] {
            if left == 1 {
                screen.add_my_set("a");
            }
            screen.app.ask(ConfirmAction::DeleteMySet(0));
            screen.frames(vec![]);
            for _ in 0..tabs {
                screen.frames(key(egui::Key::Tab).to_vec());
            }
            screen.frames(key(egui::Key::Enter).to_vec());
            assert!(screen.app.confirm.is_none());
            assert_eq!(screen.app.sim.masters.my_sets.len(), left);
        }
    }

    #[test]
    fn nothing_behind_a_question_reacts() {
        let mut screen = Screen::new();
        for name in ["a", "b"] {
            screen.add_my_set(name);
        }
        let result_tab = egui::pos2(160.0, 20.0);
        screen.click(result_tab);
        assert!(screen.app.tab == Tab::Result);

        screen.app.tab = Tab::MySet;
        screen.app.my_selected = Some(1);
        screen.app.apply_action(Action::DeleteMySet);
        assert!(screen
            .app
            .confirm
            .as_ref()
            .unwrap()
            .message
            .contains("「b」"));
        screen.frames(vec![]);
        screen.click(result_tab);
        // A click outside answers no.
        assert!(screen.app.tab == Tab::MySet);
        assert!(screen.app.confirm.is_none());
        assert_eq!(screen.app.sim.masters.my_sets.len(), 2);
    }

    #[test]
    fn deleting_a_charm_waits_for_the_search_and_drops_its_results() {
        let mut screen = Screen::new();
        let app = &mut screen.app;
        let charms = app.sim.read_charms("攻撃,1,,0,,0,1,0,0,0,0,0\n").unwrap();
        app.execute_confirm(ConfirmAction::ImportCharms(charms));
        let charm = app.sim.masters.additional_charms[0].clone();

        app.start_search();
        assert!(app.busy());
        app.apply_action(Action::DeleteCharm(charm.name.clone()));
        app.apply_action(Action::ImportCharms);
        assert!(app.confirm.is_none() && app.charm_paste.is_none());
        while app.busy() {
            app.poll_job();
        }

        let mut with_charm = EquipSet::new();
        with_charm.charm = charm.clone();
        let mut kept = EquipSet::new();
        kept.name = "kept".to_string();
        app.results = vec![with_charm, EquipSet::new(), kept];
        app.selected_result = Some(2);
        app.remaining = true;
        app.execute_confirm(ConfirmAction::DeleteCharm(charm.name));
        assert!(app.sim.masters.additional_charms.is_empty());
        assert_eq!(app.results.len(), 2);
        assert_eq!(app.results[app.selected_result.unwrap()].name, "kept");
        assert!(!app.remaining);
        app.drop_results(|set| set.name == "kept");
        assert_eq!(app.selected_result, Some(0));
        app.drop_results(|_| true);
        assert_eq!(app.selected_result, None);
    }
}
