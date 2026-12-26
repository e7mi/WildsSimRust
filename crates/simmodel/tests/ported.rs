use std::path::{Path, PathBuf};

use simmodel::*;

struct TestRoot {
    path: PathBuf,
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn copy_dir(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let file_type = entry.file_type().unwrap();
        if file_type.is_dir() {
            copy_dir(&entry.path(), &target.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
    }
}

fn setup() -> (TestRoot, Simulator) {
    let root = TestRoot {
        path: std::env::temp_dir().join(format!("wildssim-test-{}", uuid::Uuid::new_v4())),
    };
    let testdata = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata");
    copy_dir(&testdata, &root.path);
    let simulator = Simulator::load(&root.path).unwrap();
    (root, simulator)
}

fn condition_with(
    simulator: &Simulator,
    skills: &[(&str, i32)],
    fixed: &[(&str, i32)],
    weapon: Option<&str>,
) -> SearchCondition {
    let mut condition = SearchCondition::new();
    for (name, level) in skills {
        let skill = simulator.masters.make_skill(name, *level);
        condition.add_skill(&skill);
    }
    for (name, level) in fixed {
        let mut skill = simulator.masters.make_skill(name, *level);
        skill.is_fixed = true;
        condition.add_skill(&skill);
    }
    if let Some(weapon) = weapon {
        condition.is_specific_weapon = true;
        condition.weapon_name = Some(weapon.to_string());
    }
    condition
}

#[test]
fn search_normal() {
    let (_root, simulator) = setup();
    let condition = condition_with(
        &simulator,
        &[("防具スキル", 6), ("つよ防具スキル全", 5)],
        &[],
        Some("スロットのみ_0-0-0"),
    );
    let range = build_search_range(&condition, &simulator.masters);
    let mut searcher = Searcher::new(condition.clone(), range).unwrap();
    let all = searcher.exec_search(10, None);
    assert_eq!(searcher.result_sets.len(), 1);
    assert!(all);
    let set = &searcher.result_sets[0];
    for skill in &condition.skills {
        let got = set
            .skills()
            .into_iter()
            .find(|s| s.name == skill.name)
            .unwrap();
        assert!(got.level >= skill.level);
    }
    assert_eq!(set.weapon.name, "スロットのみ_0-0-0");
}

#[test]
fn search_limit() {
    let (_root, simulator) = setup();
    for (expected, limit, all_expected) in [(6, 10, true), (3, 3, false)] {
        let condition = condition_with(
            &simulator,
            &[("防具スキル", 6), ("つよ防具スキル全", 4)],
            &[],
            Some("スロットのみ_0-0-0"),
        );
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition.clone(), range).unwrap();
        let all = searcher.exec_search(limit, None);
        assert_eq!(searcher.result_sets.len(), expected);
        assert_eq!(all, all_expected);
    }
}

#[test]
fn related_charms_dedupe_slot_permutations() {
    // The same (size, type) multiset in a different slot order is one
    // equivalent charm, not two candidates.
    let combos = vec![
        CharmCombo {
            rare: 8,
            group1: 0,
            group2: 0,
            group3: 0,
            slot1: 2,
            slot2: 1,
            slot3: 0,
            slot_type1: 0,
            slot_type2: 1,
            slot_type3: 0,
        },
        CharmCombo {
            rare: 8,
            group1: 0,
            group2: 0,
            group3: 0,
            slot1: 1,
            slot2: 2,
            slot3: 0,
            slot_type1: 1,
            slot_type2: 0,
            slot_type3: 0,
        },
    ];
    let condition = SearchCondition::new();
    let charms = condition.make_related_charms(&combos, &std::collections::HashMap::new());
    assert_eq!(charms.len(), 1);
}

#[test]
fn search_zero_or_negative_limit_adds_nothing() {
    let (_root, simulator) = setup();
    let condition = condition_with(
        &simulator,
        &[("防具スキル", 6), ("つよ防具スキル全", 5)],
        &[],
        Some("スロットのみ_0-0-0"),
    );
    let range = build_search_range(&condition, &simulator.masters);
    let mut searcher = Searcher::new(condition, range).unwrap();
    assert!(!searcher.exec_search(0, None));
    assert!(searcher.result_sets.is_empty());
    assert!(!searcher.exec_search(-5, None));
    assert!(searcher.result_sets.is_empty());
}

#[test]
fn search_def() {
    let (_root, simulator) = setup();
    for (expected, def, transcending) in [
        (1, 180, true),
        (1, 179, true),
        (7, 174, true),
        (1, 140, false),
        (1, 139, false),
        (0, 141, false),
        (6, 132, false),
    ] {
        let mut condition = condition_with(
            &simulator,
            &[("防具スキル", 6)],
            &[],
            Some("スロットのみ_0-0-0"),
        );
        condition.is_transcending = transcending;
        condition.def = Some(def);
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(10, None);
        assert_eq!(
            searcher.result_sets.len(),
            expected,
            "def={} transcending={}",
            def,
            transcending
        );
    }
}

#[test]
fn search_fix() {
    let (_root, simulator) = setup();
    let condition = condition_with(
        &simulator,
        &[("防具スキル", 6)],
        &[("つよ防具スキル全", 4)],
        Some("スロットのみ_0-0-0"),
    );
    let range = build_search_range(&condition, &simulator.masters);
    let mut searcher = Searcher::new(condition.clone(), range).unwrap();
    searcher.exec_search(10, None);
    assert_eq!(searcher.result_sets.len(), 5);
    for set in &searcher.result_sets {
        let got = set
            .skills()
            .into_iter()
            .find(|s| s.name == "つよ防具スキル全")
            .unwrap();
        assert_eq!(got.level, 4);
    }
}

#[test]
fn search_weapon_type() {
    let (_root, simulator) = setup();
    let mut condition = condition_with(
        &simulator,
        &[
            ("防具スキル", 6),
            ("つよ防具スキル全", 5),
            ("武器スキル", 1),
        ],
        &[],
        None,
    );
    condition.weapon_type = WeaponType::GreatSword;
    let range = build_search_range(&condition, &simulator.masters);
    let mut searcher = Searcher::new(condition, range).unwrap();
    searcher.exec_search(10, None);
    assert_eq!(searcher.result_sets.len(), 1);
}

#[test]
fn search_regist() {
    let (_root, simulator) = setup();
    for (expected, attack) in [(1, 0), (3, 10), (2, 95)] {
        let mut condition = condition_with(
            &simulator,
            &[("防具スキル", 6), ("つよ防具スキル全", 5)],
            &[],
            None,
        );
        condition.weapon_type = WeaponType::GreatSword;
        condition.min_attack = Some(attack);
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(10, None);
        assert_eq!(searcher.result_sets.len(), expected, "attack={}", attack);
    }
}

#[test]
fn search_group_fix() {
    let (_root, simulator) = setup();
    for (expected, fix_level) in [(17, 0), (16, 3)] {
        let condition = condition_with(
            &simulator,
            &[("防具スキル", 6)],
            &[("つよグループ", fix_level)],
            Some("スロットのみ_0-0-0"),
        );
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(20, None);
        assert_eq!(searcher.result_sets.len(), expected, "fix={}", fix_level);
    }
}

#[test]
fn search_series_fix() {
    let (_root, simulator) = setup();
    for (expected, fix_level) in [(7, 0), (20, 2), (6, 4)] {
        let condition = condition_with(
            &simulator,
            &[("防具スキル", 6)],
            &[("つよの力", fix_level)],
            Some("スロットのみ_0-0-0"),
        );
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(20, None);
        assert_eq!(searcher.result_sets.len(), expected, "fix={}", fix_level);
    }
}

#[test]
fn search_transcending() {
    let (_root, simulator) = setup();
    for (expected, transcending) in [(0, false), (1, true)] {
        let mut condition = condition_with(
            &simulator,
            &[("防具スキル", 6), ("スロ3防具スキル", 5)],
            &[],
            Some("スロットのみ_0-0-0"),
        );
        condition.is_transcending = transcending;
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(10, None);
        assert_eq!(searcher.result_sets.len(), expected);
    }
}

#[test]
fn search_best_charm() {
    let (_root, simulator) = setup();
    for (expected, best) in [(0, false), (1, true)] {
        let mut condition = condition_with(
            &simulator,
            &[("つよ防具スキル全", 6), ("スロ1武器スキル", 1)],
            &[],
            Some("スロットのみ_0-0-0"),
        );
        condition.is_best_charm_search = best;
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(10, None);
        assert_eq!(searcher.result_sets.len(), expected, "best={}", best);
    }
}

#[test]
fn search_best_artian() {
    let (_root, simulator) = setup();
    for (expected, best) in [(0, false), (10, true)] {
        let mut condition = condition_with(
            &simulator,
            &[("防具スキル", 6), ("つよグループ", 3), ("よわの力", 4)],
            &[],
            None,
        );
        condition.weapon_type = WeaponType::GreatSword;
        condition.is_best_artian_search = best;
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(20, None);
        assert_eq!(searcher.result_sets.len(), expected, "best={}", best);
    }
}

#[test]
fn search_exclude_include() {
    let (_root, mut simulator) = setup();
    simulator.masters.cludes.push(Clude {
        name: "つよ腕".to_string(),
        kind: CludeKind::Exclude,
    });
    let condition = condition_with(
        &simulator,
        &[("防具スキル", 6), ("つよ防具スキル全", 4)],
        &[],
        Some("スロットのみ_0-0-0"),
    );
    let range = build_search_range(&condition, &simulator.masters);
    let mut searcher = Searcher::new(condition, range).unwrap();
    searcher.exec_search(20, None);
    assert_eq!(searcher.result_sets.len(), 1);
    assert_ne!(searcher.result_sets[0].arm.name, "つよ腕");

    let (_root2, mut simulator2) = setup();
    simulator2.masters.cludes.push(Clude {
        name: "よわ腕".to_string(),
        kind: CludeKind::Include,
    });
    let condition2 = condition_with(
        &simulator2,
        &[("防具スキル", 6), ("つよ防具スキル全", 4)],
        &[],
        Some("スロットのみ_0-0-0"),
    );
    let range2 = build_search_range(&condition2, &simulator2.masters);
    let mut searcher2 = Searcher::new(condition2, range2).unwrap();
    searcher2.exec_search(20, None);
    assert_eq!(searcher2.result_sets.len(), 1);
    assert_eq!(searcher2.result_sets[0].arm.name, "よわ腕");
}

#[test]
fn search_deco_count() {
    let (_root, simulator) = setup();
    for (expected, all_decos) in [(0, false), (1, true)] {
        let mut condition = condition_with(
            &simulator,
            &[("防具スキル", 6), ("スロ1不足スキル", 5)],
            &[],
            Some("スロットのみ_0-0-0"),
        );
        condition.has_all_decos = all_decos;
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(20, None);
        assert_eq!(searcher.result_sets.len(), expected, "all={}", all_decos);
    }
}

#[test]
fn search_deco() {
    let (_root, simulator) = setup();
    for (expected, deco_skill) in [
        (2, "スロ3防具スキル"),
        (2, "スロ3武器スキル"),
        (3, "スロ3両対応スキル"),
        (1, "スロ3両要求スキル"),
    ] {
        let condition = condition_with(
            &simulator,
            &[("防具スキル", 5), ("つよ防具スキル全", 5), (deco_skill, 1)],
            &[],
            Some("スロットのみ_0-0-0"),
        );
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(20, None);
        assert_eq!(searcher.result_sets.len(), expected, "{}", deco_skill);
    }
}

#[test]
fn search_invalid_names() {
    let (_root, simulator) = setup();
    for weapon in [None, Some(""), Some("dummy")] {
        let mut condition = condition_with(
            &simulator,
            &[("防具スキル", 6), ("つよ防具スキル全", 5)],
            &[],
            None,
        );
        condition.is_specific_weapon = true;
        condition.weapon_name = weapon.map(|s| s.to_string());
        let range = build_search_range(&condition, &simulator.masters);
        let mut searcher = Searcher::new(condition, range).unwrap();
        searcher.exec_search(10, None);
        assert!(searcher.result_sets.is_empty());
    }
}

#[test]
fn searcher_search_more() {
    let (_root, simulator) = setup();
    let condition = condition_with(
        &simulator,
        &[("防具スキル", 6), ("つよ防具スキル全", 4)],
        &[],
        Some("スロットのみ_0-0-0"),
    );
    let range = build_search_range(&condition, &simulator.masters);
    let mut searcher = Searcher::new(condition, range).unwrap();
    searcher.exec_search(3, None);
    assert_eq!(searcher.result_sets.len(), 3);
    searcher.exec_search(2, None);
    assert_eq!(searcher.result_sets.len(), 5);
    searcher.exec_search(2, None);
    assert_eq!(searcher.result_sets.len(), 6);
}

#[test]
fn extra_skill_search_skips_hidden_levels() {
    let (_root, simulator) = setup();
    let condition = condition_with(
        &simulator,
        &[
            ("防具スキル", 6),
            ("よわグループ", 3),
            ("よわの力", 2),
            ("つよの力", 2),
        ],
        &[],
        Some("スロットのみ_0-0-0"),
    );
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let progress = std::sync::atomic::AtomicUsize::new(0);
    let result = simmodel::simulator::search_extra_skill_impl(
        &simulator.masters,
        &simulator.logic,
        &condition,
        &cancel,
        Some(&progress),
    )
    .unwrap();
    // Group/series levels that never activate are not offered and not solved.
    assert_eq!(result.len(), 7);
    for (name, level) in [
        ("つよ防具スキル全", 1),
        ("つよ防具スキル全", 2),
        ("つよ防具スキル頭", 1),
        ("つよ防具スキル胴", 1),
        ("つよ防具スキル腕", 1),
        ("つよ防具スキル腰", 1),
        ("つよ防具スキル足", 1),
    ] {
        assert!(
            result.iter().any(|s| s.name == name && s.level == level),
            "{} Lv{}",
            name,
            level
        );
    }
    assert_eq!(
        progress.load(std::sync::atomic::Ordering::Relaxed),
        simulator.masters.skills.len()
    );
}

#[test]
fn charm_search_impl() {
    let (_root, simulator) = setup();
    let condition = condition_with(
        &simulator,
        &[
            ("防具スキル", 6),
            ("つよ防具スキル全", 1),
            ("スロ1防具スキル", 1),
        ],
        &[],
        Some("スロットのみ_0-0-0"),
    );
    let mut masters = simulator.masters.clone();
    masters.cludes.push(Clude {
        name: "テスト護石Ⅰ".to_string(),
        kind: CludeKind::Include,
    });
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = simmodel::simulator::search_charm_impl(
        &masters,
        &simulator.logic,
        &condition,
        &cancel,
        None,
    )
    .unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].charm.is_virtual);

    let canceled = std::sync::atomic::AtomicBool::new(true);
    let result = simmodel::simulator::search_charm_impl(
        &masters,
        &simulator.logic,
        &condition,
        &canceled,
        None,
    )
    .unwrap();
    assert!(result.is_empty());
}

#[test]
fn parse_charms_slots() {
    let (_root, simulator) = setup();
    let text = "防具スキル,2,つよ防具スキル全,1,,0,3,2,0,1,0,0\n";
    let charms = parse_charms(text, simulator.masters.skill_lookup(), 3, 3).unwrap();
    assert_eq!(charms.len(), 1);
    let charm = &charms[0];
    assert_eq!(charm.skills.len(), 2);
    assert_eq!(charm.skills[0].name, "防具スキル");
    assert_eq!(charm.skills[0].level, 2);
    assert_eq!(charm.skills[1].name, "つよ防具スキル全");
    assert_eq!((charm.slot1, charm.slot_type1), (1, 1));
    assert_eq!((charm.slot2, charm.slot_type2), (3, 0));
    assert_eq!((charm.slot3, charm.slot_type3), (2, 0));
}

#[test]
fn parse_charms_drops_skills_left_at_level_0() {
    let (_root, simulator) = setup();
    let text = "防具スキル,0,武器スキル,1,,0,1,0,0,0,0,0\n";
    let charms = parse_charms(text, simulator.masters.skill_lookup(), 3, 3).unwrap();
    let skills: Vec<_> = charms[0]
        .skills
        .iter()
        .map(|s| (s.name.as_str(), s.level))
        .collect();
    assert_eq!(skills, [("武器スキル", 1)]);
}

#[test]
fn read_charms_lists_each_unknown_skill_once() {
    let (_root, simulator) = setup();
    let row = "防具スキル,2,謎スキル,1,,0,1,0,0,0,0,0\n";
    let import = simulator.read_charms(&row.repeat(2)).unwrap();
    assert_eq!(import.charms.len(), 2);
    assert_eq!(import.unknown_skills, ["謎スキル"]);
}

fn finish(job: &Job) -> JobResult {
    loop {
        match job.poll() {
            JobState::Running => std::thread::sleep(std::time::Duration::from_millis(1)),
            JobState::Done(result) => return result,
            JobState::Lost => panic!("the search thread died"),
        }
    }
}

#[test]
fn search_jobs_run_without_a_screen() {
    let (_root, mut simulator) = setup();
    assert!(simulator.start_search_more(1).is_none());
    assert!(simulator.start_charm_search().is_none());

    let mut condition = SearchCondition::new();
    condition.weapon_type = WeaponType::GreatSword;
    condition
        .skills
        .push(simulator.masters.make_skill("防具スキル", 1));
    let result = finish(&simulator.start_search(condition.clone(), 1).unwrap());
    let Ok(JobOutput::Search { searcher, all }) = result.output else {
        panic!("not a search result");
    };
    assert!(!result.canceled && !all);
    assert_eq!(simulator.adopt_searcher(*searcher).len(), 1);

    let result = finish(&simulator.start_search_more(1).unwrap());
    let Ok(JobOutput::Search { searcher, .. }) = result.output else {
        panic!("not a search result");
    };
    assert_eq!(simulator.adopt_searcher(*searcher).len(), 2);

    let job = simulator.start_extra_search(condition);
    let result = finish(&job);
    assert!(matches!(result.output, Ok(JobOutput::Extra(skills)) if !skills.is_empty()));
    assert_eq!(job.progress(), Some(1.0));

    let result = finish(&simulator.start_charm_search().unwrap());
    assert!(matches!(result.output, Ok(JobOutput::Charm(_))));
}

#[test]
fn new_names_skip_used_ones() {
    let (_root, mut simulator) = setup();
    simulator.masters.my_conditions.clear();
    assert_eq!(simulator.masters.new_condition_name(), "検索条件1");
    let mut condition = SearchCondition::new();
    condition.disp_name = Some("検索条件1".to_string());
    simulator.masters.my_conditions.push(condition);
    assert_eq!(simulator.masters.new_condition_name(), "検索条件2");

    let mut artian = Equipment::new_weapon();
    artian.disp_name = Some("アーティア大剣1".to_string());
    simulator.masters.artians = vec![artian];
    let names = &simulator.masters;
    assert_eq!(
        names.new_artian_name(WeaponType::GreatSword),
        "アーティア大剣2"
    );
    assert_eq!(names.new_artian_name(WeaponType::Bow), "アーティア弓1");
}

#[test]
fn has_weapon_needs_name_and_type() {
    let mut masters = Masters::default();
    let mut weapon = Equipment::new_weapon();
    weapon.name = "gs".to_string();
    weapon.weapon_type = WeaponType::GreatSword;
    masters.artians = vec![weapon];
    assert!(masters.has_weapon(WeaponType::GreatSword, "gs"));
    assert!(!masters.has_weapon(WeaponType::Bow, "gs"));
    assert!(!masters.has_weapon(WeaponType::GreatSword, ""));
}

#[test]
fn valid_level_skips_hidden_levels() {
    let skill = |name: &str, category: &str, level: i32, named: &[i32]| {
        let mut skill = Skill::new_master(name.to_string(), level, category.to_string(), false);
        let names = named.iter().map(|level| (*level, format!("s{}", level)));
        skill.specific_names = names.collect();
        skill
    };
    let mut masters = Masters::default();
    masters.set_skills(vec![
        skill("group", "グループスキル", 3, &[3]),
        skill("series", "シリーズスキル", 4, &[2, 4]),
        skill("plain", "", 5, &[]),
    ]);
    assert_eq!(masters.valid_level("group", 1), 0);
    assert_eq!(masters.valid_level("group", 3), 3);
    assert_eq!(masters.valid_level("series", 3), 2);
    assert_eq!(masters.valid_level("series", 4), 4);
    assert_eq!(masters.valid_level("plain", 3), 3);
    assert_eq!(masters.valid_level("plain", 9), 5);
    assert_eq!(masters.valid_level("missing", 3), 0);
    let label = |level: i32, text: &str| (level, text.to_string());
    let series = [
        label(0, "series"),
        label(2, "s2(seriesLv2)"),
        label(4, "s4(seriesLv4)"),
    ];
    assert_eq!(masters.level_labels("series"), series);
    assert_eq!(masters.level_labels("plain")[1], label(1, "plainLv1"));
}

#[test]
fn parse_charms_rejects_malformed_rows() {
    let (_root, simulator) = setup();
    let lookup = simulator.masters.skill_lookup();
    assert!(parse_charms("", lookup, 3, 3).is_err());
    assert!(parse_charms("防具スキル,2,,0,,0,3,2,0,1,0\n", lookup, 3, 3).is_err());
    assert!(parse_charms("防具スキル,2,,0,,0,3,x,0,1,0,0\n", lookup, 3, 3).is_err());
    assert!(parse_charms("防具スキル,2,,0,,0,3,2,1,1,0,0\n", lookup, 3, 3).is_err());
    assert!(parse_charms("防具スキル,2,,0,,0,4,0,0,0,0,0\n", lookup, 3, 3).is_err());
    assert!(parse_charms("防具スキル,-1,,0,,0,1,0,0,0,0,0\n", lookup, 3, 3).is_err());
    assert!(parse_charms(",2,,0,,0,1,0,0,0,0,0\n", lookup, 3, 3).is_err());
    assert!(parse_charms("防具スキル,2,防具スキル,1,,0,1,0,0,0,0,0\n", lookup, 3, 3).is_err());
    assert!(parse_charms(
        "防具スキル,2,つよ防具スキル全,1,武器スキル,1,1,0,0,0,0,0\n",
        lookup,
        2,
        3
    )
    .is_err());
}

#[test]
fn replace_charms_preserves_matching_ids_and_removes_stale_references() {
    let (root, mut simulator) = setup();
    let kept_id = "e0b2395f-5dff-419a-997b-d80218ef647a";
    let stale = simulator.masters.additional_charms[1].clone();
    let mut stale_set = EquipSet::new();
    stale_set.charm = stale.clone();
    simulator.masters.my_sets.push(stale_set);
    simulator.masters.cludes.push(Clude {
        name: stale.name.clone(),
        kind: CludeKind::Exclude,
    });
    let old_my_set_count = simulator.masters.my_sets.len();
    let old_clude_count = simulator.masters.cludes.len();

    let imported = parse_charms(
        ",0,,0,,0,3,2,1,0,0,0\n",
        simulator.masters.skill_lookup(),
        3,
        3,
    )
    .unwrap();
    let summary = simulator.replace_charms(imported).unwrap();

    assert_eq!(simulator.masters.additional_charms.len(), 1);
    assert_eq!(simulator.masters.additional_charms[0].name, kept_id);
    assert_eq!(summary.removed_my_sets, 1);
    assert_eq!(summary.removed_cludes, 1);
    assert_eq!(simulator.masters.my_sets.len(), old_my_set_count - 1);
    assert_eq!(simulator.masters.cludes.len(), old_clude_count - 1);
    assert!(simulator
        .masters
        .my_sets
        .iter()
        .any(|set| set.charm.name == kept_id));
    assert!(!simulator
        .masters
        .cludes
        .iter()
        .any(|clude| clude.name == stale.name));

    let reloaded = Simulator::load(&root.path).unwrap();
    assert_eq!(reloaded.masters.additional_charms.len(), 1);
    assert_eq!(reloaded.masters.additional_charms[0].name, kept_id);
    assert_eq!(reloaded.masters.my_sets.len(), old_my_set_count - 1);
}

fn searched(simulator: &mut Simulator) {
    let mut condition = SearchCondition::new();
    condition.weapon_type = WeaponType::GreatSword;
    let result = finish(&simulator.start_search(condition, 1).unwrap());
    let Ok(JobOutput::Search { searcher, .. }) = result.output else {
        panic!("not a search result");
    };
    simulator.adopt_searcher(*searcher);
    assert!(simulator.current_condition().is_some());
}

#[test]
fn removing_equipment_ends_the_last_search() {
    let (_root, mut simulator) = setup();
    let charm = simulator.masters.additional_charms[0].name.clone();
    let artian = simulator.masters.artians[0].name.clone();

    searched(&mut simulator);
    simulator.delete_charm("no such charm").unwrap();
    assert!(simulator.current_condition().is_some());
    simulator.delete_charm(&charm).unwrap();
    assert!(simulator.start_search_more(1).is_none());

    searched(&mut simulator);
    simulator.delete_artian(&artian).unwrap();
    assert!(simulator.start_search_more(1).is_none());

    searched(&mut simulator);
    simulator.replace_charms(Vec::new()).unwrap();
    assert!(simulator.start_search_more(1).is_none());
}

#[test]
fn changing_the_skill_counts_keeps_saved_skills() {
    let (root, mut simulator) = setup();
    let mut charm = Equipment::new(EquipKind::Charm);
    charm.name = "three".to_string();
    for name in ["防具スキル", "つよ防具スキル全", "つよ防具スキル頭"] {
        charm.skills.push(simulator.masters.make_skill(name, 1));
    }
    simulator.add_charm(charm).unwrap();
    let count = |simulator: &Simulator| {
        let masters = &simulator.masters;
        let equips = masters.additional_charms.iter().chain(&masters.artians);
        equips.map(|equip| equip.skills.len()).collect::<Vec<_>>()
    };
    let before = count(&simulator);
    assert!(before.contains(&3));
    for counts in ["5,4", "1,1", "0,0", "-1,-1", "3,2"] {
        let text = format!(
            "追加護石のスキル最大個数,アーティア武器のスキル数\n{}\n",
            counts
        );
        std::fs::write(root.path.join("conf/LogicConfig.csv"), text).unwrap();
        let mut simulator = Simulator::load(&root.path).unwrap();
        assert_eq!(count(&simulator), before, "{}", counts);
        // Rewrites both files.
        simulator.add_my_set(EquipSet::new()).unwrap().unwrap();
        assert_eq!(
            count(&Simulator::load(&root.path).unwrap()),
            before,
            "{}",
            counts
        );
    }

    // Something else under the name of a save file is an error.
    let charms = root.path.join("save/additionalCharm.csv");
    std::fs::write(&charms, "a,b\n1,2\n").unwrap();
    assert!(Simulator::load(&root.path).is_err());
    // So is a file with a skill column cut out.
    let row = "スキル系統1,スキル値1,スキル系統3,スキル値3,スロット1,スロット2,スロット3,スロット1タイプ,スロット2タイプ,スロット3タイプ\n\
               防具スキル,1,武器スキル,1,0,0,0,0,0,0\n";
    std::fs::write(&charms, row).unwrap();
    let error = Simulator::load(&root.path).err().unwrap();
    assert!(error.to_string().contains("スキル系統2"), "{}", error);
}

#[test]
fn saves_without_any_skill_column_load_again() {
    let (root, mut simulator) = setup();
    simulator.logic.max_charm_skill_count = 0;
    simulator.file.logic.max_charm_skill_count = 0;
    let mut charm = Equipment::new(EquipKind::Charm);
    charm.name = "slot only".to_string();
    charm.slot1 = 1;
    simulator.replace_charms(vec![charm]).unwrap();
    let text = std::fs::read_to_string(root.path.join("save/additionalCharm.csv")).unwrap();
    assert!(!text.contains("スキル系統"));
    let charms = Simulator::load(&root.path)
        .unwrap()
        .masters
        .additional_charms;
    assert_eq!((charms.len(), charms[0].slot1), (1, 1));
}

#[test]
fn failed_save_removes_files_that_were_not_there() {
    let (root, mut simulator) = setup();
    let charms = root.path.join("save/additionalCharm.csv");
    std::fs::remove_file(&charms).unwrap();
    // A folder in its place makes the second save fail.
    let artians = root.path.join("save/artian.csv");
    std::fs::remove_file(&artians).unwrap();
    std::fs::create_dir(&artians).unwrap();
    assert!(simulator.add_my_set(EquipSet::new()).is_err());
    assert!(!charms.exists());
}

#[test]
fn edited_charm_files_lose_no_skill() {
    let (root, _) = setup();
    let path = root.path.join("save/additionalCharm.csv");
    let slots = "スロット1,スロット2,スロット3,スロット1タイプ,スロット2タイプ,スロット3タイプ";
    let load = |skills: &str, row: &str| {
        std::fs::write(
            &path,
            format!("{},{}\n{},0,0,0,0,0,0\n", skills, slots, row),
        )
        .unwrap();
        Simulator::load(&root.path).map(|simulator| {
            let charm = &simulator.masters.additional_charms[0];
            let skills = charm.skills.iter().map(|skill| skill.name.clone());
            skills.collect::<Vec<_>>()
        })
    };
    let columns = "スキル系統1,スキル値1,スキル系統2,スキル値2,スキル系統3,スキル値3";
    let blank = load(columns, "防具スキル,1,,,武器スキル,1").unwrap();
    assert_eq!(blank, ["防具スキル", "武器スキル"]);
    let twice = "スキル系統1,スキル値1,スキル系統1,スキル値1";
    let error = load(twice, "防具スキル,1,武器スキル,1").unwrap_err();
    assert!(error.to_string().contains("重複"), "{}", error);
}
