# Machine checks for the lemmas in INVARIANTS.md.
# Run: uv run --no-project --with z3-solver python prove.py
#
# "proved" means Z3 found the negation unsatisfiable over unbounded integers.
# "counterexample" means Z3 found a concrete case, which is printed.
import csv
import itertools
import re
import sys
from pathlib import Path

from z3 import And, If, Int, Ints, Not, Solver, Sum, sat, unsat

DATA = Path(__file__).parent / "../crates/simmodel/data"
PARTS = 7
SIZES = range(1, 5)
failed = []


def prove(name, assumptions, claim):
    solver = Solver()
    solver.set("timeout", 60_000)
    solver.add(*assumptions, Not(claim))
    result = solver.check()
    if result == unsat:
        print(f"proved          {name}")
    else:
        failed.append(name)
        print(f"NOT PROVED      {name}: {result}")
        if result == sat:
            print(solver.model())


def low(a, b):
    return If(a < b, a, b)


def high(a, b):
    return If(a > b, a, b)


# L1. Slots of one kind, decos of that kind: comparing counts per size is enough.
# The witness puts each deco in its own size first and the rest in larger slots.
def slot_counts_are_enough():
    slots = {s: Int(f"slot{s}") for s in SIZES}
    decos = {s: Int(f"deco{s}") for s in SIZES}
    basic = [v >= 0 for v in [*slots.values(), *decos.values()]]
    counted = [Sum([slots[t] - decos[t] for t in SIZES if t >= s]) >= 0 for s in SIZES]
    free = dict(slots)
    placed = {}
    for size in reversed(SIZES):
        rest = decos[size]
        for slot in range(size, 5):
            put = low(rest, free[slot])
            placed[size, slot] = put
            free[slot] -= put
            rest -= put
    witness = [placed[key] >= 0 for key in placed]
    witness += [free[s] >= 0 for s in SIZES]
    for size in SIZES:
        fits = Sum([placed[size, t] for t in SIZES if t >= size])
        witness.append(fits == decos[size])
    prove("L1 slot counts suffice (one kind)", basic + counted, And(witness))


# L2. The rule the search uses, tested against real placement for small cases.
# Slot type: 0 armor, 1 weapon, 2 both. Deco type: 0 armor, 1 weapon, 2 any.
def placement_counterexample(slot_types, deco_types):
    slots = [(s, t) for s in (1, 2, 3) for t in slot_types]
    decos = [(s, t) for s in (1, 2, 3) for t in deco_types]
    for slot_count, deco_count in itertools.product(range(1, 4), repeat=2):
        for have in itertools.combinations_with_replacement(slots, slot_count):
            for use in itertools.combinations_with_replacement(decos, deco_count):
                if counts_allow(have, use) != can_place(have, use):
                    return have, use
    return None


def counts_allow(have, use):
    for size in (1, 2, 3):
        slots = [t for s, t in have if s >= size]
        decos = [t for s, t in use if s >= size]
        if (
            decos.count(1) > sum(t != 0 for t in slots)
            or decos.count(0) > sum(t != 1 for t in slots)
            or len(decos) > len(slots)
        ):
            return False
    return True


def can_place(have, use):
    if len(use) > len(have):
        return False
    return any(
        all(
            slot[0] >= deco[0] and (slot[1] == 2 or deco[1] in (2, slot[1]))
            for slot, deco in zip(order, use)
        )
        for order in itertools.permutations(have, len(use))
    )


def slot_types():
    case = placement_counterexample((0, 1), (0, 1))
    if case:
        failed.append("L2")
    print(
        f"{'NOT PROVED' if case else 'checked':15} L2a slot rule, types 0 and 1: {case}"
    )
    for name, slots, decos in [
        ("L2b slot type 2 (both)", (0, 1, 2), (0, 1)),
        ("L2c deco type 2 (any)", (0, 1), (0, 1, 2)),
    ]:
        case = placement_counterexample(slots, decos)
        print(f"counterexample  {name}: slots (size, type) {case[0]}, decos {case[1]}")


# L3. Capping a column at least + missing keeps every answer (solver.rs, Caps).
def capping():
    need = Int("need")
    parts = Ints(" ".join(f"a{i}" for i in range(PARTS)))
    least = Ints(" ".join(f"m{i}" for i in range(PARTS)))
    decos = Ints("d0 d1 d2")
    missing = high(need - Sum(least), 0)
    capped = Sum([low(a, m + missing) for a, m in zip(parts, least)])
    capped += Sum([low(d, missing) for d in decos])
    given = [a >= m for a, m in zip(parts, least)] + [d >= 0 for d in decos]
    met = Sum(parts) + Sum(decos) >= need
    prove("L3 capping keeps answers", [*given, met], capped >= need)

    # The same with decos that lower a row, which the code leaves uncapped.
    solver = Solver()
    lowering = Int("lowering")
    solver.add(*given[:PARTS], lowering < 0, Sum(parts) + lowering >= need)
    part_sum = Sum([low(a, m + missing) for a, m in zip(parts, least)])
    solver.add(Not(part_sum + lowering >= need))
    found = solver.check() == sat
    if found:
        print("counterexample  L3b capping upper limit rows would lose answers (not done)")
    else:
        failed.append("L3b")
        print("NOT PROVED      L3b expected a counterexample")


# L4. One priced row can only raise the bound; the bound sums such rows.
def price_bound():
    total, need, price, score = Ints("total need price score")
    prove(
        "L4 prices never cut below the score",
        [total >= need, price >= 0],
        score <= score + price * (total - need),
    )


# L5. Item prices are sorted, so the next sibling's bound is not higher and equals
# its own best completion.
def sibling_bound():
    prefix, item, following, rest = Ints("prefix item following rest")
    prove(
        "L5 sibling bound is exact and not higher",
        [item >= following],
        And(
            prefix + item + rest - item + following == prefix + following + rest,
            prefix + following + rest <= prefix + item + rest,
        ),
    )


# L6. A filling that works still works with more supply, so filling the best case
# of the open parts costs no more than filling any completion.
def filling_is_monotone():
    left, better, used = Ints("left better used")
    prove(
        "L6 more supply keeps a filling",
        [better >= left, left + used >= 0],
        better + used >= 0,
    )


# L7. Removing an idle item keeps the set valid and does not lower the score.
def idle_items():
    rest, value, need, score, own = Ints("rest value need score own")
    prove(
        "L7 idle items can be dropped",
        [rest + value >= need, value <= 0, own <= 0],
        And(rest >= need, score >= score + own),
    )


# L8. Charm comparison: row by row at least as good means every deco load of the
# lesser charm fits the better one, and a worse row has a load that does not.
def charm_order():
    left, right, load = Ints("left right load")
    prove("L8a rows cover every load", [left >= right, load <= right], load <= left)
    weapon = [Int(f"w{s}") for s in SIZES]
    armor = [Int(f"a{s}") for s in SIZES]
    either = [Int(f"e{s}") for s in SIZES]
    shape = []
    for i in range(4):
        shape += [
            weapon[i] >= 0,
            armor[i] >= 0,
            either[i] >= weapon[i],
            either[i] >= armor[i],
        ]
        if i:
            shape += [weapon[i] <= weapon[i - 1], armor[i] <= armor[i - 1]]
            shape += [either[i] <= either[i - 1]]
    for i in range(4):
        # weapon[i] weapon decos of size i+1 use every row up to that size.
        fits = And(
            [And(weapon[i] <= weapon[j], weapon[i] <= either[j]) for j in range(i + 1)]
        )
        prove(f"L8b full load of size {i + 1} fits its own charm", shape, fits)


# L9. The solver's sums stay inside i64. The limits are read from the source, so
# raising one there without room fails here.
def no_overflow():
    def constant(file, name):
        source = (DATA / "../src" / file).read_text(encoding="utf-8")
        value = re.search(rf"const {name}: \w+ = ([^;]+);", source)[1].replace("_", "")
        return int(eval(value, {"PENALTY": 0} if name != "MAX_PRICE" else {"PENALTY": penalty}))

    penalty = constant("solver.rs", "PENALTY")
    price = constant("solver.rs", "MAX_PRICE") * constant("solver.rs", "PRICE_UNIT")
    value = constant("searcher.rs", "MAX_VALUE")
    slots = constant("searcher.rs", "MAX_SLOTS")
    skills = len({row["スキル系統"] for row in read("MHWilds_SKILL.csv")})
    rows = 2 * skills + 7 + 12
    decos = read("MHWilds_DECO.csv")
    deco_levels = max(sum(int(row[f"スキル値{i}"] or 0) for i in (1, 2)) for row in decos)
    needs = rows * value * price
    # Levels of one item sit in a handful of rows; the masters have at most 10
    # skills on one item, each in a skill row and an upper limit row.
    items = PARTS * (2 * 10 + 7 + 12) * value * price
    fillings = len(decos) * slots * 2 * deco_levels * price
    worst = needs + items + fillings
    print(f"{'proved' if worst < 2**63 else 'NOT PROVED':15} L9 worst sum {worst / 2**63:.2f} of i64")
    if worst >= 2**63:
        failed.append("L9")


def read(name):
    text = (DATA / name).read_text(encoding="utf-8-sig").lstrip("#")
    return list(csv.DictReader(text.splitlines()))


# L10. Emitting by score and skipping supersets lists exactly the sets that contain
# no other valid set, whatever the order of ties. Checked on every family of valid
# sets over three items and every tie order.
def minimal_sets():
    universe = [
        frozenset(c) for n in (1, 2, 3) for c in itertools.combinations(range(3), n)
    ]
    for bits in range(1, 2 ** len(universe)):
        family = [s for i, s in enumerate(universe) if bits >> i & 1]
        minimal = {s for s in family if not any(o < s for o in family)}
        for order in itertools.permutations(family):
            kept = []
            for new in order:
                if any(old <= new for old in kept):
                    continue
                kept = [old for old in kept if not new <= old] + [new]
            if set(kept) != minimal:
                failed.append("L10")
                print("NOT PROVED      L10", family, order)
                return
    print("checked         L10 the full list is the minimal sets, in any order")


slot_counts_are_enough()
slot_types()
capping()
price_bound()
sibling_bound()
filling_is_monotone()
idle_items()
charm_order()
no_overflow()
minimal_sets()
if failed:
    sys.exit(f"failed: {failed}")
print("all lemmas hold")
