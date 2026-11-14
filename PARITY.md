# Pumpkin ⇄ vanilla parity programme

Goal: a Minecraft Java server (26.3) that behaves **identically to vanilla** while being much faster and
lighter. Vanilla is the specification; where Pumpkin and vanilla disagree, Pumpkin is wrong unless the
difference is listed in `docs/parity/DEVIATIONS.md` as deliberate.

We prove parity with **differential harnesses**: the same inputs go through real vanilla code (the
unobfuscated server jar, called from small Java programs) and through Pumpkin, and the outputs are diffed
bit for bit. A harness failing is a bug in Pumpkin (or in the harness; check both).

**Agents: start with `docs/parity/HANDOFF.md` (always current), then:**
1. `docs/parity/METHODS.md` – how every kind of area is measured, definition of done, enabler tooling
2. `docs/parity/HOWTO.md`   – set-up, running harnesses, writing a new one (10 min read)
3. `docs/parity/STATUS.md`  – area-by-area table: what has a harness, what passes, what is untested
4. `docs/parity/BACKLOG.md` – prioritised list of what to do next (pick from the top)
5. `docs/parity/LOG.md`     – chronological log of everything done; append an entry when you finish work
6. `docs/parity/KNOWN_ISSUES.md` and `DEVIATIONS.md` – open divergences / deliberate differences

Quick start:
```sh
python3 tools/parity/parity.py --list
python3 tools/parity/parity.py random_sources      # one harness
python3 tools/parity/parity.py --all               # everything
```
