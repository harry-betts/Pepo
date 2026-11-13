"""Brigadier command tree structure (node kind, executable, redirect, children) of every vanilla command vs Pumpkin's default dispatcher."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "command_tree"
AREA = "pumpkin-core command/commands (default_dispatcher tree)"
ORACLE = "CommandTreeOracle"
PROBE = "command_tree"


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
    cases, bad = lab.diff(vanilla, pumpkin, lines)
    print(f"[{NAME}] {cases} cases, {len(bad)} mismatches")
    for i, case, expected, actual in bad[:show]:
        print(f"  case {i}: {case}\n    vanilla: {expected}\n    pumpkin: {actual}")
    if len(bad) > show:
        print(f"  ... {len(bad) - show} more")
    return {"cases": cases, "mismatches": len(bad), "area": AREA}
