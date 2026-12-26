// Checks the solver against the search rules written out as plain brute force on
// small random problems.
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use simmodel::charm_appraiser::is_left_upper;
use simmodel::simulator::{search_charm_impl, search_extra_skill_impl};
use simmodel::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 33) % n as u64) as i32
    }

    fn chance(&mut self, percent: i32) -> bool {
        self.below(100) < percent
    }
}

const SKILLS: [&str; 4] = ["a", "b", "c", "series"];

fn skill(name: &str, level: i32) -> Skill {
    let mut skill = Skill {
        name: name.to_string(),
        level,
        ..Skill::default()
    };
    if name == "series" {
        skill.category = "シリーズスキル".to_string();
        skill.specific_names.insert(2, "two".to_string());
        skill.specific_names.insert(4, "four".to_string());
    }
    skill
}

fn random_equip(rng: &mut Rng, kind: EquipKind, name: String) -> Equipment {
    let mut equip = Equipment::new(kind);
    equip.name = name;
    equip.rare = 4 + rng.below(4);
    for slot in [&mut equip.slot1, &mut equip.slot2, &mut equip.slot3] {
        *slot = if rng.chance(50) { rng.below(5) } else { 0 };
    }
    for slot_type in [
        &mut equip.slot_type1,
        &mut equip.slot_type2,
        &mut equip.slot_type3,
    ] {
        *slot_type = rng.below(3);
    }
    if kind != EquipKind::Charm {
        equip.maxdef = rng.below(4);
        equip.transcending_def = Some(equip.maxdef + rng.below(3));
    }
    if kind == EquipKind::Weapon {
        equip.attack = rng.below(3);
    } else {
        equip.fire = rng.below(5) - 2;
        equip.dragon = rng.below(5) - 2;
        equip.water = rng.below(5) - 2;
        equip.thunder = rng.below(5) - 2;
        equip.ice = rng.below(5) - 2;
    }
    if kind.is_armor() && rng.chance(20) {
        equip.is_one_set = true;
        equip.row_no = rng.below(2);
    }
    for name in SKILLS {
        if rng.chance(30) {
            equip.skills.push(skill(name, 1 + rng.below(2)));
        }
    }
    equip
}

fn random_problem(rng: &mut Rng) -> (SearchCondition, SearchRange) {
    let mut condition = SearchCondition::new();
    condition.is_transcending = rng.chance(50);
    condition.has_all_decos = rng.chance(10);
    condition.is_specific_weapon = rng.chance(20);
    for name in SKILLS {
        if rng.chance(50) {
            let mut skill = skill(name, rng.below(5));
            skill.is_fixed = rng.chance(30);
            condition.skills.push(skill);
        }
    }
    condition.def = rng.chance(30).then(|| rng.below(12));
    condition.fire = rng.chance(30).then(|| rng.below(6) - 3);
    condition.dragon = rng.chance(20).then(|| rng.below(6) - 3);
    condition.water = rng.chance(15).then(|| rng.below(6) - 3);
    condition.thunder = rng.chance(15).then(|| rng.below(6) - 3);
    condition.ice = rng.chance(15).then(|| rng.below(6) - 3);
    condition.min_attack = rng.chance(20).then(|| rng.below(3));

    let mut range = SearchRange::default();
    // Half the problems can fill every part, so that full sets come up too.
    let least = rng.below(2);
    for (kind, list) in [
        (EquipKind::Weapon, &mut range.weapons),
        (EquipKind::Head, Arc::make_mut(&mut range.heads)),
        (EquipKind::Body, Arc::make_mut(&mut range.bodys)),
        (EquipKind::Arm, Arc::make_mut(&mut range.arms)),
        (EquipKind::Waist, Arc::make_mut(&mut range.waists)),
        (EquipKind::Leg, Arc::make_mut(&mut range.legs)),
        (EquipKind::Charm, &mut range.charms),
    ] {
        for index in 0..least + rng.below(3 - least) {
            list.push(random_equip(rng, kind, format!("{:?}{}", kind, index)));
        }
    }
    for index in 0..rng.below(4) {
        let mut deco = Equipment::new_deco();
        deco.name = format!("deco{}", index);
        deco.slot1 = 1 + rng.below(4);
        deco.slot_type1 = rng.below(4);
        deco.deco_count = rng.below(4);
        for name in SKILLS {
            if rng.chance(35) {
                deco.skills.push(skill(name, 1 + rng.below(3)));
            }
        }
        Arc::make_mut(&mut range.decos).push(deco);
    }
    for _ in 0..rng.below(3) {
        let kind = [
            "Weapon", "Head", "Body", "Arm", "Waist", "Leg", "Charm", "deco",
        ];
        range.cludes.push(Clude {
            name: format!("{}{}", kind[rng.below(8) as usize], rng.below(2)),
            kind: if rng.chance(50) {
                CludeKind::Include
            } else {
                CludeKind::Exclude
            },
        });
    }
    range.cludes.dedup_by(|a, b| a.name == b.name);
    (condition, range)
}

fn slots(equip: &Equipment, transcending: bool) -> [(i32, i32); 3] {
    let sizes = if transcending {
        [
            equip.transcending_slot1(),
            equip.transcending_slot2(),
            equip.transcending_slot3(),
        ]
    } else {
        [equip.slot1, equip.slot2, equip.slot3]
    };
    [
        (sizes[0], equip.slot_type1),
        (sizes[1], equip.slot_type2),
        (sizes[2], equip.slot_type3),
    ]
}

fn level(equips: &[&Equipment], decos: &[(&Equipment, i32)], name: &str) -> i32 {
    let of = |equip: &Equipment| {
        equip
            .skills
            .iter()
            .find(|skill| skill.name == name)
            .map_or(0, |skill| skill.level)
    };
    equips.iter().map(|e| of(e)).sum::<i32>() + decos.iter().map(|(d, n)| of(d) * n).sum::<i32>()
}

fn is_valid(
    condition: &SearchCondition,
    range: &SearchRange,
    equips: &[&Equipment],
    decos: &[(&Equipment, i32)],
) -> bool {
    let transcending = condition.is_transcending;
    for size in 1..=4 {
        let slots: Vec<i32> = equips
            .iter()
            .flat_map(|e| slots(e, transcending))
            .filter(|(s, _)| *s >= size)
            .map(|(_, t)| t)
            .collect();
        let used = |types: &[i32]| -> i32 {
            decos
                .iter()
                .filter(|(d, _)| d.slot1 >= size && types.contains(&d.slot_type1))
                .map(|(_, n)| n)
                .sum()
        };
        let weapon = slots.iter().filter(|t| **t != 0).count() as i32;
        let armor = slots.iter().filter(|t| **t != 1).count() as i32;
        if used(&[1, 3]) > weapon
            || used(&[0, 3]) > armor
            || used(&[0, 1, 2, 3]) > slots.len() as i32
        {
            return false;
        }
    }
    for skill in &condition.skills {
        let got = level(equips, decos, &skill.name);
        let upper = match (skill.is_fixed, skill.name.as_str(), skill.level) {
            (false, _, _) => i32::MAX,
            (true, "series", level) if level < 2 => 1,
            (true, "series", level) if level < 4 => 3,
            (true, "series", _) => i32::MAX,
            (true, _, level) => level,
        };
        if got < skill.level || got > upper {
            return false;
        }
    }
    let total = |value: fn(&Equipment) -> i32| equips.iter().map(|e| value(e)).sum::<i32>();
    let def = if transcending {
        total(|e| e.transcending_def())
    } else {
        total(|e| e.maxdef)
    };
    let weapon = equips.iter().any(|e| e.kind == EquipKind::Weapon);
    if def < condition.def.unwrap_or(0)
        || total(|e| e.attack) < condition.min_attack.unwrap_or(0)
        || condition.fire.is_some_and(|v| total(|e| e.fire) < v)
        || condition.dragon.is_some_and(|v| total(|e| e.dragon) < v)
        || condition.water.is_some_and(|v| total(|e| e.water) < v)
        || condition.thunder.is_some_and(|v| total(|e| e.thunder) < v)
        || condition.ice.is_some_and(|v| total(|e| e.ice) < v)
        || (condition.is_specific_weapon && !weapon)
    {
        return false;
    }
    for equip in equips.iter().filter(|e| e.is_one_set) {
        let mates = equips
            .iter()
            .filter(|e| e.is_one_set && e.row_no == equip.row_no)
            .count();
        if mates != 5 {
            return false;
        }
    }
    let count = |name: &str| {
        equips.iter().filter(|e| e.name == name).count() as i32
            + decos
                .iter()
                .filter(|(d, _)| d.name == name)
                .map(|(_, n)| n)
                .sum::<i32>()
    };
    let known = |name: &str| {
        lists(range)
            .iter()
            .any(|list| list.iter().any(|e| e.name == name))
    };
    range
        .cludes
        .iter()
        .all(|c| !known(&c.name) || count(&c.name) == (c.kind == CludeKind::Include) as i32)
}

fn lists(range: &SearchRange) -> [&Vec<Equipment>; 8] {
    [
        &range.weapons,
        &range.heads,
        &range.bodys,
        &range.arms,
        &range.waists,
        &range.legs,
        &range.charms,
        &range.decos,
    ]
}

fn score(condition: &SearchCondition, equips: &[&Equipment], decos: &[(&Equipment, i32)]) -> i32 {
    let equips: i32 = equips
        .iter()
        .map(|e| {
            let def = if condition.is_transcending {
                e.transcending_def()
            } else {
                e.maxdef
            };
            let slots = [e.slot1, e.slot2, e.slot3];
            let count = slots.iter().filter(|s| **s > 0).count() as i32;
            (def * 20 + count) * 80 + slots.iter().sum::<i32>()
        })
        .sum();
    equips - decos.iter().map(|(d, n)| (80 + d.slot1) * n).sum::<i32>()
}

// Every valid pick of equipment with its best score over all deco choices.
fn brute_force(condition: &SearchCondition, range: &SearchRange) -> Vec<(Vec<String>, i32)> {
    let lists = lists(range);
    let mut picks: Vec<Vec<&Equipment>> = vec![Vec::new()];
    for list in &lists[..7] {
        let mut next = picks.clone();
        for equip in *list {
            next.extend(picks.iter().map(|pick| {
                let mut pick = pick.clone();
                pick.push(equip);
                pick
            }));
        }
        picks = next;
    }
    let mut fillings: Vec<Vec<(&Equipment, i32)>> = vec![Vec::new()];
    for deco in lists[7] {
        let max = if condition.has_all_decos {
            7
        } else {
            deco.deco_count
        };
        let mut next = Vec::new();
        for filling in &fillings {
            for count in 0..=max {
                let mut filling = filling.clone();
                filling.push((deco, count));
                next.push(filling);
            }
        }
        fillings = next;
    }
    let mut found = Vec::new();
    for pick in picks.iter().filter(|pick| !pick.is_empty()) {
        let best = fillings
            .iter()
            .filter(|decos| is_valid(condition, range, pick, decos))
            .map(|decos| score(condition, pick, decos))
            .max();
        if let Some(best) = best {
            found.push((pick.iter().map(|e| e.name.clone()).collect(), best));
        }
    }
    found
}

fn names(set: &EquipSet) -> Vec<String> {
    set.existing_equips_without_decos()
        .iter()
        .map(|equip| equip.name.clone())
        .collect()
}

fn covers(big: &[String], small: &[String]) -> bool {
    small.iter().all(|name| big.contains(name))
}

#[test]
fn search_matches_brute_force() {
    let mut answers = 0;
    for seed in 1..=4000u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for _ in 0..8 {
            rng.below(2);
        }
        let (condition, range) = random_problem(&mut rng);
        let valid = brute_force(&condition, &range);
        let mut searcher = Searcher::new(condition.clone(), range.clone()).unwrap();

        let mut last = i32::MAX;
        loop {
            let before = searcher.result_sets.len();
            let all = searcher.exec_search(1, None);
            if searcher.result_sets.len() <= before {
                assert!(all, "seed {}", seed);
                break;
            }
            assert!(!all, "seed {}", seed);
            let set = searcher.result_sets.last().unwrap();
            let equips = set.existing_equips_without_decos();
            let decos: Vec<_> = set.decos.iter().map(|deco| (deco, 1)).collect();
            assert!(
                is_valid(&condition, &range, &equips, &decos),
                "seed {}: {:?}",
                seed,
                names(set)
            );
            let got = score(&condition, &equips, &decos);
            assert!(got <= last, "seed {}", seed);
            last = got;
            // Nothing better was left out, other than sets that only add items
            // to a listed one.
            for (pick, best) in &valid {
                if *pick == names(set) {
                    assert_eq!(*best, got, "seed {}: {:?}", seed, pick);
                }
                assert!(
                    *best <= got
                        || searcher
                            .result_sets
                            .iter()
                            .any(|known| covers(pick, &names(known))),
                    "seed {}: {:?} scores {} > {}",
                    seed,
                    pick,
                    best,
                    got
                );
            }
            answers += 1;
        }

        for set in &searcher.result_sets {
            let equips = set.existing_equips_without_decos();
            let decos: Vec<_> = set.decos.iter().map(|deco| (deco, 1)).collect();
            assert!(
                is_valid(&condition, &range, &equips, &decos),
                "seed {}",
                seed
            );
        }
        let mut expected: Vec<_> = valid
            .iter()
            .filter(|(pick, _)| {
                !valid
                    .iter()
                    .any(|(other, _)| other.len() < pick.len() && covers(pick, other))
            })
            .map(|(pick, _)| pick.clone())
            .collect();
        expected.sort();
        let mut got: Vec<_> = searcher.result_sets.iter().map(names).collect();
        got.sort();
        assert_eq!(got, expected, "seed {}", seed);
    }
    assert!(
        answers > 1000,
        "the random problems are too hard: {}",
        answers
    );
}

// The shortcuts below must agree with plain searches, which the test above covers.

fn production() -> Simulator {
    Simulator::load(Path::new(env!("CARGO_MANIFEST_DIR")).join("data")).unwrap()
}

fn has_answer(condition: SearchCondition, range: SearchRange) -> bool {
    let mut searcher = Searcher::new(condition, range).unwrap();
    searcher.exec_search(1, None);
    !searcher.result_sets.is_empty()
}

fn great_sword(simulator: &Simulator, skills: &[(&str, i32)]) -> SearchCondition {
    let mut condition = SearchCondition::new();
    condition.weapon_type = WeaponType::GreatSword;
    for (name, level) in skills {
        condition.add_skill(&simulator.masters.make_skill(name, *level));
    }
    condition
}

#[test]
fn extra_skills_match_plain_searches() {
    let simulator = production();
    let masters = &simulator.masters;
    let plain = great_sword(&simulator, &[("攻撃", 4), ("弱点特効", 5), ("連撃", 3)]);
    let mut ideal = great_sword(&simulator, &[("火竜の力", 2), ("攻撃", 5), ("渾身", 3)]);
    ideal.is_best_charm_search = true;
    ideal.is_best_artian_search = true;
    let mut strict = great_sword(&simulator, &[("見切り", 3), ("体術", 5), ("防御", 3)]);
    strict.skills[0].is_fixed = true;
    strict.def = Some(420);
    strict.fire = Some(8);
    for condition in [plain, ideal, strict] {
        let mut expected = Vec::new();
        for skill in &masters.skills {
            for level in 1..=skill.level {
                let mut more = condition.copy_for_search();
                if !skill.is_hide_level(Some(level))
                    && more.add_skill(&masters.make_skill(&skill.name, level))
                {
                    let range = build_search_range(&more, masters);
                    if has_answer(more, range) {
                        expected.push((skill.name.clone(), level));
                    }
                }
            }
        }
        let cancel = AtomicBool::new(false);
        let got: Vec<_> =
            search_extra_skill_impl(masters, &simulator.logic, &condition, &cancel, None)
                .unwrap()
                .into_iter()
                .map(|skill| (skill.name, skill.level))
                .collect();
        assert!(got.len() > 50);
        assert_eq!(got, expected);
    }
}

#[test]
fn charm_search_keeps_the_least_charms_that_work() {
    let simulator = production();
    let masters = &simulator.masters;
    let skills = [("攻撃", 5), ("弱点特効", 5), ("挑戦者", 4), ("見切り", 4)];
    let condition = great_sword(&simulator, &skills);
    let works: Vec<Equipment> = condition
        .make_related_charms(&masters.shining_charm_combos, &masters.shining_charm_groups)
        .into_iter()
        .filter(|charm| {
            let mut range = build_search_range(&condition, masters);
            range.charms = vec![charm.clone()];
            range.cludes.push(Clude {
                name: charm.name.clone(),
                kind: CludeKind::Include,
            });
            has_answer(condition.clone(), range)
        })
        .collect();
    let beats = |a: &Equipment, b: &Equipment| is_left_upper(&[], a, b).unwrap();
    let mut expected: Vec<&str> = works
        .iter()
        .filter(|charm| !works.iter().any(|o| beats(charm, o) && !beats(o, charm)))
        .map(|charm| charm.disp_name())
        .collect();
    expected.sort();
    let cancel = AtomicBool::new(false);
    let sets = search_charm_impl(masters, &simulator.logic, &condition, &cancel, None).unwrap();
    let mut got: Vec<&str> = sets.iter().map(|set| set.charm.disp_name()).collect();
    got.sort();
    assert!(!got.is_empty() && got.len() < works.len());
    assert_eq!(got, expected);
}

// A charm stands in for another when a search that asks for its skills, plus one
// marker skill per slot that only a deco of that exact slot gives, succeeds.
#[test]
fn charm_comparison_matches_a_search_with_marker_decos() {
    let marker = |slot_type: i32, size: i32| format!("marker{}-{}", slot_type, size);
    let mut counts = [0, 0];
    for seed in 1..=4000u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for _ in 0..8 {
            rng.below(2);
        }
        let mut charm = |name: &str| {
            let mut charm = random_equip(&mut rng, EquipKind::Charm, name.to_string());
            charm.fire = 0;
            charm.dragon = 0;
            charm
        };
        let (left, right) = (charm("left"), charm("right"));
        let mut decos = random_problem(&mut rng).1.decos.to_vec();
        let got = is_left_upper(&decos, &left, &right).unwrap();

        let mut condition = SearchCondition::new();
        condition.has_all_decos = true;
        condition.skills = right.skills.clone();
        for (size, slot_type) in slots(&right, false) {
            let name = marker(slot_type, size);
            match condition.skills.iter_mut().find(|s| s.name == name) {
                _ if size == 0 => {}
                Some(known) => known.level += 1,
                None => condition.skills.push(skill(&name, 1)),
            }
        }
        let empty = condition.skills.is_empty();
        for slot_type in 0..3 {
            for size in 1..=4 {
                let mut deco = Equipment::new_deco();
                deco.name = marker(slot_type, size);
                deco.slot1 = size;
                deco.slot_type1 = if slot_type == 2 { 3 } else { slot_type };
                deco.skills.push(skill(&deco.name, 1));
                decos.push(deco);
            }
        }
        let range = SearchRange {
            charms: vec![left],
            decos: Arc::new(decos),
            ..SearchRange::default()
        };
        assert_eq!(got, empty || has_answer(condition, range), "seed {}", seed);
        counts[got as usize] += 1;
    }
    assert!(counts[0] > 200 && counts[1] > 200, "{:?}", counts);
}
