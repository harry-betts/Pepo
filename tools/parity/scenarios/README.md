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

Current plug-ins: `portals.py` (BLOCK-13), `triggers.py`, `fluids2.py` (BLOCK-06 fluids: `REDSTONE_ONLY=fluidx_`; keep one run under 400 instances
(prefixes such as `fluidx_slope,fluidx_level`) or it waits for the machine-wide lock).
