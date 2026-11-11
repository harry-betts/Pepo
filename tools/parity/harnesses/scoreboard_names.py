"""Scoreboard objective display auto-update vs vanilla ScoreAccess.set."""
import random

NAME = "scoreboard_names"
AREA = "pumpkin-core world scoreboard score value/display auto-update"
ORACLE = "ScoreboardOracle"
PROBE = "scoreboard_names"


def corpus():
    focused = [
        "holder Alice auto true read - holder Bob read - set 0 set 0 display Manual auto false holder Carol set 0 "
        "display - auto true set 0 read - holder - set 0 add 0 read -",
        "auto true holder - set 5 holder Player set 5 holder - set 5 display Fixed holder Other add 0 "
        "auto false holder Third set 5 auto true set 5",
        "holder First set 0 auto true read - set 0 holder Second read - add 0 display Manual set 0 "
        "display - holder - add 1 auto false",
        "auto true holder First set 7 display Manual holder Second read - set 7 auto false holder Third "
        "set 7 auto true holder - set 7 display - add 0",
    ]
    yield from focused

    rng = random.Random(0x53434F52454E414D)
    for case in range(500):
        actions = []
        value = 0
        auto = False
        for step in range(20):
            operation = rng.choices(
                ["auto", "holder", "set", "add", "display", "read"],
                weights=[2, 3, 4, 3, 3, 1],
                k=1,
            )[0]
            if operation == "auto":
                auto = rng.choice([True, False])
                argument = str(auto).lower()
            elif operation == "holder":
                argument = "-" if rng.randrange(4) == 0 else f"Holder_{case}_{step}"
            elif operation == "set":
                argument = str(value if rng.randrange(3) == 0 else rng.choice([-50, -1, 0, 1, 50, rng.randint(-100, 100)]))
                value = int(argument)
            elif operation == "add":
                argument = str(rng.choice([-3, -1, 0, 1, 4]))
                value += int(argument)
            elif operation == "display":
                argument = "-" if rng.randrange(3) == 0 else f"Manual_{case}_{step}"
            else:
                argument = "-"
            actions.extend((operation, argument))
        yield " ".join(actions)
