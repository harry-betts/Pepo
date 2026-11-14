"""Built-in game-rule IDs, value types, and defaults versus vanilla 26.3."""
import subprocess
import sys

NAME = "game_rules_data"
AREA = "pumpkin-data game rule identifiers/types/default values"
ORACLE = "GameRulesOracle"


def run(lab, fresh, show):
    corpus = lab.LOCAL / "corpus" / "game_rules_data.txt"
    corpus.parent.mkdir(parents=True, exist_ok=True)
    corpus.write_text("list\n")
    vanilla = lab.run_oracle(ORACLE, corpus, cache=not fresh).splitlines()
    result = subprocess.run([str(lab.probe_binary()), "game_rules", str(corpus)], capture_output=True, text=True)
    if result.returncode:
        sys.exit(result.stderr[-2000:])
    pumpkin = result.stdout.splitlines()
    want, have = set(vanilla), set(pumpkin)
    bad = sorted(want ^ have)
    for row in bad[:show]:
        print(f"  {'vanilla only' if row in want else 'pumpkin only'}: {row}")
    return {"cases": len(want | have), "mismatches": len(bad)}
