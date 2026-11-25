"""Brigadier command tree structure (node kind, executable, redirect, children) of every vanilla command vs Pumpkin's default dispatcher."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "command_tree"
AREA = "pumpkin-core command/commands (default_dispatcher tree)"
ORACLE = "CommandTreeOracle"
PROBE = "command_tree"


# Documented differences (DEVIATIONS.md): every other node must be identical.
PUMPKIN_ONLY_ROOTS = {"plugin", "plugins", "pumpkin", "raid", "tps"}
MINECART = "max_minecart_speed"
DOCUMENTED = {
    "/": "D15: root children differ only by the Pumpkin-only commands plugin, plugins, pumpkin, raid, tps",
    "/gamerule": "D32: `max_minecart_speed` is only registered with the minecart_improvements feature (the oracle enables every flag, a vanilla server does not)",
    "/gamerule/*max_minecart_speed*": "D32: same rule, its two path forms",
    "/test...": "D5: `/test` subcommands other than run and stop are not registered (GameTest machinery)",
}


def documented(path, vanilla, pumpkin):
    """-> reason when the mismatch is exactly a documented one, else None."""
    if path == "/" and vanilla.startswith("root|") and pumpkin.startswith("root|"):
        v, p = vanilla.split("|")[3].split(","), pumpkin.split("|")[3].split(",")
        return DOCUMENTED["/"] if [x for x in p if x not in PUMPKIN_ONLY_ROOTS] == v and vanilla.split("|")[:3] == pumpkin.split("|")[:3] else None
    if path == "/gamerule":
        v, p = vanilla.split("|")[3].split(","), pumpkin.split("|")[3].split(",")
        return DOCUMENTED["/gamerule"] if [x for x in v if MINECART not in x] == p else None
    if path.startswith("/gamerule/") and MINECART in path:
        return DOCUMENTED["/gamerule/*max_minecart_speed*"] if pumpkin == "<missing>" else None
    if path == "/test" or path.startswith("/test/"):
        return DOCUMENTED["/test..."]
    return None


def corpus():
    paths = command_paths(lab, fresh=False)
    yield "node /"
    for path in paths:
        yield f"node {path}"


def command_paths(lab, fresh):
    path = lab.LOCAL / "corpus" / "command_tree_list.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("list\n")
    return lab.run_oracle(ORACLE, path, cache=not fresh).strip().split(";")


def run(lab, fresh, show):
    paths = command_paths(lab, fresh)
    lines = ["node /", *(f"node {path}" for path in paths)]
    path = lab.LOCAL / "corpus" / "command_tree.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n")

    vanilla = lab.run_oracle(ORACLE, path, cache=not fresh)
    pumpkin = lab.run_probe(PROBE, path)
    cases, bad_all = lab.diff(vanilla, pumpkin, lines)
    bad, doc = [], {}
    for b in bad_all:
        why = documented(b[1][len("node "):], b[2], b[3])
        if why:
            doc[why] = doc.get(why, 0) + 1
        else:
            bad.append(b)
    for why, n in doc.items():
        print(f"  documented x{n}: {why}")
    print(f"[{NAME}] {cases} cases, {len(bad)} mismatches")
    for i, case, expected, actual in bad[:show]:
        print(f"  case {i}: {case}\n    vanilla: {expected}\n    pumpkin: {actual}")
    if len(bad) > show:
        print(f"  ... {len(bad) - show} more")
    return {"cases": cases, "mismatches": len(bad), "area": AREA}
