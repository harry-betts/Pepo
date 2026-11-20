"""Shared helpers of the Pass B (L2) live harnesses `l2_conn`, `l2_prog_stru_biom`, `l2_effx_blks_itms`.

Written without being run (the coordinator debugs). Not a harness: no NAME/AREA/run, so `parity.py` never lists it.

* `RawBot`: a `live_conn.ConnBot` that also logs, as synthetic events, the raw payload (hex) of selected packets.
  `raw={"set_title_text": 0, "boss_event": 16}` logs `raw:<name>` events of the play packets with the first `skip`
  bytes dropped (16 = a random uuid prefix, entity ids and similar run specific leaders); `cfg=("registry_data", ...)`
  logs `cfg:<name>` events {len, sha1} of configuration packets. Watch them with
  `S.watch(bot, None, events=("raw:set_title_text",))`. Exact bytes are the strictest comparison available: the two
  servers must serialize the packet identically (field order, varint widths, component encoding).
* `rejoin(T, h, cls=..., **kw)`: the live_conn re-login idiom with a chosen bot class (the packets of the re-login, and
  everything after it, are logged by the new class). Do this early (tick 1-3) in a scenario that needs raw events.
* `refused_login(T, h, name)`: try to log in as `name`; a refusal (login_disconnect) becomes a `login_refused` event
  on `h`'s log with the flattened disconnect text, a success a `login_ok` event and the extra bot is closed again.
* small scenario helpers: `bn`, `give`, `U`, `probe`, `store`.
"""
import ast
import hashlib
import json
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "bot"))
sys.path.insert(0, str(HERE / "harnesses"))
import live_lib as L  # noqa: E402,F401
import live_conn  # noqa: E402
from live_conn import ConnBot, tolerant, _wait_gone  # noqa: E402,F401
from proto import CB_NAME, Buf, W  # noqa: E402,F401


class RawBot(ConnBot):
    def __init__(self, name, raw=None, cfg=()):
        super().__init__(name)
        self.raw = dict(raw or {})
        self.cfg = set(cfg)

    def _handle(self, pid, payload):
        st = self.state
        name = CB_NAME[st].get(pid, f"#{pid}")
        if st == "play" and name in self.raw:
            self._syn("raw:" + name, {"hex": payload[self.raw[name]:].hex()})
        elif st == "config" and name in self.cfg:
            self._syn("cfg:" + name, {"len": len(payload), "sha1": hashlib.sha1(payload).hexdigest()[:16]})
        super()._handle(pid, payload)


def rejoin(T, h, cls=RawBot, close_old=True, **kw):
    """Re-login `h` (same name) with a `cls(name, **kw)` bot; see `live_conn.rejoin`."""
    run, d = T.run, T.run.d
    old = run.bots[h.label]
    if close_old:
        old.close()
        _wait_gone(d, h.label)
    nb = cls(h.label, **kw)
    nb.log = old.log
    nb.mark(T.tick)
    th = threading.Thread(target=lambda: nb.connect("127.0.0.1", d.port, timeout=120), daemon=True)
    th.start()
    for _ in range(400):
        if nb.ready.is_set():
            break
        d.step(1)
        time.sleep(0.05)
    th.join(30)
    if not nb.ready.is_set() or nb.closed:
        raise RuntimeError(f"{d.side}: re-login of {h.label} failed: {nb.closed}")
    run.bots[h.label] = nb
    for _ in range(100):
        if nb.join_done:
            break
        d.step(1)
        time.sleep(0.05)
    time.sleep(0.3)
    d.settle_bot(nb)
    return nb


def run_blocking(T, fn, steps=120):
    """Run `fn()` (blocking network I/O against the server under test) in a thread while the server is stepped, so a
    Pumpkin run (ticks driven by the harness) answers too. Returns ("ok", value) or ("err", repr)."""
    d = T.run.d
    box = {}

    def go():
        try:
            box["v"] = fn()
        except Exception as e:  # noqa: BLE001
            box["e"] = repr(e)
    th = threading.Thread(target=go, daemon=True)
    th.start()
    for _ in range(steps):
        if not th.is_alive():
            break
        d.step(1)
        time.sleep(0.05)
    th.join(5)
    return ("ok", box["v"]) if "v" in box else ("err", box.get("e", "timeout"))


def flat_text(c):
    """Flatten a JSON text component (string / dict / list) to its translation keys and literal text."""
    if isinstance(c, str):
        return c
    if isinstance(c, list):
        return "".join(flat_text(x) for x in c)
    if isinstance(c, dict):
        out = c.get("translate") or c.get("text") or ""
        if "with" in c:
            out += "(" + ",".join(flat_text(x) for x in c["with"]) + ")"
        if "extra" in c:
            out += "".join(flat_text(x) for x in c["extra"])
        return out
    return str(c)


def refused_login(T, h, name):
    """Connect a fresh bot called `name` to the server being driven. Logs `login_refused {text}` / `login_ok {}` on h."""
    d = T.run.d
    old = T.run.bots[h.label]
    nb = ConnBot(name)
    box = {}

    def go():
        try:
            nb.connect("127.0.0.1", d.port, timeout=60)
            box["ok"] = True
        except Exception as e:  # noqa: BLE001
            box["err"] = str(e)
    th = threading.Thread(target=go, daemon=True)
    th.start()
    for _ in range(120):
        if not th.is_alive():
            break
        d.step(1)
        time.sleep(0.05)
    th.join(5)
    if box.get("ok"):
        old.log.append((old.markv, "login_ok", {"name": name}, 0))
        nb.close()
        _wait_gone(d, name)
        return
    err = box.get("err", "no answer")
    text = err
    if "login refused: " in err:
        try:
            raw = ast.literal_eval(err.split("login refused: ", 1)[1])
            text = flat_text(json.loads(Buf(raw).string()))
        except Exception:  # noqa: BLE001 - keep the raw text, a form difference shows up as a mismatch
            text = err[-160:]
    old.log.append((old.markv, "login_refused", {"text": text}, 0))


# ------------------------------------------------------------------------------------------------ scenario helpers
def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bn(S, bot), slot, item), tick=tick)


def U(h):
    return L.hyphen(h.uuid)


PNOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"


def probe(S, n=0, x=-6.5, z=6.5):
    """A NoAI zombie whose AbsorptionAmount receives numeric command results (see `store`)."""
    return S.summon("zombie", x + n, 0, z, PNOAI, label=f"lp{n}_{S.idx}")


def store(S, p, tick, expr, how="result", prefix=""):
    """`execute store <how> entity <p> AbsorptionAmount float 1 <expr>`; the probe's final value is compared."""
    S.cmd(f"{prefix}execute store {how} entity {U(p)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final")


def floor(S, half=30, z0=-8, z1=20):
    S.extent = (-32, -32, 32, 32)
    S.fill(-half, -1, z0, half, -1, z1, "stone")
