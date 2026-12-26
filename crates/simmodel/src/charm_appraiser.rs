use crate::error::SimResult;
use crate::model::*;
use crate::searcher::{check_slots, deco_uses, level_of, slot_rows, slot_score};
use crate::solver::{Deco, Goal, Memo};

// Decides which charms can stand in for one given charm: they need its skills
// (decos in their spare slots may help) and room for whatever its slots can hold.
struct Judge<'a> {
    charm: &'a Equipment,
    decos: Vec<Deco>,
    memo: Memo,
}

impl<'a> Judge<'a> {
    fn new(decos: &[Equipment], charm: &'a Equipment) -> SimResult<Judge<'a>> {
        check_slots(charm)?;
        let decos = decos
            .iter()
            .map(|deco| Deco {
                // More than fit in one charm: ownership does not matter here.
                ids: vec![(0, 7)],
                size: deco.slot1 as usize,
                uses: deco_uses(deco.slot_type1),
                row: charm
                    .skills
                    .iter()
                    .map(|skill| level_of(deco, &skill.name))
                    .collect(),
            })
            .filter(|deco| deco.size > 0 && deco.row.iter().any(|level| *level > 0))
            .collect();
        Ok(Judge {
            charm,
            decos,
            memo: Memo::default(),
        })
    }

    // Deco cost of standing in for the charm, or None when `other` cannot.
    fn cost(&mut self, other: &Equipment) -> SimResult<Option<i64>> {
        check_slots(other)?;
        let skills = &self.charm.skills;
        let mut left: Vec<i32> = skills
            .iter()
            .map(|skill| level_of(other, &skill.name) - skill.level)
            .collect();
        let slots = slot_rows(other, false).into_iter();
        left.extend(slots.zip(slot_rows(self.charm, false)).map(|(a, b)| a - b));
        Ok(self
            .memo
            .cost(&self.decos, skills.len(), Goal::Best, &mut left))
    }
}

// True when `left` can stand in for `right`, with these decos to help.
pub fn is_left_upper(decos: &[Equipment], left: &Equipment, right: &Equipment) -> SimResult<bool> {
    Ok(Judge::new(decos, right)?.cost(left)?.is_some())
}

// Finds the strongest replacement for `charm` among `candidates`. An equivalent
// charm (each side can stand in for the other) is only reported when no strictly
// better one exists.
pub fn upper_info_for(
    decos: &[Equipment],
    charm: &Equipment,
    candidates: &[Equipment],
) -> SimResult<Option<UpperInfo>> {
    let mut judge = Judge::new(decos, charm)?;
    let mut uppers = Vec::new();
    for other in candidates.iter().filter(|other| other.name != charm.name) {
        if let Some(cost) = judge.cost(other)? {
            uppers.push((slot_score(other) - cost, other));
        }
    }
    uppers.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let mut found = None;
    for (_, upper) in uppers {
        let is_full_upper = !is_left_upper(decos, charm, upper)?;
        if is_full_upper || found.is_none() {
            found = Some(UpperInfo {
                name: upper.name.clone(),
                disp_name: upper.disp_name().to_string(),
                is_full_upper,
            });
        }
        if is_full_upper {
            break;
        }
    }
    Ok(found)
}
