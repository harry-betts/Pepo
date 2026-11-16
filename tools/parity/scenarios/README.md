# Scenario plug-ins for `redstone_world`

Every `*.py` file in this directory is loaded by `tools/parity/harnesses/redstone_world.py` and must define

```python
def register(add, ctx):
    """add(name, build, ticks) registers one instance (same contract as the scenarios in redstone_world.py).
    ctx has: Y0 (floor level, 200), walls(ox) (glass ring helper), os, json."""
```

`build(ox)` returns a list of commands (absolute coordinates built from `ox`; `"tick N"` entries advance the instance's
own clock). Put each agent's/area's scenario families in their own file (`portals.py`, `buttons.py`, ...): this avoids
merge conflicts in `redstone_world.py`. Run just your scenarios with `REDSTONE_ONLY=<name prefix>`; limit parallelism of
your local runs with `REDSTONE_SHARDS=2`. Full-corpus runs take a machine-wide lock (`/tmp/parity-full.lock`).

## Cooking / jukebox corpora (ITEM-09, BLOCK-14)
`furnace.py` (`fz_*`, 1,734 instances: every `cooking_fuel` item from the jar via `oracle/CookingFuelOracle.java`, every
smelting/blasting/smoking/campfire recipe at tick T-1/T/T+1, cool-down, output stacking, hopper/dropper rules, comparators,
campfire slots, furnace-break XP orbs) and `jukebox.py` (`jb_*`, every `jukebox_song` around length and length+20 ticks, NBT
load, edits, hopper/dropper). The harness compares the *complete* saved tag of furnace-likes, campfires and jukeboxes
(`FULL_BE` in `redstone_world.py`, typed NBT via `anvil.canon`). Item entities and XP orbs are turned into `gold_block`
marks with `execute if entity ... run setblock`. Run a family with `REDSTONE_ONLY=fz_stack REDSTONE_SHARDS=1`; more than
~500 instances in one shard times out on forceload, so split by prefix.
Current plug-ins: `portals.py` (BLOCK-13), `triggers.py`, `fluids2.py` (BLOCK-06 fluids: `REDSTONE_ONLY=fluidx_`; keep one run under 400 instances
(prefixes such as `fluidx_slope,fluidx_level`) or it waits for the machine-wide lock).

## Command execution corpus (`commands.py`, `cmdx_*`)
Compares the result code, success flag and saved world effects of simple deterministic commands (`setblock`, `fill`, `clone`, `execute`, `scoreboard`, `data`, `item replace`, `team`, `bossbar`, `gamerule` queries, `tag`, `kill`, `summon`, `tp`, `worldborder`). The last command of every instance runs as `execute store success score #s<ox> cmdx store result score #r<ox> cmdx run <cmd>`; the scores are drawn as marker blocks (success at (ox, Y0+5, 11), ten decimal digits of the result at (ox+digit, Y0+position, 12)) so the block diff compares them. `case(name, setup, command, ticks, digits)` is the helper (`digits=0` compares the success flag only, for commands whose result is global state such as `objectives add`). Run groups of at most ~400 instances: `REDSTONE_ONLY=cmdx_fill REDSTONE_SHARDS=2 python3 tools/parity/parity.py redstone_world` (`PARITY_CMD_TRACE=1` makes the probe print every command, useful to find a hang). Open parity gaps are named `cmdx_open_*` and only run with `CMDX_OPEN=1` (KNOWN_ISSUES 29). Command feedback text is not compared.

