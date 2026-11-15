"""Brigadier completion suggestions (replacement range, count, order, texts) at the end of a line: vanilla
`CommandDispatcher.getCompletionSuggestions` (all-permission source, same CommandBuildContext as command_parse) vs
Pumpkin `suggest_with_range`. The corpus is derived from the command_parse corpus: every line is cut at each token
boundary (empty last token after a space), plus the first one and two characters of every token (partial last token),
plus the full line. Registries that suggest thousands of ids are compared by count + digest + first 12 texts.
CS_LIMIT=<n> keeps only the first n corpus lines (smoke slice)."""
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import command_parse  # noqa: E402

NAME = "command_suggest"
AREA = "pumpkin-command suggestions: range, order and texts (default dispatcher, console-like source)"
ORACLE = "CommandSuggestOracle"
PROBE = "command_suggest"

# Documented exclusion set (same unregistered commands as command_parse); see DEVIATIONS.md.
EXCLUSION_NOTE = command_parse.EXCLUSION_NOTE


UNAVAILABLE_NOTE = ("suggestion providers that read ServerLevel/registry access/advancements/functions/loot tables of a running server; "
                    "the oracle source has a stub server with an empty player list, scoreboard and boss bars only")


def oracle_unavailable(vanilla_line):
    return vanilla_line.startswith("<throw")


def excluded(case):
    return command_parse.excluded(case)


def corpus(fresh=False):
    seen, out = set(), []

    def add(s):
        if s not in seen:
            seen.add(s)
            out.append(s)

    for line in command_parse.corpus(fresh):
        if not line.strip() or len(line) > 160 or "\n" in line:
            continue
        add(line)
        i = 0
        while True:
            j = line.find(" ", i)
            if j < 0:
                break
            add(line[: j + 1])
            nxt = line.find(" ", j + 1)
            tok = line[j + 1 : nxt if nxt >= 0 else len(line)]
            for k in (1, 2):
                if len(tok) > k:
                    add(line[: j + 1] + tok[:k])
            i = j + 1
        first = line.split(" ")[0]
        for k in (1, 2):
            if len(first) > k:
                add(first[:k])
    add("")
    add("/")
    lim = int(os.environ.get("CS_LIMIT", "0"))
    return out[:lim] if lim else out
