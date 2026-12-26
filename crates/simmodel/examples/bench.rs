// Times every operation a user waits for, on the production master data.
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use simmodel::simulator::{search_charm_impl, search_extra_skill_impl};
use simmodel::*;

const CHARM_COUNT: usize = 200;

struct Case {
    name: &'static str,
    skills: &'static [(&'static str, i32)],
    limit: i32,
    edit: fn(&mut SearchCondition),
}

const CASES: [Case; 9] = [
    Case {
        name: "light, 10",
        skills: &[("攻撃", 3), ("見切り", 3)],
        limit: 10,
        edit: |_| {},
    },
    Case {
        name: "light, 100",
        skills: &[("攻撃", 3), ("見切り", 3)],
        limit: 100,
        edit: |_| {},
    },
    Case {
        name: "armor build, 100",
        skills: &[
            ("攻撃", 3),
            ("弱点特効", 5),
            ("挑戦者", 3),
            ("超会心", 3),
            ("連撃", 1),
        ],
        limit: 100,
        edit: |_| {},
    },
    Case {
        name: "series build, 100",
        skills: &[
            ("火竜の力", 2),
            ("ヌシの誇り", 3),
            ("弱点特効", 3),
            ("攻撃", 4),
            ("回避性能", 2),
        ],
        limit: 100,
        edit: |_| {},
    },
    Case {
        name: "many skills, 10",
        skills: &[
            ("弱点特効", 5),
            ("渾身", 3),
            ("連撃", 5),
            ("体術", 3),
            ("早食い", 2),
            ("耳栓", 2),
            ("体力回復量ＵＰ", 2),
            ("精霊の加護", 2),
        ],
        limit: 10,
        edit: |_| {},
    },
    Case {
        name: "infeasible",
        skills: &[("攻撃", 5), ("見切り", 5), ("超会心", 5)],
        limit: 10,
        edit: |_| {},
    },
    Case {
        name: "def+resist, 100",
        skills: &[("攻撃", 1), ("防御", 3)],
        limit: 100,
        edit: |c| {
            c.def = Some(380);
            c.fire = Some(5);
            c.water = Some(5);
            c.dragon = Some(0);
        },
    },
    Case {
        name: "best charm, 100",
        skills: &[
            ("攻撃", 5),
            ("見切り", 4),
            ("弱点特効", 5),
            ("挑戦者", 4),
            ("超会心", 3),
        ],
        limit: 100,
        edit: |c| c.is_best_charm_search = true,
    },
    Case {
        name: "best artian, 100",
        skills: &[
            ("火竜の力", 4),
            ("ヌシの誇り", 3),
            ("攻撃", 3),
            ("弱点特効", 3),
        ],
        limit: 100,
        edit: |c| c.is_best_artian_search = true,
    },
];

fn condition(simulator: &Simulator, case: &Case) -> SearchCondition {
    let mut condition = SearchCondition::new();
    condition.weapon_type = WeaponType::GreatSword;
    for (name, level) in case.skills {
        assert!(simulator.masters.is_skill_name(name), "{}", name);
        condition.add_skill(&simulator.masters.make_skill(name, *level));
    }
    (case.edit)(&mut condition);
    condition
}

// Median of up to 5 runs; slow cases run once so the whole bench stays short.
fn measure<T>(name: &str, mut run: impl FnMut() -> T, note: impl Fn(&T) -> String) {
    let mut times = Vec::new();
    let begun = Instant::now();
    let mut last = None;
    while times.len() < 5 && (times.is_empty() || begun.elapsed().as_secs_f64() < 1.0) {
        let started = Instant::now();
        last = Some(run());
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{:<20} {:>10.3} ms  {}",
        name,
        times[times.len() / 2],
        note(&last.unwrap())
    );
}

fn main() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let root = std::env::temp_dir().join(format!("wildssim-bench-{}", uuid::Uuid::new_v4()));
    copy_dir(&source, &root);
    let simulator = Simulator::load(&root).unwrap();
    measure(
        "load",
        || Simulator::load(&root).unwrap(),
        |_| String::new(),
    );

    for case in &CASES {
        let condition = condition(&simulator, case);
        measure(
            case.name,
            || {
                let range = build_search_range(&condition, &simulator.masters);
                let mut searcher = Searcher::new(condition.clone(), range).unwrap();
                let all = searcher.exec_search(case.limit, None);
                (searcher.result_sets, all)
            },
            |(sets, all)| {
                format!(
                    "results={} all={} best={}",
                    sets.len(),
                    all,
                    sets.first().map_or(-1, |set| set.maxdef())
                )
            },
        );
    }

    let cancel = AtomicBool::new(false);
    for index in [0, 2] {
        let condition = condition(&simulator, &CASES[index]);
        measure(
            &format!("extra: {}", CASES[index].name),
            || {
                search_extra_skill_impl(
                    &simulator.masters,
                    &simulator.logic,
                    &condition,
                    &cancel,
                    None,
                )
                .unwrap()
            },
            |skills| format!("results={}", skills.len()),
        );
    }
    for index in [2, 7] {
        let condition = condition(&simulator, &CASES[index]);
        measure(
            &format!("charm: {}", CASES[index].name),
            || {
                search_charm_impl(
                    &simulator.masters,
                    &simulator.logic,
                    &condition,
                    &cancel,
                    None,
                )
                .unwrap()
            },
            |sets| format!("results={}", sets.len()),
        );
    }

    save_charms(&simulator);
    measure(
        &format!("load, {} charms", CHARM_COUNT),
        || Simulator::load(&root).unwrap(),
        |loaded| {
            let charms = &loaded.masters.additional_charms;
            let uppers = charms.iter().filter(|charm| charm.upper.is_some()).count();
            format!("uppers={}", uppers)
        },
    );
    std::fs::remove_dir_all(&root).unwrap();
}

fn save_charms(simulator: &Simulator) {
    let skills = &simulator.masters.skills;
    let charms = (0..CHARM_COUNT)
        .map(|index| {
            let mut charm = Equipment::new(EquipKind::Charm);
            charm.name = format!("bench-charm-{}", index);
            charm.slot1 = (index % 3) as i32;
            charm.slot2 = ((index / 3) % 3) as i32;
            charm.slot3 = ((index / 9) % 2) as i32;
            charm.slot_type2 = 1;
            for (skill, level) in [(0, index % 4 + 1), (1, (index / 4) % 4 + 1)] {
                charm.skills.push(
                    simulator
                        .masters
                        .make_skill(&skills[skill].name, level as i32),
                );
            }
            charm
        })
        .collect::<Vec<_>>();
    simulator
        .file
        .save_additional_charm_csv(&charms, &simulator.masters.my_sets)
        .unwrap();
}

fn copy_dir(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
    }
}
