# Vanilla comparison tests

These tests run the same thing on a real vanilla server and on Pepo, then compare the results. If they don't match, something is wrong (usually in Pepo, sometimes in the test).

## What you need

- Python 3
- Java 21 or newer
- The vanilla 26.3 client jar, which the Minecraft launcher puts in `~/.minecraft/versions/26.3/26.3.jar`. Open 26.3 in the launcher once and it'll be there. If it's somewhere else, set `PUMPKIN_MC_JAR` to its path.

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
