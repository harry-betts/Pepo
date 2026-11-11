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
    p = lab.LOCAL / "corpus" / "command_tree_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    yield "node /"
    for path in lab.run_oracle(ORACLE, p).strip().split(";"):
        yield f"node {path}"
