# Vanilla comparison tests

These tests run the same thing on a real vanilla server and on Pepo, then compare the results. If they don't match, something is wrong (usually in Pepo, sometimes in the test).

## What you need

- Python 3
- Java 25 or newer
- The vanilla 26.4.1 jar and its libraries, laid out the way the Minecraft launcher does it. The tests look in `~/.cache/pumpkin-mc` first and then in `~/.minecraft`. The easy way: open 26.4.1 in the launcher once, and `~/.minecraft/versions/26.4.1/26.4.1.jar` will be there. If yours is somewhere else, set `PUMPKIN_MC_DIR` to the folder or `PUMPKIN_MC_JAR` to the jar.

## Running

```bash
python3 tools/parity/parity.py --list             # list the tests
python3 tools/parity/parity.py anvil              # run one
python3 tools/parity/parity.py --all              # run everything (takes hours)
```

The first run builds Pepo and starts a vanilla server, so it's slow. Vanilla results are cached after that. Use `--fresh` to ignore the cache.

## Layout

- `parity.py` – runs the tests
- `harnesses/` – one file per test
- `scenarios/` – extra scenarios used by the redstone and world tests
- `oracle/` – small Java programs that call vanilla code directly
- `bot/` – a headless player used by the live tests

Some differences from vanilla are on purpose (speed, memory, or vanilla itself being random). Tests mark those as known instead of failing.
