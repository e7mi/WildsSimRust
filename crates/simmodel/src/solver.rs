// Exact best-first search over one item per part plus decorations.
//
// Two upper bounds steer it, and neither can be too low:
// - Prices: for any prices >= 0 on the ">=" rows,
//     score(x) <= sum over parts of max(score + prices * row) - prices * need.
//   The LP only suggests good prices. They are rounded to integers before use, so
//   floating point error can cost speed but never a wrong or missing answer.
// - Filling: the picked items plus the best of every column over the open parts,
//   completed with the cheapest decos. With no open part this is the real score.
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

pub(crate) const PARTS: usize = 7;
pub(crate) const SIZES: usize = 4;
// Rows for slots usable by weapon decos, by armor decos, and by any deco.
pub(crate) const SLOT_ROWS: usize = SIZES * 3;
const PRICE_UNIT: i64 = 1024;
// Steps a tree may take without an answer before it is split. Setting up the two
// halves costs about as much.
const PATIENCE: usize = if cfg!(test) { 9 } else { 400 };
// Stands for leaving a part empty in an item list.
const NOTHING: u32 = u32::MAX;
const MEMO_LIMIT: usize = 200_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goal {
    Best,
    // Any feasible answer will do. Scores count spare slots, never negative.
    Exists,
}

pub(crate) struct Item {
    pub id: usize,
    pub score: i64,
    // Contribution to each row of `Model::need`, then the slot rows.
    pub row: Vec<i32>,
    // Armor sold as one set can only be worn together with the same group.
    pub group: Option<i32>,
}

// The items of one part, best score first.
pub(crate) struct Part(Vec<Item>);

impl Part {
    pub fn new(mut items: Vec<Item>, goal: Goal) -> Part {
        items.sort_by_key(|item| Reverse((item.score, item.row.iter().sum::<i32>())));
        let mut part = Part(items);
        if goal == Goal::Exists {
            let all: Vec<u32> = (0..part.0.len() as u32).collect();
            let mut front = part.front(&all).into_iter().peekable();
            let mut index = 0;
            part.0.retain(|_| {
                index += 1;
                front.next_if_eq(&(index - 1)).is_some()
            });
        }
        part
    }

    // Items of an ascending list that no other one there beats in every column.
    fn front(&self, list: &[u32]) -> Vec<u32> {
        let mut front: Vec<u32> = Vec::new();
        for index in list.iter().filter(|index| **index != NOTHING) {
            let item = &self.0[*index as usize];
            let beaten = front.iter().any(|other| {
                let other = &self.0[*other as usize];
                other.group == item.group && other.row.iter().zip(&item.row).all(|(a, b)| a >= b)
            });
            if !beaten {
                front.push(*index);
            }
        }
        front
    }

    fn get(&self, item: u32) -> Option<&Item> {
        (item != NOTHING).then(|| &self.0[item as usize])
    }

    fn price(&self, item: u32, caps: &[i32], prices: &[i64]) -> i64 {
        // Capped columns can be negative for every item, so an empty part counts too.
        let capped = |row: &mut dyn Iterator<Item = i32>| {
            let row = row.zip(caps).zip(prices);
            row.map(|((value, cap), price)| value.min(*cap) as i64 * price)
                .sum::<i64>()
        };
        match self.get(item) {
            Some(item) => item.score * PRICE_UNIT + capped(&mut item.row.iter().copied()),
            None => capped(&mut std::iter::repeat(0)),
        }
    }

    fn column(&self, item: u32, column: usize) -> i64 {
        self.get(item).map_or(0, |item| match column {
            0 => item.score,
            _ => item.row[column - 1] as i64,
        })
    }

    pub fn ids(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().map(|item| item.id)
    }
}

#[derive(Clone)]
pub(crate) struct Deco {
    // Decos that look the same to this search, with how many are owned.
    pub ids: Vec<(usize, i32)>,
    pub size: usize,
    pub uses: [bool; 3],
    // Contribution to the first `Model::filled` rows.
    pub row: Vec<i32>,
}

impl Deco {
    fn count(&self) -> i32 {
        self.ids.iter().map(|(_, count)| count).sum()
    }

    fn cost(&self, goal: Goal) -> i64 {
        match goal {
            Goal::Best => 80 + self.size as i64,
            Goal::Exists => self.size as i64,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Model {
    pub parts: [Arc<Part>; PARTS],
    // Parts that may not stay empty.
    pub forced: [bool; PARTS],
    pub decos: Vec<Deco>,
    // Lower bound of each row: `skills` rows decos raise, then rows they lower
    // (up to `filled`), then rows they do not touch.
    pub need: Vec<i32>,
    pub skills: usize,
    pub filled: usize,
}

pub(crate) struct Answer {
    // Part and item id.
    pub items: Vec<(usize, usize)>,
    // Deco id and count.
    pub decos: Vec<(usize, i32)>,
}

// Item indexes, or NOTHING, that a tree may use for one part.
type List = Arc<Vec<u32>>;

// One region of the search with its own prices.
struct Tree {
    lists: [List; PARTS],
    // The items of each list the LP has to look at.
    fronts: [List; PARTS],
    caps: Caps,
    prices: Vec<i64>,
    bound: i64,
    // How much of each item the LP solution uses.
    shares: Vec<(usize, u32, f64)>,
    // Set up when the tree is first reached.
    open: Option<Open>,
    steps: usize,
}

// What a value in each row may count for at most, per part and for decos. When a
// part gives at least `least` and the parts together lack `missing`, more than
// `least + missing` never helps. Capping there keeps every answer valid and stops
// the LP from meeting a need with a small fraction of a strong item.
struct Caps {
    parts: [Vec<i32>; PARTS],
    decos: Vec<i32>,
}

impl Caps {
    fn new(model: &Model, lists: &[List; PARTS]) -> Caps {
        let width = model.need.len() + SLOT_ROWS;
        let mut parts = [const { Vec::new() }; PARTS];
        for ((caps, part), list) in parts.iter_mut().zip(&model.parts).zip(lists) {
            *caps = vec![i32::MAX; width];
            for item in list.iter() {
                match part.get(*item) {
                    Some(item) => {
                        for (cap, value) in caps.iter_mut().zip(&item.row) {
                            *cap = (*cap).min(*value);
                        }
                    }
                    None => caps.iter_mut().for_each(|cap| *cap = (*cap).min(0)),
                }
            }
        }
        let mut decos = vec![i32::MAX; width];
        for (row, need) in model.need.iter().enumerate() {
            let least: i32 = parts.iter().map(|caps| caps[row]).sum();
            decos[row] = (need - least).max(0);
        }
        // Decos lower the upper limit rows, which breaks the argument there.
        decos[model.skills..model.filled].fill(i32::MAX);
        for caps in &mut parts {
            for (cap, missing) in caps.iter_mut().zip(&decos) {
                *cap = if *missing == i32::MAX {
                    i32::MAX
                } else {
                    *cap + missing
                };
            }
        }
        Caps { parts, decos }
    }
}

struct Open {
    // Price and item, best price first.
    choices: [Vec<(i64, u32)>; PARTS],
    order: [usize; PARTS],
    // Per depth: best score and best columns, minus the need, of the open parts.
    rest: Vec<(i64, Vec<i32>)>,
}

struct Node {
    price_bound: i64,
    fill_bound: i64,
    // Both bounds are then the exact score.
    solved: bool,
    // Go deep before wide: set when any answer will do.
    dive: bool,
    // Number of decided parts; the last of them still has untried siblings.
    depth: u8,
    tree: u32,
    picks: [u16; PARTS],
}

impl Node {
    fn bound(&self) -> i64 {
        self.price_bound.min(self.fill_bound)
    }

    fn key(&self) -> (u8, i64, bool, u8, Reverse<u32>, Reverse<[u16; PARTS]>) {
        (
            if self.dive { self.depth } else { 0 },
            self.bound(),
            self.solved,
            self.depth,
            Reverse(self.tree),
            Reverse(self.picks),
        )
    }
}

impl PartialEq for Node {
    fn eq(&self, other: &Node) -> bool {
        self.key() == other.key()
    }
}

impl Eq for Node {}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Node) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Node {
    fn cmp(&self, other: &Node) -> Ordering {
        self.key().cmp(&other.key())
    }
}

pub(crate) struct Solver {
    model: Model,
    goal: Goal,
    // None once split; nodes left over from it are dropped when they come up.
    trees: Vec<Option<Tree>>,
    heap: BinaryHeap<Node>,
    floor: i64,
    // Answers with an empty part: anything containing one is skipped.
    partial: Vec<Vec<(usize, usize)>>,
    // The other answers. Splitting a tree starts it over, so they can come again.
    full: HashSet<Vec<(usize, usize)>>,
    // Items that are only an answer alone, listed last.
    idle: Vec<(usize, usize)>,
    memo: Memo,
    left: Vec<i32>,
}

impl Solver {
    pub fn new(mut model: Model, goal: Goal) -> Solver {
        merge_decos(&mut model.decos);
        let trivial = !model.forced.contains(&true) && model.need.iter().all(|need| *need <= 0);
        let mut idle = Vec::new();
        let mut groups = vec![None];
        for item in model.parts.iter().flat_map(|part| &part.0) {
            if !groups.contains(&item.group) {
                groups.push(item.group);
            }
        }
        let mut solver = Solver {
            floor: floor(&model, goal) * PRICE_UNIT,
            goal,
            trees: Vec::new(),
            heap: BinaryHeap::new(),
            partial: Vec::new(),
            full: HashSet::new(),
            idle: Vec::new(),
            memo: Memo::default(),
            left: Vec::new(),
            model,
        };
        for group in groups {
            let mut lists = [const { Vec::new() }; PARTS];
            for (part, list) in lists.iter_mut().enumerate() {
                let grouped = group.is_some() && (1..=5).contains(&part);
                let optional = !solver.model.forced[part] && !grouped;
                if optional {
                    list.push(NOTHING);
                }
                for (index, item) in solver.model.parts[part].0.iter().enumerate() {
                    if item.group != if grouped { group } else { None } {
                        continue;
                    }
                    if optional && is_idle(item, solver.model.need.len()) {
                        let mut rows = item.row.iter().zip(&solver.model.need);
                        let enough = rows.all(|(value, need)| value >= need);
                        if trivial && enough && group.is_none() {
                            idle.push((part, item.id));
                        }
                        continue;
                    }
                    list.push(index as u32);
                }
            }
            let fronts =
                std::array::from_fn(|part| Arc::new(solver.model.parts[part].front(&lists[part])));
            solver.grow(lists.map(Arc::new), fronts, i64::MAX);
        }
        solver.idle = idle;
        solver
    }

    // The next best answer, or None when nothing is left. `stop` is polled so a
    // long search can be interrupted without losing its place.
    pub fn next(&mut self, stop: impl Fn() -> bool) -> Option<Answer> {
        while !self.heap.is_empty() {
            if stop() {
                return None;
            }
            let Some(mut node) = self.heap.pop() else {
                break;
            };
            let id = node.tree as usize;
            if node.depth == 0 {
                self.open(id);
                node.depth = 1;
            }
            let Some(tree) = &mut self.trees[id] else {
                continue;
            };
            if node.solved {
                tree.steps = 0;
                if let Some(answer) = self.answer(&node) {
                    return Some(answer);
                }
                continue;
            }
            tree.steps += 1;
            if tree.steps == PATIENCE && self.split(id) {
                continue;
            }
            let open = self.opened(&node);
            let depth = node.depth as usize;
            let list = &open.choices[open.order[depth - 1]];
            let pick = node.picks[depth - 1] as usize;
            if pick + 1 < list.len() {
                let mut picks = node.picks;
                picks[depth - 1] += 1;
                let price_bound = node.price_bound - list[pick].0 + list[pick + 1].0;
                self.push(Node {
                    price_bound,
                    picks,
                    ..node
                });
            }
            if let Some(score) = self.fill(&node) {
                node.fill_bound = score * PRICE_UNIT;
                if depth < PARTS {
                    node.depth += 1;
                } else {
                    node.price_bound = node.fill_bound;
                    node.solved = true;
                }
                self.push(node);
            }
        }
        self.idle.pop().map(|item| Answer {
            items: vec![item],
            decos: Vec::new(),
        })
    }

    pub fn is_done(&self) -> bool {
        self.heap.is_empty() && self.idle.is_empty()
    }

    fn push(&mut self, node: Node) {
        if node.bound() >= self.floor {
            self.heap.push(node);
        }
    }

    // Adds the tree of these item lists unless it has no answer. `limit` is the
    // bound of the tree it was split from.
    fn grow(&mut self, lists: [List; PARTS], fronts: [List; PARTS], limit: i64) {
        if lists.iter().any(|list| list.is_empty()) {
            return;
        }
        let model = &self.model;
        let caps = Caps::new(model, &lists);
        let (prices, shares) = lp_prices(model, &fronts, &caps, self.goal);
        let mut bound = model.decos.iter().fold(0, |sum, deco| {
            sum + deco.count() as i64
                * deco_gain(deco, &caps.decos, model.need.len(), &prices, self.goal).max(0)
        });
        for (need, price) in model.need.iter().zip(&prices) {
            bound -= *need as i64 * price;
        }
        for ((part, list), caps) in model.parts.iter().zip(&lists).zip(&caps.parts) {
            let best = list.iter().map(|item| part.price(*item, caps, &prices));
            let best = best.max();
            bound += best.unwrap();
        }
        let node = Node {
            price_bound: bound,
            fill_bound: limit,
            solved: false,
            dive: self.goal == Goal::Exists,
            depth: 0,
            tree: self.trees.len() as u32,
            picks: [0; PARTS],
        };
        if node.bound() < self.floor {
            return;
        }
        self.trees.push(Some(Tree {
            lists,
            fronts,
            caps,
            prices,
            bound: node.bound(),
            shares,
            open: None,
            steps: 0,
        }));
        self.push(node);
    }

    fn open(&mut self, tree: usize) {
        let model = &self.model;
        let tree = self.trees[tree].as_mut().unwrap();
        let choices: [Vec<(i64, u32)>; PARTS] = std::array::from_fn(|part| {
            let items = tree.lists[part].iter();
            let caps = &tree.caps.parts[part];
            let price = |item: &u32| (model.parts[part].price(*item, caps, &tree.prices), *item);
            let mut choices: Vec<_> = items.map(price).collect();
            // Stable, so an empty part comes before items that add nothing.
            choices.sort_by_key(|(price, _)| Reverse(*price));
            choices
        });
        // Parts with few good choices first keep the tree narrow.
        let mut order = [0, 1, 2, 3, 4, 5, 6];
        order.sort_by_key(|part| {
            let list = &choices[*part];
            list.partition_point(|(price, _)| *price > list[0].0 - 8000 * PRICE_UNIT)
        });

        let width = model.need.len() + SLOT_ROWS;
        let mut row = vec![0; width];
        for (slot, need) in row.iter_mut().zip(&model.need) {
            *slot = -need;
        }
        let mut rest = vec![(0, row)];
        for part in order.iter().rev() {
            let (mut score, mut row) = rest[rest.len() - 1].clone();
            let items = tree.lists[*part].iter();
            let items: Vec<_> = items.map(|item| model.parts[*part].get(*item)).collect();
            let best = items.iter().map(|item| item.map_or(0, |item| item.score));
            score += best.max().unwrap();
            for (column, slot) in row.iter_mut().enumerate() {
                let best = items.iter().map(|item| item.map_or(0, |i| i.row[column]));
                *slot += best.max().unwrap();
            }
            rest.push((score, row));
        }
        rest.reverse();
        tree.open = Some(Open {
            choices,
            order,
            rest,
        });
    }

    // Replaces a tree by two that divide one part between them. Each gets prices
    // of its own, which bound it more tightly. False when nothing is left to
    // divide.
    fn split(&mut self, tree: usize) -> bool {
        let old = self.trees[tree].as_ref().unwrap();
        let Some((part, column, limit)) = self.division(old) else {
            return false;
        };
        let old = self.trees[tree].take().unwrap();
        let (lists, fronts, bound) = (old.lists, old.fronts, old.bound);
        let (high, low): (Vec<u32>, Vec<u32>) = lists[part]
            .iter()
            .partition(|item| self.model.parts[part].column(**item, column) >= limit);
        for list in [high, low] {
            let (mut lists, mut fronts) = (lists.clone(), fronts.clone());
            fronts[part] = Arc::new(self.model.parts[part].front(&list));
            lists[part] = Arc::new(list);
            self.grow(lists, fronts, bound);
        }
        true
    }

    // The part, column and value that cut the LP solution most evenly, so that
    // neither half can keep it. Column 0 is the score.
    fn division(&self, tree: &Tree) -> Option<(usize, usize, i64)> {
        let columns = 1 + self.model.need.len() + SLOT_ROWS;
        let mut best = (0.01, None);
        for (index, part) in self.model.parts.iter().enumerate() {
            let shares = tree.shares.iter().filter(|(part, ..)| *part == index);
            let mut shares: Vec<(u32, f64)> = shares.map(|(_, item, x)| (*item, *x)).collect();
            if tree.lists[index].contains(&NOTHING) {
                let used: f64 = shares.iter().map(|(_, share)| share).sum();
                shares.push((NOTHING, 1.0 - used));
            }
            for column in 0..columns {
                for (item, _) in &shares {
                    let limit = part.column(*item, column);
                    let (mut high, mut low) = (0.0, 0.0);
                    for (item, share) in &shares {
                        if part.column(*item, column) >= limit {
                            high += share;
                        } else {
                            low += share;
                        }
                    }
                    if high.min(low) > best.0 {
                        best = (high.min(low), Some((index, column, limit)));
                    }
                }
            }
        }
        // The LP already picks whole items: divide any column that still differs.
        best.1.or_else(|| {
            (0..PARTS)
                .flat_map(|part| (1..columns).chain([0]).map(move |column| (part, column)))
                .find_map(|(part, column)| {
                    let list = tree.lists[part].iter();
                    let values = list.map(|item| self.model.parts[part].column(*item, column));
                    let (low, high) = values.fold((i64::MAX, i64::MIN), |(low, high), value| {
                        (low.min(value), high.max(value))
                    });
                    (low < high).then_some((part, column, high))
                })
        })
    }

    fn opened(&self, node: &Node) -> &Open {
        let tree = self.trees[node.tree as usize].as_ref().unwrap();
        tree.open.as_ref().unwrap()
    }

    fn picked<'a>(&'a self, node: &'a Node) -> impl Iterator<Item = (usize, &'a Item)> {
        let open = self.opened(node);
        let parts = open.order[..node.depth as usize].iter();
        parts.zip(&node.picks).filter_map(|(part, pick)| {
            let (_, item) = open.choices[*part][*pick as usize];
            Some((*part, self.model.parts[*part].get(item)?))
        })
    }

    // The filling bound of a node, or None when no completion can work.
    fn fill(&mut self, node: &Node) -> Option<i64> {
        let mut left = std::mem::take(&mut self.left);
        let open = self.opened(node);
        let (rest, open) = &open.rest[node.depth as usize];
        let mut score = *rest;
        left.clone_from(open);
        for (_, item) in self.picked(node) {
            score += item.score;
            for (slot, value) in left.iter_mut().zip(&item.row) {
                *slot += value;
            }
        }
        let model = &self.model;
        let stats = model.filled..model.need.len();
        let cost = if left[stats.clone()].iter().any(|value| *value < 0) {
            None
        } else {
            left.drain(stats);
            self.memo
                .cost(&model.decos, model.skills, self.goal, &mut left)
        };
        self.left = left;
        cost.map(|cost| score - cost)
    }

    fn answer(&mut self, node: &Node) -> Option<Answer> {
        let mut items: Vec<_> = self
            .picked(node)
            .map(|(part, item)| (part, item.id))
            .collect();
        if items.is_empty() {
            return None;
        }
        items.sort_unstable();
        if self
            .partial
            .iter()
            .any(|known| known.iter().all(|item| items.contains(item)))
        {
            return None;
        }
        if items.len() < PARTS {
            self.partial.push(items.clone());
        } else if !self.full.insert(items.clone()) {
            return None;
        }
        self.fill(node);
        let mut used = vec![0; self.model.decos.len()];
        for deco in self.memo.decos(&self.left) {
            used[*deco as usize] += 1;
        }
        let mut decos = Vec::new();
        for (deco, mut left) in self.model.decos.iter().zip(used) {
            for (id, count) in &deco.ids {
                let take = left.min(*count);
                if take > 0 {
                    decos.push((*id, take));
                    left -= take;
                }
            }
        }
        Some(Answer { items, decos })
    }
}

// Leaving the part empty is as good, so a set with an idle item always contains
// an answer without it, unless it is the only item and nothing at all is needed.
fn is_idle(item: &Item, need: usize) -> bool {
    item.score <= 0
        && item.row[..need].iter().all(|value| *value <= 0)
        && item.row[need..].iter().all(|value| *value == 0)
}

fn merge_decos(decos: &mut Vec<Deco>) {
    let mut kept: Vec<Deco> = Vec::new();
    for deco in decos.drain(..) {
        if deco.count() <= 0 || deco.row.iter().all(|value| *value <= 0) {
            continue;
        }
        match kept
            .iter_mut()
            .find(|k| k.size == deco.size && k.uses == deco.uses && k.row == deco.row)
        {
            Some(same) => same.ids.extend(deco.ids),
            None => kept.push(deco),
        }
    }
    *decos = kept;
}

// No answer scores lower than this.
fn floor(model: &Model, goal: Goal) -> i64 {
    if goal == Goal::Exists {
        return 0;
    }
    let slot_row = model.need.len() + 2 * SIZES;
    let of = |part: &Arc<Part>| {
        let score = part.0.iter().map(|item| item.score).min();
        let slots = part.0.iter().map(|item| item.row[slot_row]).max();
        score.unwrap_or(0).min(0) - slots.unwrap_or(0) as i64 * (80 + SIZES as i64)
    };
    model.parts.iter().map(of).sum()
}

// Remembers the cheapest filling for each amount left to fill.
#[derive(Default)]
pub(crate) struct Memo {
    known: HashMap<Box<[i32]>, Option<Filling>, BuildHasherDefault<WordHasher>>,
}

struct Filling {
    cost: i64,
    decos: Box<[u16]>,
}

impl Memo {
    // `left` holds supply minus need for the filled rows, then the free slots.
    // Surplus skill levels are cut off first, so equal cases share an entry.
    pub fn cost(
        &mut self,
        decos: &[Deco],
        skills: usize,
        goal: Goal,
        left: &mut [i32],
    ) -> Option<i64> {
        for value in &mut left[..skills] {
            *value = (*value).min(0);
        }
        if let Some(filling) = self.known.get(&*left) {
            return filling.as_ref().map(|filling| filling.cost);
        }
        let key: Box<[i32]> = (&*left).into();
        // Items alone can break an upper limit or, for charms, the slot count.
        let filling = if left[skills..].iter().any(|value| *value < 0) {
            None
        } else {
            let mut fill = Fill {
                decos,
                skills,
                goal,
                best: None,
                stack: Vec::new(),
                counts: vec![0; decos.len()],
            };
            fill.run(left, 0, (0, 0));
            fill.best
        };
        let cost = filling.as_ref().map(|filling| filling.cost);
        if self.known.len() >= MEMO_LIMIT {
            self.known.clear();
        }
        self.known.insert(key, filling);
        cost
    }

    fn decos(&self, left: &[i32]) -> &[u16] {
        match self.known.get(left) {
            Some(Some(filling)) => &filling.decos,
            _ => &[],
        }
    }
}

struct Fill<'a> {
    decos: &'a [Deco],
    skills: usize,
    goal: Goal,
    best: Option<Filling>,
    stack: Vec<u16>,
    counts: Vec<i32>,
}

impl Fill<'_> {
    // Costs are positive, so a cheapest filling has no spare deco: some deco of
    // it always raises the first unmet skill, and branching on those is complete.
    // `last` is the skill and deco of the previous step: decos for one skill are
    // taken in ascending order, so no combination is tried in two orders.
    fn run(&mut self, left: &mut [i32], cost: i64, last: (usize, usize)) {
        let Some(skill) = left[..self.skills].iter().position(|value| *value < 0) else {
            self.best = Some(Filling {
                cost,
                decos: self.stack.as_slice().into(),
            });
            return;
        };
        let start = if last.0 == skill { last.1 } else { 0 };
        let usable = self.decos.iter().zip(&self.counts).skip(start);
        let supply = usable.map(|(deco, used)| (deco.count() - used) * deco.row[skill].max(0));
        if supply.sum::<i32>() < -left[skill] {
            return;
        }
        for (index, deco) in self.decos.iter().enumerate().skip(start) {
            let cost = cost + deco.cost(self.goal);
            if deco.row[skill] <= 0
                || self.counts[index] >= deco.count()
                || self.best.as_ref().is_some_and(|best| cost >= best.cost)
            {
                continue;
            }
            place(deco, left, 1);
            if left[self.skills..].iter().all(|value| *value >= 0) {
                self.counts[index] += 1;
                self.stack.push(index as u16);
                self.run(left, cost, (skill, index));
                self.stack.pop();
                self.counts[index] -= 1;
            }
            place(deco, left, -1);
        }
    }
}

fn place(deco: &Deco, left: &mut [i32], sign: i32) {
    let (filled, slots) = left.split_at_mut(deco.row.len());
    for (left, value) in filled.iter_mut().zip(&deco.row) {
        *left += sign * value;
    }
    for (slots, used) in slots.chunks_mut(SIZES).zip(deco.uses) {
        if used {
            for slot in &mut slots[..deco.size] {
                *slot -= sign;
            }
        }
    }
}

// The memo is looked up at every step and its keys are not hostile input, so a
// plain multiply hash is enough.
#[derive(Default)]
struct WordHasher(u64);

impl Hasher for WordHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(word))
                .wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
}

fn deco_gain(deco: &Deco, caps: &[i32], need: usize, prices: &[i64], goal: Goal) -> i64 {
    let mut gain = -deco.cost(goal) * PRICE_UNIT;
    for ((value, cap), price) in deco.row.iter().zip(caps).zip(prices) {
        gain += *value.min(cap) as i64 * price;
    }
    for (prices, used) in prices[need..].chunks(SIZES).zip(deco.uses) {
        if used {
            gain -= prices[..deco.size].iter().sum::<i64>();
        }
    }
    gain
}

// Outweighs any score even when a need is missed by a hundredth, so a tree whose
// LP has no solution ends up below the floor.
const PENALTY: f64 = 1e8;
// Any price gives a valid bound. This cap keeps the sums inside i64.
const MAX_PRICE: f64 = 4.0 * PENALTY;
const EPS: f64 = 1e-6;
const MAX_PIVOTS: usize = 400;

// Row prices from the LP relaxation, as integers in 1/PRICE_UNIT, and the items
// its solution uses. The caller charges for deco counts, so their own prices are
// not returned.
fn lp_prices(
    model: &Model,
    fronts: &[List; PARTS],
    caps: &Caps,
    goal: Goal,
) -> (Vec<i64>, Vec<(usize, u32, f64)>) {
    let need = model.need.len();
    let rows = need + SLOT_ROWS;
    // Score, part and item (None for a deco), and the row values.
    type Column = (f64, Option<(usize, u32)>, Vec<f64>);
    let mut columns: Vec<Column> = Vec::new();
    for (part, front) in fronts.iter().enumerate() {
        for index in front.iter() {
            let item = &model.parts[part].0[*index as usize];
            let row = item.row.iter().zip(&caps.parts[part]);
            let row = row.map(|(value, cap)| *value.min(cap) as f64).collect();
            columns.push((item.score as f64, Some((part, *index)), row));
        }
    }
    for deco in &model.decos {
        let mut row = vec![0.0; rows];
        for ((slot, value), cap) in row.iter_mut().zip(&deco.row).zip(&caps.decos) {
            *slot = *value.min(cap) as f64;
        }
        for (slots, used) in row[need..].chunks_mut(SIZES).zip(deco.uses) {
            if used {
                slots[..deco.size].fill(-1.0);
            }
        }
        columns.push((-(deco.cost(goal) as f64), None, row));
    }

    // Only decos owned in smaller numbers than the needs could take get a line.
    let first_deco = columns.len() - model.decos.len();
    let mut scarce = Vec::new();
    for (index, deco) in model.decos.iter().enumerate() {
        let missing = deco.row.iter().zip(&caps.decos).take(model.skills);
        let useful = missing.filter(|(level, _)| **level > 0);
        let useful = useful.map(|(level, missing)| (missing + level - 1) / level);
        if useful.max().is_some_and(|useful| deco.count() < useful) {
            scarce.push((first_deco + index, deco.count()));
        }
    }

    // One line per row, part and scarce deco, each with a slack column; limits
    // come last.
    let lines = rows + PARTS + scarce.len();
    let limits = columns.len() + lines;
    let width = limits + 1;
    let mut table = vec![0.0; lines * width];
    let mut profit = vec![0.0; width];
    for (index, (score, part, row)) in columns.iter().enumerate() {
        profit[index] = *score;
        for (line, value) in row.iter().enumerate() {
            table[line * width + index] = -value;
        }
        if let Some((part, _)) = part {
            table[(rows + part) * width + index] = 1.0;
        }
    }
    for (line, (column, count)) in scarce.iter().enumerate() {
        let cells = &mut table[(rows + PARTS + line) * width..][..width];
        cells[*column] = 1.0;
        cells[limits] = *count as f64;
    }
    for (line, cells) in table.chunks_mut(width).enumerate() {
        cells[columns.len() + line] = 1.0;
        if line < need {
            cells[limits] = -model.need[line] as f64;
        } else if (rows..rows + PARTS).contains(&line) {
            cells[limits] = 1.0;
        }
        // An unmet row starts with a penalty variable in the basis. Its column
        // never returns, so only its effect on the profit line is kept.
        if cells[limits] < 0.0 {
            for (cell, profit) in cells.iter_mut().zip(&mut profit) {
                *cell = -*cell;
                *profit += PENALTY * *cell;
            }
        }
    }
    let mut basis: Vec<usize> = (columns.len()..limits).collect();
    let mut pivot_line = vec![0.0; width];
    for _ in 0..MAX_PIVOTS {
        let mut enter = 0;
        for column in 1..limits {
            if profit[column] > profit[enter] {
                enter = column;
            }
        }
        let gain = profit[enter];
        if gain <= EPS {
            break;
        }
        let mut leave = None;
        let mut ratio = f64::INFINITY;
        for (line, cells) in table.chunks(width).enumerate() {
            if cells[enter] > EPS && cells[limits] / cells[enter] < ratio {
                ratio = cells[limits] / cells[enter];
                leave = Some(line);
            }
        }
        let Some(leave) = leave else {
            break;
        };
        let cells = &mut table[leave * width..][..width];
        basis[leave] = enter;
        let pivot = cells[enter];
        for (cell, copy) in cells.iter_mut().zip(&mut pivot_line) {
            *cell /= pivot;
            *copy = *cell;
        }
        for (line, cells) in table.chunks_mut(width).enumerate() {
            let factor = cells[enter];
            if line != leave && factor != 0.0 {
                for (cell, by) in cells.iter_mut().zip(&pivot_line) {
                    *cell -= factor * by;
                }
            }
        }
        for (cell, by) in profit.iter_mut().zip(&pivot_line) {
            *cell -= gain * by;
        }
    }
    let prices = profit[columns.len()..][..rows]
        .iter()
        .map(|profit| ((-profit).clamp(0.0, MAX_PRICE) * PRICE_UNIT as f64).round() as i64)
        .collect();
    let shares = basis
        .iter()
        .zip(table.chunks(width))
        .filter_map(|(column, cells)| {
            let (part, item) = columns.get(*column)?.1?;
            Some((part, item, cells[limits]))
        })
        .collect();
    (prices, shares)
}
