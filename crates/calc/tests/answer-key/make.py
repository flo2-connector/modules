"""Makes the answer key: what flo2-calc answers to a list of calculations.

calc and flo2-calc (https://github.com/flo2-connector/flo2-calc) must give the same answer wherever calc gives one.
This script asks flo2-calc, and `tests/same_answers.rs` holds calc to what it said. The calculations are every one that
flo2-calc's own tests read, and as many made at random as are asked for.

    python make.py collect <flo2-calc's folder> graphs.json     # runs its tests and keeps every graph they read
    python make.py answer graphs.json <how many at random> <seed> answers.json

It needs flo2-calc and pytest installed. The last run took flo2-calc 0.15.0.
"""

import json
import random
import subprocess
import sys

OURS = set(
    "add sub mul div neg abs pow min max convert ceil floor round and or not nand nor xor eq ne lt le gt ge magnitude "
    "with_unit count_true k_of_n to_number choose factorial mod divides gcd".split()
)
LONGEST = 6000  # characters of one entry: a longer one is left out of the key


def collect(folder, out):
    """Runs flo2-calc's tests with its reader of graphs watched."""
    plugin = f"""
import atexit, copy, json
import flo2_calc.evaluator as E
seen = {{}}
read = E.read_graph
def watched(graph, *args, **kwargs):
    try:
        text = json.dumps(graph, sort_keys=True, allow_nan=False)
        if json.loads(text) == graph and len(text) < {LONGEST}:
            seen.setdefault(text, copy.deepcopy(graph))
    except (TypeError, ValueError):
        pass
    return read(graph, *args, **kwargs)
E.read_graph = watched
atexit.register(lambda: json.dump(list(seen.values()), open({out!r}, "w")))
"""
    with open(f"{folder}/watch_graphs.py", "w") as f:
        f.write(plugin)
    subprocess.run([sys.executable, "-m", "pytest", "-q", "-p", "watch_graphs", "tests"], cwd=folder,
                   env={"PYTHONPATH": folder, "PATH": "/usr/bin:/bin"})


# ------------------------------------------------------------------------------------------------------- at random

KINDS = [
    ["mm", "m", "in", "ft", "um", "mil", "furlong"], ["mm^2", "acre", "ha", "ft^2"], ["L", "gal_us", "m^3", "mL"],
    ["kg", "g", "lb", "ozt", "grain"], ["s", "h", "min", "ms", "week"], ["m/s", "ft/min", "km/h"], ["N", "lbf", "kN", "kg*m/s^2"],
    ["Pa", "psi", "bar", "N/mm^2"], ["J", "Wh", "Btu", "N*m", "kWh"], ["W", "kW", "Btu/h", "ton_refrigeration", "V*A"],
    ["V", "mV"], ["A", "mA"], ["mAh", "coulomb"], ["ohm", "kohm", "V/A"], ["K", "degC", "degF", "delta_degC", "delta_K", "delta_degF"],
    ["W/K", "W/degC"], ["%", ""], ["", "", ""], ["USD", "USD/h"], ["EUR"], ["deg", "arcmin"], ["rad"], ["Hz", "1/s", "kHz"],
    ["uF", "farad"], ["mm/m", "um^2/m"], ["g/cm^3", "kg/m^3"],
]
NUMBERS = ["0", "1", "-1", "2", "3", "7", "-4", "10", "100", "0.1", "0.25", "-2.5", "1.4", "1/3", "-22/7", "450", "13", "1e-9", "6.02e23",
           "1602.176634", "0.333", "99.5", "12345678901234567890", "3.14159265358979", "-0.5", "5/8", "1e30"]


def number(rng):
    if rng.random() < 0.6:
        return rng.choice(NUMBERS)
    return f"{rng.choice(['', '-'])}{rng.randrange(0, 10 ** rng.randrange(1, 9))}{rng.choice(['', '', f'.{rng.randrange(0, 9999)}', f'e{rng.randrange(-12, 12)}'])}"


def at_random(rng):
    kinds = rng.sample(KINDS, rng.choice([1, 1, 2, 2, 3]))
    nodes, truths, numbers = [], [], []
    for i in range(rng.randrange(2, 6)):
        unit = rng.choice(rng.choice(kinds))
        node = {"id": f"in_{i}", "value": f"{number(rng)} {unit}".strip()}
        if rng.random() < 0.3:
            node["source"] = "at random"
        nodes.append(node)
        numbers.append(node["id"])
    if rng.random() < 0.3:
        nodes.append({"id": "yes", "value": rng.choice(["true", "false"])})
        truths.append("yes")
    for i in range(rng.randrange(1, 9)):
        op = rng.choice(sorted(OURS) + ["add", "sub", "mul", "div", "mul", "div", "convert", "pow", "round", "min", "max"] * 2)
        logic = op in ("and", "or", "not", "nand", "nor", "xor", "count_true", "to_number")
        pool = truths if logic and truths else numbers
        if rng.random() < 0.04:
            pool = numbers + truths
        few = {"neg": 1, "abs": 1, "convert": 1, "ceil": 1, "floor": 1, "round": 1, "not": 1, "magnitude": 1, "with_unit": 1, "to_number": 1,
               "factorial": 1}.get(op)
        many = few or (rng.randrange(2, 5) if op in ("add", "mul", "min", "max", "and", "or", "nand", "nor", "xor", "gcd", "k_of_n", "count_true") else 2)
        node = {"id": f"x{i}", "op": op, "args": [rng.choice(pool) for _ in range(many)]}
        if op in ("pow", "choose", "factorial", "k_of_n", "mod", "divides", "gcd") and rng.random() < 0.85:
            for j in range(many):
                if op == "pow" and j == 0 or op == "k_of_n" and j > 0:
                    if op == "k_of_n" and truths:
                        node["args"][j] = rng.choice(truths)
                    continue
                small = {"id": f"whole_{i}_{j}", "value": str(rng.randrange(-3 if op in ("pow", "mod", "gcd", "divides") else 0, 12))}
                nodes.append(small)
                node["args"][j] = small["id"]
        if op in ("convert", "magnitude", "with_unit"):
            node["unit"] = rng.choice(rng.choice(kinds)) or "mm"
        if op == "with_unit":
            node["source"] = "at random"
        if op in ("ceil", "floor", "round") and rng.random() < 0.7:
            node["places"] = rng.randrange(-3, 6)
        if op == "round" and rng.random() < 0.6:
            node["mode"] = rng.choice(["half_even", "half_away_from_zero", "half_toward_zero", "half_up", "half_down"])
        nodes.append(node)
        (truths if op in ("and", "or", "not", "nand", "nor", "xor", "eq", "ne", "lt", "le", "gt", "ge", "divides", "k_of_n") else numbers).append(node["id"])
    graph = {"nodes": nodes}
    if rng.random() < 0.3:
        graph["result"] = rng.choice(nodes)["id"]
    elif rng.random() < 0.2:
        graph["result"] = [n["id"] for n in rng.sample(nodes, 2)]
    return graph


# --------------------------------------------------------------------------------------------------------- answers


def answer(graph):
    from flo2_calc import evaluator as E
    from flo2_calc.errors import CallError

    entry = {"graph": graph}
    nodes = graph.get("nodes") if isinstance(graph, dict) else None
    ops = {n.get("op") for n in nodes if isinstance(n, dict)} if isinstance(nodes, list) else set()
    try:
        read = E.read_graph(graph)
    except CallError as e:
        known = {o for o in ops if isinstance(o, str)} - {None}
        return {**entry, "malformed": e.path, "ours": known <= OURS}
    if not ops - {None} <= OURS:
        return {**entry, "not_here": True}
    ev = E.evaluate(read)
    values = E.values_json(ev)
    if any("rounded" in v or "array" in v or "float64" in v or "detail" in v for v in values):
        return {**entry, "not_here": True}
    shown = E.shown_back(ev, values)
    entry["values"], entry["formula"], entry["working"] = values, shown.formula, shown.working
    if ev.ok:
        entry.update(E.results_json(ev, values))
    else:
        entry["refused"] = {k: ev.refusal.get(k) for k in ("node", "kind", "units")}
    return entry


def main():
    if sys.argv[1] == "collect":
        return collect(*sys.argv[2:4])
    graphs, count, seed, out = sys.argv[2:6]
    rng = random.Random(int(seed))
    asked = json.load(open(graphs)) + [at_random(rng) for _ in range(int(count))]
    lines, left_out, not_here = [], 0, set()
    for graph in asked:
        entry = answer(graph)
        if "not_here" in entry:  # one for each set of operators says it
            ops = frozenset(n.get("op") for n in graph["nodes"])
            if not ops <= OURS | {None} and ops in not_here:
                continue
            not_here.add(ops)
        line = json.dumps(entry, ensure_ascii=False, separators=(",", ":"))
        if len(line) > LONGEST:
            left_out += 1
        else:
            lines.append(line)
    with open(out, "w") as f:
        f.write("[\n" + ",\n".join(lines) + "\n]\n")
    print(len(lines), "answers;", left_out, "too long and left out")


if __name__ == "__main__":
    main()
