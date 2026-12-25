"""Live bot/entity trace harness (methods M3 + M4; ENB-03 generalised, ENB-04).

The same scenario runs on a real vanilla 26.3 dedicated server and on Pumpkin (`pumpkin-parity live`, an in-process
server with a real network listener), each driven tick by tick (vanilla `tick freeze` + `tick step 1`, players step too
via the agent's `-Dparity.playerstep`; Pumpkin ticks only on request). Headless bots (`tools/parity/bot`) log in to
both servers and act at scripted ticks. Per tick the harness records
  * NBT fields of entities and players (`data get entity` on vanilla, `EntityBase::write_nbt` on Pumpkin), and
  * the client-visible state each bot folds from its packet stream (entity positions, motion, metadata, own health /
    food, inventory, effects) plus the per-tick events (sounds, entity events, damage events, particles, explosions),
and compares them with per-field tolerances. Scenario API (see METHODS.md "Writing a live scenario"):

    def zombie(S):
        S.rules(difficulty="normal", time=18000)
        bot = S.bot("Bot", 0, 0, 0)
        z = S.summon("zombie", 0, 0, 4, "PersistenceRequired:1b")
        S.record(bot, "Health", "foodLevel")
        S.record(z, "Pos", tol=0.05)
        S.watch(bot, events=("damage_event", "hurt_animation"))
    SCENARIOS = [("zombie", zombie, 200)]
"""
import collections
import hashlib
import inspect
import json
import math
import os
import queue
import re
import shutil
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "bot"))
import etrace_lib as et  # noqa: E402
import importlib.util as _ilu  # noqa: E402


def _tool(name):
    """tools/parity/<name>.py by path (harnesses/anvil.py is a harness and shadows it when the harness directory comes first on sys.path)."""
    spec = _ilu.spec_from_file_location("parity_" + name, Path(__file__).resolve().parent / f"{name}.py")
    m = _ilu.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


nbt = _tool("nbt")
anvil = _tool("anvil")
import vanilla_world  # noqa: E402
from client import Bot  # noqa: E402
from proto import W, hyphen, offline_uuid  # noqa: E402

Y0 = 200
SEED = 12345
SPACING = 128          # blocks between scenario origins (x); far beyond follow/tracking ranges
PHASE_ALIGN = 0        # harness switch (`L.PHASE_ALIGN = 80`): both servers step until the game time is a multiple of this before tick 0
WARMUP = 70            # steps after the bots joined (vanilla spawn invulnerability is 60 player ticks)


# ------------------------------------------------------------------------------------------------ field specs
# Vanilla keeps the known recipes in a HashSet keyed by identity-hashed ResourceKeys: the saved order is random per run.
UNORDERED_LISTS = ("recipeBook.recipes", "recipeBook.toBeDisplayed")


# Vanilla `AttributeMap` is a HashMap keyed by identity-hashed holders: `attributes` is saved in random order. Compounds
# of these lists are reordered by their `id` (whole compounds move, nothing is dropped).
UNORDERED_COMPOUND_LISTS = ("attributes", "active_effects", "Gossips")   # Gossips: a HashMap keyed by target UUID


def _sort_compound_lists(flat):
    for base in UNORDERED_COMPOUND_LISTS:
        groups = {}
        for k in list(flat):
            if k.startswith(base + "["):
                i = int(k[len(base) + 1:k.index("]", len(base))])
                groups.setdefault(i, []).append(k)
        if len(groups) < 2:
            continue
        order = sorted(groups, key=lambda i: (str(flat.get(f"{base}[{i}].id")), str(flat.get(f"{base}[{i}].Type")),
                                              [str(flat.get(f"{base}[{i}].Target[{j}]")) for j in range(4)]))
        moved = {}
        for new, old in enumerate(order):
            for k in groups[old]:
                moved[f"{base}[{new}]" + k[len(f"{base}[{old}]"):]] = flat[k]
        for k in [k for ks in groups.values() for k in ks]:
            del flat[k]
        flat.update(moved)
    return flat


def _sort_unordered_lists(flat):
    _sort_compound_lists(flat)
    for base in UNORDERED_LISTS:
        keys = [k for k in flat if k.startswith(base + "[")]
        if keys:
            keys.sort(key=lambda k: int(k[len(base) + 1:-1]))
            vals = sorted(flat[k] for k in keys)
            for k, v in zip(keys, vals):
                flat[k] = v
    return flat


EVENT_WIDTH = int(os.environ.get("PARITY_EVENT_WIDTH", "240"))  # raise it to see whole packets in event diffs

class F:
    """A compared field. mode: "tick" (every tick, |a-b| <= tol), "final" (last tick only), "seq" (sequence of distinct
    values, timing ignored), "shift" (same sequence, each change within `shift` ticks), "random" (recorded, never
    compared: an explicit exclusion that is printed with `reason`). `window=(t0, t1)` limits the ticks compared. `must=True` (probes, see `must_true`): the vanilla value must
    be non-zero at some tick, else it is a mismatch (a probe that is false on BOTH servers would compare equal)."""

    def __init__(self, path, tol=0.0, mode="tick", shift=0, reason="", known="", window=None, must=False):
        self.path, self.tol, self.mode, self.shift, self.reason, self.known = path, tol, mode, shift, reason, known
        self.window, self.must = window, must

    def __repr__(self):
        return f"F({self.path!r}, tol={self.tol}, mode={self.mode})"


def _spec(f, tol, mode, shift, reason, known="", window=None):
    return f if isinstance(f, F) else F(f, tol, mode, shift, reason, known, window)


class Handle:
    def __init__(self, label, uuid, kind, etype=None):
        self.label, self.uuid, self.kind, self.etype = label, uuid, kind, etype

    def __repr__(self):
        return self.label


def must_true(S, handle):
    """Flag the latest record of probe `handle` as "must be true on vanilla" (`F.must`)."""
    for h, f in reversed(S.records):
        if h is handle:
            f.must = True
            return handle
    raise ValueError(f"{S.name}: no record for {handle.label}")


def vacuous(series_v, where):
    """-> mismatch list when a `must` probe never held a non-zero value on vanilla."""
    vals = [v for row in series_v.values() for v in row.values()]
    if any((_num(v) or 0) != 0 for v in vals):
        return []
    last = series_v[max(series_v)] if series_v else {}
    return [f"{where} VACUOUS: the probe is false on vanilla (the scenario does not test what it says): vanilla={str(last)[:80]}"]


# ------------------------------------------------------------------------------------------------ scenario builder
class Scenario:
    def __init__(self, idx, name, ticks):
        self.idx, self.name, self.ticks = idx, name, ticks
        self.ox, self.oz = idx * SPACING + 8, 8
        self.setup = []                       # tick-0 world commands (blocks)
        self.near_events = None               # radius around (ox, oz): block_update/section_blocks_update events beyond it
                                              # (terrain fluid ticks, the arena platform reaching Pumpkin at tick 1) are dropped
        self.spawns = []                      # (tick, handle, command)
        self.cmds = collections.defaultdict(list)
        self.actions = collections.defaultdict(list)
        self.bots = []                        # (handle, x, y, z, yaw, pitch, setup cmds)
        self.stats = {}                       # bot label -> preset statistics (written before the bot joins)
        self.xp_seeds = {}                    # bot label -> preset `XpSeed` (enchantment seed, written to the player file before the bot joins)
        self.records = []                     # (handle, F)
        self.watches = []                     # (bot handle, target handle or None, [F]), events
        self.events = []                      # (bot handle, event names, shift)
        self.gamerules = {}
        self.difficulty = None
        self.time = None
        self.n = 0
        self.idle_after = None                # Pumpkin probe: idle tracker passes after each stepped tick (`PARITY_IDLE_AFTER`, default 1)
        self.extent = (-32, -32, 32, 32)      # force-loaded rectangle around the origin (blocks)
        self.drop_foreign_events = False      # True: events about entities unknown to this scenario ("?<id>": another scenario's mobs/bots that
                                              # Pumpkin broadcasts per chunk column, D46) are not compared
        self.inhabited = None                 # chunk `InhabitedTime` preset (ticks) in every chunk of the extent; needs module.PRESET (see `_prepare_world`)
        self.near_any = False                 # True: every entity a bot sees gets a `<type>#<n>` label (bot teleported far from the origin / into another dimension)

    # coordinates are relative to the scenario origin (ox, Y0, oz)
    def abs(self, x, y, z):
        return self.ox + x, Y0 + y, self.oz + z

    def blk(self, x, y, z):
        """Watch path of the block at a relative position as the bot sees it (block_update/section_blocks_update)."""
        return "block.%d,%d,%d" % self.abs(x, y, z)

    def rules(self, difficulty=None, time=None, **gamerules):
        self.difficulty, self.time = difficulty, time
        self.gamerules.update(gamerules)

    def block(self, x, y, z, state):
        X, Y, Z = self.abs(x, y, z)
        self.setup.append(f"setblock {X} {Y} {Z} {state}")

    def fill(self, x0, y0, z0, x1, y1, z1, state):
        a, b = self.abs(x0, y0, z0), self.abs(x1, y1, z1)
        self.setup.append(f"fill {a[0]} {a[1]} {a[2]} {b[0]} {b[1]} {b[2]} {state}")

    def cmd(self, command, tick=0):
        """Console command; `{x0}`/`{y0}`/`{z0}` = scenario origin, `{bot:<label>}` = that bot's player name."""
        self.cmds[tick].append(command)

    def bot(self, label="Bot", x=0.0, y=0.0, z=0.0, yaw=0.0, pitch=0.0, gamemode="survival", stats=None, xp_seed=None):
        """`stats={"minecraft:custom": {"minecraft:time_since_rest": 80000}}` presets the player's statistics on both
        servers before the bot joins (vanilla `<world>/players/stats/<uuid>.json`, Pumpkin `players/data/<uuid>.dat`).
        `xp_seed=<non-zero int>` presets the enchantment seed (`XpSeed` of `players/data/<uuid>.dat` on both servers;
        not combinable with `stats` on Pumpkin, which keeps its statistics in the same file)."""
        name = f"{label[:12]}{self.idx}"
        h = Handle(name, offline_uuid(name), "bot", "player")
        if stats:
            self.stats[name] = stats
        if xp_seed is not None:
            if stats:
                raise ValueError("xp_seed and stats cannot be combined")
            self.xp_seeds[name] = int(xp_seed)
        self.bots.append((h, x, y, z, yaw, pitch, [f"gamemode {gamemode} {name}"]))
        return h

    def summon(self, etype, x, y, z, nbt="", tick=0, label=None):
        """Summon with a fixed UUID (and therefore without finalizeSpawn's random equipment/attributes)."""
        ints = [0x5000 + self.idx, self.n, 0x1234, 0x5678]
        self.n += 1
        u = "".join(f"{i & 0xffffffff:08x}" for i in ints)
        # labels key the trace rows of every scenario in a server run, so the default one carries the scenario index
        h = Handle(label or f"{etype}{self.n - 1}_{self.idx}", u, "entity", etype)
        X, Y, Z = self.abs(x, y, z)
        tag = "{UUID:[I;" + ",".join(str(i) for i in ints) + "]" + ("," + nbt if nbt else "") + "}"
        self.spawns.append((tick, h, f"summon {etype} {X} {Y} {Z} {tag}"))
        return h

    def select(self, selector, label):
        """Handle for an entity without a fixed UUID (a villager cured from a zombie villager, a split slime, ...):
        `selector` (`{x0}`/`{y0}`/`{z0}` expand, relative to the scenario origin; must match one entity, add `limit=1`)
        is run as `data get entity <selector> <path>` each tick on both servers. Only `record` works on it (no bot view)."""
        return Handle(f"{label}_{self.idx}", None, "selector", selector)

    def at(self, tick, fn):
        """fn(T) runs before tick `tick` is stepped; T.bot(h) is the Bot client, T.eid(h) the entity id on this server,
        T.pos(h) the position the bot last saw, T.cmd(text) a console command."""
        self.actions[tick].append(fn)

    def every(self, t0, t1, fn, step=1):
        for t in range(t0, t1 + 1, step):
            self.at(t, fn)

    def record(self, handle, *fields, tol=0.0, mode="tick", shift=0, reason="", known="", window=None):
        """NBT paths of an entity or bot to compare each tick (`Pos`, `Motion[1]`, `Health`, `foodExhaustionLevel`,
        `active_effects`, `equipment`, ...; a path covers everything below it). `@target` = UUID of the mob's target."""
        for f in fields:
            self.records.append((handle, _spec(f, tol, mode, shift, reason, known, window)))

    def watch(self, bot, target=None, *fields, tol=0.0, mode="tick", shift=0, reason="", events=(), event_shift=0,
              event_ignore=(), known="", window=None, event_self=False, event_known=None):
        """Client-visible state of `target` (default: the bot itself) folded from `bot`'s packets: `pos`, `motion`,
        `yaw`, `head_yaw`, `meta.<DATA_NAME>`, `effects`, `attributes.<id>`, `equipment.<slot>`, `present`, and for the
        bot itself `health`, `food`, `saturation`, `xp`, `held`, `slot.<n>`. `events` names packets compared per tick
        as multisets (sound, sound_entity, entity_event, damage_event, hurt_animation, animate, level_particles,
        explode, take_item_entity, ...), each event may move by `event_shift` ticks; `event_ignore` drops decoded fields
        from the comparison (e.g. `("pitch",)` for sounds whose pitch is a random draw). `event_self=True` keeps only events about the watching bot itself (damage_event `entity` field; for scenarios where every bot is
        only interested in its own events and vanilla does not tell later joiners about earlier bots, debug25). `event_known=(substring, reason)` marks only the event mismatches whose text contains `substring` as known (a random
        draw such as an ambient sound) while the others stay strict. `known="KNOWN_ISSUES #n"` (also on
        `record`) marks an open, documented difference: its mismatches are printed as KNOWN and not counted."""
        if isinstance(target, str):              # an entity the bot saw but the scenario did not summon: "<type>#<n>"
            target = Handle(target, None, "seen")
        self.watches.append((bot, target or bot, [_spec(f, tol, mode, shift, reason, known, window) for f in fields]))
        if events:
            self.events.append((bot, tuple(events), event_shift, known, tuple(event_ignore), event_self, event_known))

    def exclude(self, handle, path, reason):
        self.records.append((handle, F(path, mode="random", reason=reason)))


class TickCtx:
    def __init__(self, run, scen, tick):
        self.run, self.scen, self.tick = run, scen, tick

    def bot(self, h):
        return self.run.bots[h.label]

    def eid(self, h):
        """Entity id on this server: from the bots' add_entity packets, else the aligned id (Pumpkin runs use vanilla's)."""
        if h.kind == "bot":
            return self.run.bots[h.label].entity_id
        e = self.run.eid_of(h.uuid)
        if e is None and h.uuid in self.run.id_plan:
            self.run.notes.append(f"tick {self.tick}: {h.label} not seen by any bot, using aligned id {self.run.id_plan[h.uuid]}")
            e = self.run.id_plan[h.uuid]
        return e

    def pos(self, h):
        """Position of `h` as the scenario's first bot last saw it (bots: their own client position)."""
        if h.kind == "bot":
            return self.run.bots[h.label].pos
        b = self.run.bots[self.scen.bots[0][0].label]
        return tuple(b.entities.get(self.eid(h), (None, None, None)))

    def cmd(self, text):
        self.run.cmd(self.scen.expand(text))


def _expand(scen, text):
    text = text.replace("{x0}", str(scen.ox)).replace("{y0}", str(Y0)).replace("{z0}", str(scen.oz))
    for h, *_ in scen.bots:
        text = text.replace("{bot:" + h.label[:-len(str(scen.idx))] + "}", h.label)
    return text


Scenario.expand = _expand


# ------------------------------------------------------------------------------------------------ preset statistics
_PUMPKIN_STAT_FILE = Path(__file__).resolve().parents[2] / "crates" / "pumpkin-data" / "src" / "generated" / "statistic.rs"


def _snake(camel):
    return "".join(("_" if c.isupper() and i else "") + c.lower() for i, c in enumerate(camel))


def _pumpkin_stat_ids():
    """{"minecraft:custom": {"minecraft:time_since_rest": 4, ...}, ...} and category ids, from Pumpkin's generated
    statistic.rs (`StatisticCategory` / `CustomStatistic` enums, discriminants are the ids stored in the NBT)."""
    import re
    src = _PUMPKIN_STAT_FILE.read_text()

    def enum(name):
        body = re.search(r"pub enum %s \{(.*?)\n\}" % name, src, re.S).group(1)
        return {_snake(m.group(1)): int(m.group(2)) for m in re.finditer(r"(\w+) = (\d+)i32", body)}
    return enum("StatisticCategory"), enum("CustomStatistic")


def _nbt_gzip_stats(stats):
    """Gzip NBT `{Statistics: {"<category id>:<stat id>": Int}}` (Pumpkin `Statistics::read_nbt`; only custom stats)."""
    import gzip
    cats, customs = _pumpkin_stat_ids()

    def name(n):
        b = n.encode()
        return struct.pack(">H", len(b)) + b
    out = b"\x0a" + name("") + b"\x0a" + name("Statistics")
    for cat, vals in stats.items():
        if cat != "minecraft:custom":
            raise ValueError(f"preset stats: only minecraft:custom is supported for Pumpkin, got {cat}")
        for k, v in vals.items():
            out += b"\x03" + name(f"{cats['custom']}:{customs[k.split(':', 1)[-1]]}") + struct.pack(">i", v)
    out += b"\x00\x00"
    return gzip.compress(out)


def _level_data_version(level_dat):
    import gzip
    d = gzip.open(level_dat).read()
    i = d.index(b"\x03\x00\x0bDataVersion") + 14
    return struct.unpack(">i", d[i:i + 4])[0]


# ------------------------------------------------------------------------------------------------ server drivers
class VanillaDriver:
    side = "vanilla"

    def __init__(self, root, packs=None, props=None, files=None):
        packs = packs or {}
        for rel, data in (files or {}).items():     # module.world_files(scens): world files written before the first boot (relative to the world folder)
            f = Path(root) / "world" / rel
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(data)
        for name, files in packs.items():           # module.DATAPACKS = {name: {relative path: text}}, same pack on both sides
            for rel, text in files.items():
                f = Path(root) / "world" / "datapacks" / name / rel
                f.parent.mkdir(parents=True, exist_ok=True)
                f.write_text(text)
        enabled = {"initial-enabled-packs": ",".join(["vanilla"] + [f"file/{n}" for n in packs])} if packs else {}
        self.srv = vanilla_world.Server(
            root, SEED, seeded_random=SEED, extra_jvm=["-Dparity.playerstep=1"],
            jvm_args=[f"-Xmx{os.environ.get('PARITY_XMX', '1536m')}", "-XX:+UseG1GC"],
            extra_props={"pause-when-empty-seconds": "-1", "white-list": "false", "enforce-whitelist": "false",
                         "network-compression-threshold": "-1", "max-players": "50", "view-distance": "4",
                         "simulation-distance": "4", "player-idle-timeout": "0",
                         # a bot that hovers (beyond the arena floor, after a teleport) must not be kicked for "flying" under load (B34)
                         "allow-flight": "true", **enabled, **(props or {})})   # module.SERVER_PROPS: extra server.properties of this harness
        self.root = Path(root)
        self.srv.wait_for("Done (", 300)
        self.port = int(next(l.split("=")[1] for l in (self.root / "server.properties").read_text().splitlines() if l.startswith("server-port=")))

    def preset_stats(self, uuid, stats):
        """Write `<world>/players/stats/<uuid>.json` before the player joins (the counter is read at login)."""
        d = self.root / "world" / "players" / "stats"
        d.mkdir(parents=True, exist_ok=True)
        (d / f"{hyphen(uuid)}.json").write_text(json.dumps(
            {"stats": stats, "DataVersion": _level_data_version(self.root / "world" / "level.dat")}, indent=2))

    def preset_xp_seed(self, uuid, seed):
        """Write `<world>/players/data/<uuid>.dat` (gzip NBT: DataVersion + XpSeed; the position defaults to 0,0,0, the bot is teleported
        after the join) before the player joins."""
        d = self.root / "world" / "players" / "data"
        d.mkdir(parents=True, exist_ok=True)
        nbt.write_gzip(d / f"{hyphen(uuid)}.dat",
                       (10, {"DataVersion": (3, _level_data_version(self.root / "world" / "level.dat")), "XpSeed": (3, seed)}), "")

    def cmd(self, text):
        self.srv.cmd(text)
        return self._gametime()

    def _gametime(self):
        self.srv.cmd("time query gametime")
        return int(self.srv.wait_for("game time is", 60).split("game time is")[1].split()[0])

    def cmds(self, texts):
        for t in texts:
            self.srv.cmd(t)
        self._gametime()

    def step(self, n=1):
        start = self._gametime()
        self.srv.cmd(f"tick step {n}")
        end = time.time() + 120
        while time.time() < end and self._gametime() < start + n:
            time.sleep(0.005)
        # vanilla syncs tracked entities from its idle server-loop passes while the tick is frozen; give one pass
        # time to run so the bots' view of the stepped tick does not flip between runs (oracle jitter)
        time.sleep(0.06)

    def freeze(self):
        self.srv.cmd("tick freeze")
        time.sleep(0.5)

    def query(self, uuid, key):
        """-> flattened dict under `key`, or None. One `data get` per call, replies parsed in order."""
        return self.query_many([(uuid, key)])[0]

    def query_many(self, pairs):
        for u, k in pairs:
            self.srv.cmd(f"data get entity {hyphen(u)} {k}" if k else f"data get entity {hyphen(u)}")
        out = []
        for u, k in pairs:
            while True:
                line = self.srv.q.get(timeout=60)
                if et.ENT_LINE in line:
                    out.append(et.flatten(et.parse_snbt(line.split(et.ENT_LINE, 1)[1].strip()), k or ""))
                    break
                if "No entity was found" in line or "Found no elements matching" in line:
                    out.append(None)
                    break
        return out

    def feedback(self, command):
        """Run a command, return the feedback text lines it printed."""
        self.srv.cmd(command)
        self.srv.cmd("time query gametime")
        lines = []
        while True:
            line = self.srv.q.get(timeout=60)
            if "game time is" in line:
                return lines
            if "[Server thread/INFO]: " in line:
                lines.append(line.split("[Server thread/INFO]: ", 1)[1].rstrip())

    def settle_bot(self, bot):
        bot.sync_stats()

    def settle_bots(self, bots):
        """All bots' REQUEST_STATS round trips at once (each one still proves its earlier packets were handled)."""
        # a disconnected bot never answers: waiting for it would cost 10 s twice per tick for the rest of the run
        bots = [b for b in bots if not getattr(b, "_dead_noted", False)]
        seen = [b.stats_seen for b in bots]
        for b in list(bots):
            try:
                b.send("client_command", W().varint(1).bytes())
            except ConnectionError:
                # kicked: the tick loop's `tick_end` notes it next tick; don't abort the whole corpus here
                i = bots.index(b)
                del bots[i], seen[i]
        end = time.time() + 10
        while time.time() < end and any(b.stats_seen <= n for b, n in zip(bots, seen)):
            time.sleep(0.002)

    def feedback_many(self, commands):
        """Feedback lines of several commands, one gametime round trip after each (replies stay in order)."""
        for c in commands:
            self.srv.cmd(c)
            self.srv.cmd("time query gametime")
        out = []
        for _ in commands:
            lines = []
            while True:
                line = self.srv.q.get(timeout=60)
                if "game time is" in line:
                    break
                if "[Server thread/INFO]: " in line:
                    lines.append(line.split("[Server thread/INFO]: ", 1)[1].rstrip())
            out.append(lines)
        return out

    def close(self):
        self.srv.stop()


class PumpkinDriver:
    side = "pumpkin"

    def __init__(self, root, vanilla_root, probe, packs=None, env=None, reuse=False, files=None):
        root = Path(root)
        self.root = root
        if not reuse:             # reuse=True: boot again on the world folder of an earlier driver (preset fixture, `_prepare_world`)
            shutil.rmtree(root, ignore_errors=True)
            root.mkdir(parents=True)
            for name, pack_files in (packs or {}).items():
                for rel, text in pack_files.items():
                    f = root / "datapacks" / name / rel
                    f.parent.mkdir(parents=True, exist_ok=True)
                    f.write_text(text)
            shutil.copy(vanilla_root / "world" / "level.dat", root / "level.dat")
            shutil.copytree(vanilla_root / "world" / "data", root / "data")
            for rel, data in (files or {}).items():
                f = root / rel
                f.parent.mkdir(parents=True, exist_ok=True)
                f.write_bytes(data)
        # the vanilla world is copied AFTER its run: its saved scoreboard (teams, objectives), maps, boss bars, scheduled
        # events, command storage and raids are the END state of the vanilla run (net07: team `tv` already existed on
        # Pumpkin, so `team add tv` failed and sent nothing; map ids started after vanilla's). Keep only the seed data.
        dd = root / "data" / "minecraft"
        for rel in (() if reuse else ("scoreboard.dat", "custom_boss_events.dat", "scheduled_events.dat", "stopwatches.dat", "raids.dat",
                    "raids_end.dat", "wandering_trader.dat", "random_sequences.dat")):
            (dd / rel).unlink(missing_ok=True)
        if not reuse:
            shutil.rmtree(dd / "maps", ignore_errors=True)
            shutil.rmtree(dd / "command_storage", ignore_errors=True)
            for f in dd.glob("command_storage_*.dat"):
                f.unlink()
        self.port = _free_port()
        env = dict(os.environ, PUMPKIN_PARITY_SEED=str(SEED), **(env or {}))   # module.PUMPKIN_ENV: extra settings read by the live probe
        self.err = open(root.parent / (root.name + ".stderr"), "w")
        self.p = subprocess.Popen([str(probe), "live", str(root), str(self.port)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=self.err, text=True, bufsize=1, env=env, preexec_fn=vanilla_world._die_with_parent)
        self.q = queue.Queue()
        threading.Thread(target=lambda: [self.q.put(l) for l in self.p.stdout], daemon=True).start()
        while True:
            line = self.q.get(timeout=300)
            if line.startswith("\x01READY"):
                break

    def preset_stats(self, uuid, stats):
        """Write `players/data/<uuid>.dat` (gzip NBT with only `Statistics`) before the player joins."""
        d = self.root / "players" / "data"
        d.mkdir(parents=True, exist_ok=True)
        (d / f"{hyphen(uuid)}.dat").write_bytes(_nbt_gzip_stats(stats))

    def preset_xp_seed(self, uuid, seed):
        """Write `players/data/<uuid>.dat` (gzip NBT with only `XpSeed`) before the player joins."""
        d = self.root / "players" / "data"
        d.mkdir(parents=True, exist_ok=True)
        nbt.write_gzip(d / f"{hyphen(uuid)}.dat", (10, {"XpSeed": (3, seed)}), "")

    def op(self, text):
        self.p.stdin.write(text + "\n")
        self.p.stdin.flush()
        out = []
        while True:
            try:
                line = self.q.get(timeout=300)
            except queue.Empty:
                raise RuntimeError(f"pumpkin probe gave no answer to `{text}` in 300 s (alive={self.p.poll() is None}); last output: {out[-8:]}") from None
            if line.startswith("\x01DONE"):
                return out
            out.append(line.rstrip("\n"))

    def cmd(self, text):
        return self.op("cmd " + text)

    def cmds(self, texts):
        for t in texts:
            self.op("cmd " + t)

    def step(self, n=1):
        self.op(f"tick {n}")

    def freeze(self):
        pass

    def query_many(self, pairs):
        want = sorted({u for u, _ in pairs})
        flat = collections.defaultdict(dict)
        for line in self.op("dump q " + " ".join(want)):
            if line.startswith("F\t"):
                _, _, u, p, v = line.split("\t", 4)
                flat[u][p] = v
        out = []
        for u, k in pairs:
            d = flat.get(u)
            if d is None:
                out.append(None)
                continue
            sel = {p: v for p, v in d.items() if not k or p == k or p.startswith(k + ".") or p.startswith(k + "[") or p.startswith(k + "#")}
            out.append(sel or None)
        return out

    def feedback(self, command):
        return [l for l in self.cmd(command) if not l.startswith(("F\t", "P\t"))]

    def settle_bot(self, bot):
        self.settle_bots([bot])

    def settle_bots(self, bots):
        """20 ms for the bots' packets to reach the server, then a ping round to every player: a bot that has read its ping
        has read everything the server sent before it. The plain sleep lost packets behind a burst (eight bots respawning
        in one tick: `set_health` was read a tick late by six of them in one run)."""
        if not bots:
            return
        time.sleep(0.02)
        self._ping = getattr(self, "_ping", 0) + 1
        pinged = {l.split("\t")[1] for l in self.op(f"ping {self._ping}") if l.startswith("G\t")}
        wait = [b for b in bots if b.name in pinged and not b.closed]
        end = time.time() + 10
        while time.time() < end and any(b.last_ping != self._ping and not b.closed for b in wait):
            time.sleep(0.001)

    def feedback_many(self, commands):
        return [self.feedback(c) for c in commands]

    def close(self):
        try:
            self.op("stop")
            self.p.wait(timeout=60)
        except Exception:  # noqa: BLE001
            self.p.kill()
        self.err.close()


def _free_port():
    import socket
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


# ------------------------------------------------------------------------------------------------ one run (one side)
class Run:
    def __init__(self, driver, scens, id_plan=None):
        self.d, self.scens = driver, scens
        self.bots = {}
        self.id_plan = id_plan or {}          # pumpkin: uuid/label -> vanilla entity id (alignment)
        self.ids = {}                         # uuid -> entity id seen on this server
        self.trace = collections.defaultdict(dict)   # tick -> {(label, path): value}
        self.notes = []

    def cmd(self, text):
        return self.d.cmd(text)

    def eid_of(self, uuid):
        if uuid in self.ids:
            return self.ids[uuid]
        for b in self.bots.values():
            for e, u in b.ctx.get("uuids", {}).items():
                if u == uuid:
                    self.ids[uuid] = e
                    return e
        return None

    def go(self):
        d = self.d
        ticks = max(s.ticks for s in self.scens)
        chunks = set()
        for s in self.scens:
            x0, z0, x1, z1 = s.extent
            for cx in range((s.ox + x0) >> 4, ((s.ox + x1) >> 4) + 1):
                for cz in range((s.oz + z0) >> 4, ((s.oz + z1) >> 4) + 1):
                    chunks.add((cx, cz))
        if d.side == "pumpkin":
            for cx, cz in sorted(chunks):
                try:
                    d.op(f"chunk {cx} {cz}")
                except queue.Empty:
                    raise RuntimeError(f"pumpkin: no answer to `chunk {cx} {cz}` (the chunk does not load: a patched or unreadable region file?)") from None
        for s in self.scens:
            x0, z0, x1, z1 = s.extent
            d.cmd(f"forceload add {s.ox + x0} {s.oz + z0} {s.ox + x1} {s.oz + z1}")
        d.freeze()
        rules = {}
        for s in self.scens:
            for k, v in s.gamerules.items():
                if rules.get(k, v) != v:
                    raise ValueError(f"scenarios disagree on gamerule {k}; run them separately")
                rules[k] = v
        diff = {s.difficulty for s in self.scens if s.difficulty} or {"normal"}
        tod = {s.time for s in self.scens if s.time is not None} or {6000}
        if len(diff) > 1 or len(tod) > 1:
            raise ValueError("scenarios of one run must share difficulty and time")
        base = ["gamerule spawn_mobs false", "gamerule advance_time false", "gamerule advance_weather false",
                "gamerule spawn_monsters false", "weather clear", f"difficulty {diff.pop()}", f"time set {tod.pop()}"]
        d.cmds(base + [f"gamerule {k} {str(v).lower()}" for k, v in rules.items()])
        d.step(2)
        for s in self.scens:
            d.cmds([f"fill {s.ox - 8} {Y0 - 1} {s.oz - 8} {s.ox + 8} {Y0 + 8} {s.oz + 8} air",
                    f"fill {s.ox - 8} {Y0 - 1} {s.oz - 8} {s.ox + 8} {Y0 - 1} {s.oz + 8} stone"] + s.setup)
        if d.side == "pumpkin":
            # vanilla's frozen loop drops the block changes of this pass before anybody joins; the probe runs no loop pass
            # between the commands and the join, so the first bot got them as a stale section update (seen for setup cells
            # outside the +-8 box the second pass clears: vanilla holds no update for them at tick 0, itms01 cake, m3 sensor)
            d.op("flush")
        # bots join (vanilla: real-time join under freeze; Pumpkin: ticks drive the join)
        for s in self.scens:
            for h, x, y, z, yaw, pitch, setup in s.bots:
                if d.side == "pumpkin" and h.label in self.id_plan:
                    d.op(f"ids {self.id_plan[h.label]}")
                if s.stats.get(h.label):
                    d.preset_stats(h.uuid, s.stats[h.label])
                if s.xp_seeds.get(h.label) is not None:
                    d.preset_xp_seed(h.uuid, s.xp_seeds[h.label])
                b = Bot(h.label)
                th = threading.Thread(target=lambda b=b: b.connect("127.0.0.1", d.port, timeout=120), daemon=True)
                th.start()
                for _ in range(400):
                    if b.ready.is_set():
                        break
                    if d.side == "pumpkin":
                        d.step(1)
                    time.sleep(0.05)
                th.join(30)
                if not b.ready.is_set() or b.closed:
                    raise RuntimeError(f"{d.side}: bot {h.label} did not join: {b.closed}")
                self.bots[h.label] = b
                X, Y, Z = s.abs(x, y, z)
                n = b.teleports
                d.cmds(setup + [f"tp {h.label} {X} {Y} {Z} {yaw} {pitch}"])
                for _ in range(200):
                    if b.teleports > n:
                        break
                    if d.side == "pumpkin":
                        d.step(1)
                    time.sleep(0.02)
        d.step(WARMUP)
        if PHASE_ALIGN:
            # block entities keyed to absolute game time (beacon `% 80`, conduit `% 40`, vault `% 20`) would otherwise be phase shifted
            # between the servers: the vanilla world is at an arbitrary game time here, Pumpkin continues the saved one
            if d.side == "pumpkin":
                import re as _re
                gt = int(_re.search(r"(\d+)", " ".join(d.feedback("time query gametime"))).group(1))
            else:
                gt = d._gametime()
            pad = (-gt) % PHASE_ALIGN
            if pad:
                d.step(pad)
        # The world setup is applied again on BOTH servers once every bot holds its chunks. Pumpkin can unload a
        # forced chunk while the bots are still joining and regenerate it without the scenario's blocks (scenarios
        # lost their floors), and the pre-join ticks (scheduled ticks of the setup) must not run before the bot sees
        # the scenario. Applying it on both sides makes the setup arrive as the same block updates (before tick 0,
        # i.e. in the initial client state) instead of as chunk data on one side and block updates on the other.
        for s in self.scens:
            d.cmds([f"fill {s.ox - 8} {Y0 - 1} {s.oz - 8} {s.ox + 8} {Y0 + 8} {s.oz + 8} air",
                    f"fill {s.ox - 8} {Y0 - 1} {s.oz - 8} {s.ox + 8} {Y0 - 1} {s.oz + 8} stone"] + s.setup)
        if d.side == "pumpkin":
            # the probe only flushes queued block changes in a step: run one frozen loop pass (vanilla broadcasts changed
            # blocks and light every pass while frozen) so the setup reaches the bots before tick 0 instead of at tick 1
            d.op("flush")
            time.sleep(0.05)
        for b in self.bots.values():
            d.settle_bot(b)
        for t in range(0, ticks + 1):
            for b in self.bots.values():
                b.mark(t)
            for s in self.scens:
                if t > s.ticks:
                    continue
                for tick, h, c in s.spawns:
                    if tick == t:
                        if d.side == "pumpkin" and h.uuid in self.id_plan:
                            d.op(f"ids {self.id_plan[h.uuid]}")
                        d.cmd(c)
                if s.cmds.get(t):
                    d.cmds([s.expand(c) for c in s.cmds[t]])
                for fn in s.actions.get(t, []):
                    fn(TickCtx(self, s, t))
            for b in self.bots.values():
                try:
                    b.tick_end()
                except ConnectionError as e:
                    if not getattr(b, "_dead_noted", False):
                        b._dead_noted = True
                        self.notes.append(f"{d.side}: bot {b.name} disconnected at tick {t}: {e}")
            d.settle_bots(self.bots.values())
            if t > 0:
                d.step(1)
            d.settle_bots(self.bots.values())
            self._dump(t)
        for b in self.bots.values():
            b.mark(ticks + 1)
            b.close()

    def _dump(self, t):
        pairs, keys = [], []
        for s in self.scens:
            if t > s.ticks:
                continue
            for h, f in s.records:
                if f.path == "@target" or h.kind == "selector":
                    continue
                root = f.path.split(".")[0].split("[")[0]
                if (h.uuid, root) not in pairs:
                    pairs.append((h.uuid, root))
                    keys.append(h)
        got = self.d.query_many(pairs) if pairs else []
        row = self.trace[t]
        for (u, root), h, flat in zip(pairs, keys, got):
            for p, v in _sort_unordered_lists(flat or {}).items():
                row[(h.label, p)] = v
            if not flat:                          # missing and empty compounds/lists compare equal
                row[(h.label, root)] = "<absent>"
        sel = []                                  # (handle, root key, command) of selector handles
        for s in self.scens:
            if t > s.ticks:
                continue
            for h, f in s.records:
                if h.kind == "selector":
                    root = f.path.split(".")[0].split("[")[0]
                    if (h.label, root) not in [(x[0].label, x[1]) for x in sel]:
                        sel.append((h, root, s.expand(f"data get entity {h.etype} {root}")))
        for (h, root, _), lines in zip(sel, self.d.feedback_many([c for _, _, c in sel])):
            flat = None
            for line in lines:
                if et.ENT_LINE in line:
                    flat = et.flatten(et.parse_snbt(line.split(et.ENT_LINE, 1)[1].strip()), root)
            for p, v in _sort_unordered_lists(flat or {}).items():
                row[(h.label, p)] = v
            if not flat:
                row[(h.label, root)] = "<absent>"
        targets = [h for s in self.scens if t <= s.ticks for h, f in s.records if f.path == "@target"]
        replies = self.d.feedback_many([f"execute as {hyphen(h.uuid)} on target run data get entity @s UUID" for h in targets])
        for h, lines in zip(targets, replies):
            v = "<none>"
            for line in lines:
                if et.ENT_LINE in line:
                    flat = et.flatten(et.parse_snbt(line.split(et.ENT_LINE, 1)[1].strip()))
                    v = self.label_of_uuid("".join(f"{int(flat[f'[{i}]'][2:]) & 0xffffffff:08x}" for i in range(4)))
            row[(h.label, "@target")] = v

    def label_of_uuid(self, u):
        for s in self.scens:
            for _, h, _ in s.spawns:
                if h.uuid == u:
                    return h.label
            for h, *_ in s.bots:
                if h.uuid == u:
                    return h.label
        return u

    def packets(self):
        return {name: b.log for name, b in self.bots.items()}, {name: b.entity_id for name, b in self.bots.items()}


# ------------------------------------------------------------------------------------------------ client-state folding
SKIP_EVENT_KEYS = {"seed"}


def fold(scen, log, self_label, self_eid, label_of_uuid, tmax=0, wanted=None):
    """Fold one bot's packet log into {tick: {(target, field): value}} and {tick: Counter(events)}. `wanted`: the target
    labels whose state the per-tick rows keep (None: all). A row per tick of every entity ever seen is O(ticks x entities):
    long scenarios with many short-lived entities (fishing bobbers, items, orbs) grew the harness past 16 GB."""
    labels = {self_eid: self_label}
    counts = collections.Counter()
    ents = collections.defaultdict(dict)       # eid -> state dict
    state = {}
    out, events = {}, collections.defaultdict(collections.Counter)
    last_t = None

    def lab(eid):
        return labels.get(eid, f"?{eid}")

    def snap(t):
        row = {}
        for eid, st in ents.items():
            le = lab(eid)
            if wanted is not None and le not in wanted:
                continue
            for k, v in st.items():
                row[(le, k)] = v
        if wanted is None or self_label in wanted:
            for k, v in state.items():
                row[(self_label, k)] = v
        out[t] = row

    for t, name, d, _ in log:
        if t is None:
            t = -1                       # before tick 0 (join, warm-up): initial client state
        if last_t is not None and t != last_t:
            for tt in range(last_t, t):
                snap(tt)
        last_t = t
        if d is None or "_error" in d:
            continue
        if name == "add_entity":
            lb = label_of_uuid(d["uuid"])
            px, py, pz = d["pos"]
            near = scen.near_any or (abs(py - Y0) < 24 and abs(px - scen.ox) < 48 and abs(pz - scen.oz) < 48)
            if lb == d["uuid"] and not near:
                lb = f"{d['type']}@{d['entity']}"      # not the scenario's (terrain far below, other scenarios)
            elif lb == d["uuid"]:
                counts[d["type"]] += 1
                lb = f"{d['type']}#{counts[d['type']]}"
            labels[d["entity"]] = lb
            bot_y = next((Y0 + y for h, x, y, *_ in scen.bots if h.label == self_label), Y0)
            # `spawn_in_20_34`: spawned 20..34 blocks above the watching bot (PhantomSpawner `pos.above(20 + nextInt(15))`, 1 block slack)
            ents[d["entity"]] = {"spawn_in_20_34": 19 <= py - bot_y <= 35, "present": True, "pos": d["pos"], "motion": d["motion"], "yaw": d["yaw"], "pitch": d["pitch"], "head_yaw": d["head_yaw"]}
        elif name == "remove_entities":
            for e in d["entities"]:
                ents[e] = {"present": False}
        elif name in ("entity_position_sync", "teleport_entity") and "pos" in d:
            st = ents[d["entity"]]
            st["pos"], st["yaw"], st["pitch"] = d["pos"], d["yaw"], d["pitch"]
        elif name in ("move_entity_pos", "move_entity_pos_rot"):
            st = ents[d["entity"]]
            if "pos" in st:
                st["pos"] = tuple(st["pos"][i] + d["delta"][i] / 4096.0 for i in range(3))
            if "yaw" in d:
                st["yaw"], st["pitch"] = d["yaw"], d["pitch"]
        elif name == "move_entity_rot":
            st = ents[d["entity"]]
            st["yaw"], st["pitch"] = d["yaw"], d["pitch"]
        elif name == "rotate_head":
            ents[d["entity"]]["head_yaw"] = d["head_yaw"]
        elif name == "set_entity_motion":
            ents[d["entity"]]["motion"] = d["motion"]
        elif name == "set_entity_data":
            for k, v in d["values"].items():
                ents[d["entity"]]["meta." + k] = v
        elif name == "update_attributes":
            for a, v, mods in d["attributes"]:
                ents[d["entity"]]["attributes." + str(a)] = (v, tuple(tuple(m) for m in mods))
        elif name == "update_mob_effect":
            ents[d["entity"]]["effects." + str(d["effect"])] = (d["amplifier"], d["duration"], d["flags"])
        elif name == "remove_mob_effect":
            ents[d["entity"]].pop("effects." + str(d["effect"]), None)
        elif name == "set_equipment":
            for slot, it in d["slots"]:
                ents[d["entity"]][f"equipment.{slot}"] = json.dumps(it, sort_keys=True)
        elif name == "block_update":
            state["block.%d,%d,%d" % tuple(d["pos"])] = d["state"]
        elif name == "section_blocks_update":
            for pos, st in d["blocks"]:
                state["block.%d,%d,%d" % tuple(pos)] = st
        elif name == "set_health":
            state.update(health=d["health"], food=d["food"], saturation=d["saturation"])
        elif name == "set_experience":
            state.update(xp=(d["progress"], d["level"], d["total"]))
        elif name == "set_held_slot":
            state["held"] = d["slot"]
        elif name == "container_set_slot" and d["container"] == 0:
            state[f"slot.{d['slot']}"] = json.dumps(d["item"], sort_keys=True)
        elif name == "set_player_inventory":
            # inventory index -> inventory-menu (container 0) slot, the numbering container_set_slot uses
            i = d["slot"]
            menu = 36 + i if i < 9 else i if i < 36 else 8 - (i - 36) if i < 40 else 45
            state[f"slot.{menu}"] = json.dumps(d["item"], sort_keys=True)
        elif name == "container_set_content" and d["container"] == 0:
            for i, it in enumerate(d["items"]):
                state[f"slot.{i}"] = json.dumps(it, sort_keys=True)
        # events: canonical tuple with entity ids replaced by labels
        ev = {k: (lab(v) if k in ("entity", "item", "collector", "player") and isinstance(v, int) else v) for k, v in d.items() if k not in SKIP_EVENT_KEYS}
        if name == "remove_entities":             # labels instead of raw ids (equal on both servers: aligned ids), foreign ones show as `?<id>`
            ev["entities"] = [lab(e) for e in d["entities"]]
        if name == "set_passengers":              # debug19: entity ids differ between the servers, compare by label
            ev["vehicle"] = lab(d["vehicle"])
            ev["passengers"] = [lab(p) for p in d["passengers"]]
        if "cause" in ev:
            ev["cause"] = lab(ev["cause"]) if ev["cause"] >= 0 else None
            ev["direct"] = lab(ev["direct"]) if ev["direct"] >= 0 else None
        events[t][(name, json.dumps(ev, sort_keys=True, default=str))] += 1
    if last_t is not None:
        for tt in range(last_t, max(last_t, tmax) + 1):
            snap(tt)
    return out, events


# ------------------------------------------------------------------------------------------------ comparison
def _num(v):
    if isinstance(v, str) and v[:2] in ("f:", "d:"):
        return struct.unpack(">f" if v[0] == "f" else ">d", bytes.fromhex(v[2:]))[0]
    if isinstance(v, str) and v[:2] in ("b:", "s:", "i:", "l:"):
        return int(v[2:])
    if isinstance(v, bool):
        return int(v)
    if isinstance(v, (int, float)):
        return v
    return None


def close(a, b, tol):
    if a == b:
        return True
    if isinstance(a, (tuple, list)) and isinstance(b, (tuple, list)) and len(a) == len(b):
        return all(close(x, y, tol) for x, y in zip(a, b))
    x, y = _num(a), _num(b)
    if x is None or y is None:
        return False
    if isinstance(x, float) and isinstance(y, float) and math.isnan(x) and math.isnan(y):
        return True
    return abs(x - y) <= tol


def _select(row, label, path):
    return {k[1]: v for k, v in row.items() if k[0] == label and (k[1] == path or k[1].startswith(path + ".") or k[1].startswith(path + "[") or k[1].startswith(path + "#"))}


def compare_series(series_v, series_p, f, ticks, where):
    """series: {tick: {subpath: value}} for one field. -> list of mismatch strings (first divergence only)."""
    if f.mode == "random":
        return []
    if f.window:
        ticks = [t for t in ticks if f.window[0] <= t <= f.window[1]]
    if f.mode == "final":
        ticks = [ticks[-1]]
    if f.mode == "ever":
        # headline outcome only: did the value differ from its first value at any tick (an effect applied, an
        # entity appeared), however often and whenever it happened
        def ever(series):
            a = series.get(ticks[0], {})
            return any(series.get(t, {}) != a for t in ticks)
        cv, cp = ever(series_v), ever(series_p)
        if cv != cp:
            return [f"{where} ever changed in ticks {ticks[0]}..{ticks[-1]}: vanilla={cv} pumpkin={cp}"]
        return []
    if f.mode == "changed":
        # headline outcome only: did the value change between the first and the last tick (numbers: by more than tol)?
        def moved(series):
            a, b = series.get(ticks[0], {}), series.get(ticks[-1], {})
            return set(a) != set(b) or not all(close(a[k], b[k], f.tol) for k in a)
        cv, cp = moved(series_v), moved(series_p)
        if cv != cp:
            return [f"{where} changed between tick {ticks[0]} and {ticks[-1]}: vanilla={cv} pumpkin={cp} "
                    f"(vanilla {str(series_v.get(ticks[-1], {}))[:120]} / pumpkin {str(series_p.get(ticks[-1], {}))[:120]})"]
        return []
    if f.mode in ("tick", "final"):
        if os.environ.get("LIVE_SHOWALL") and f.mode == "tick":
            for k in sorted({k for t in ticks for k in series_v.get(t, {})} | {k for t in ticks for k in series_p.get(t, {})}):
                def _ch(series):
                    out, last = [], object()
                    for tt in ticks:
                        v = series.get(tt, {}).get(k)
                        if v != last:
                            out.append(f"{tt}:{fmt(v)}"[:int(os.environ.get("LIVE_SHOWW", "40"))])
                            last = v
                    return " ".join(out[:40])
                print(f"SHOWALL {where} {k}: vanilla [{_ch(series_v)}] pumpkin [{_ch(series_p)}]")
        for t in ticks:
            a, b = series_v.get(t, {}), series_p.get(t, {})
            if t == ticks[0] and f.path.startswith("block.") and a != b and len(ticks) > 1 and series_p.get(ticks[1], {}) == a:
                continue  # setup blocks reach a frozen Pumpkin bot as updates one tick after the join (see below)
            for k in sorted(set(a) | set(b)):
                if k not in a or k not in b or not close(a[k], b[k], f.tol):
                    def changes(series):
                        out, last = [], object()
                        for tt in ticks:
                            v = series.get(tt, {}).get(k)
                            if v != last:
                                out.append(f"{tt}:{fmt(v)}"[:int(os.environ.get("LIVE_SHOWW", "40"))])
                                last = v
                        return " ".join(out[:40])
                    msg = f"{where} {k} at tick {t}: vanilla={fmt(a.get(k))} pumpkin={fmt(b.get(k))}"
                    if f.mode == "tick" and len(ticks) > 2:      # value changes of the whole series, to read the timing
                        msg += f" || changes vanilla [{changes(series_v)}] pumpkin [{changes(series_p)}]"
                    return [msg]
        return []
    # sequence modes
    def seq(series):
        out, last = [], object()
        for t in ticks:
            v = json.dumps(series.get(t, {}), sort_keys=True, default=str)
            if v != last:
                out.append((t, series.get(t, {})))
                last = v
        return out
    sa, sb = seq(series_v), seq(series_p)
    if f.path.startswith("meta.") and sa and sa[0][1] == {} and sb and sb[0][1] != {}:
        # vanilla sends no value for a field still at its default, Pumpkin sends the default with the spawn
        sa = sa[1:]
        if len(sb) > len(sa) and (not sa or sb[0][1] != sa[0][1]):
            sb = sb[1:]
    # join order: the arena the setup built reaches a Pumpkin bot as block updates one tick after the join (vanilla sends it
    # inside the chunk), so Pumpkin's first entry is an empty state that vanilla never has
    if sa and sb and (sb[0][1] == {} and sa[0][1] != {} or f.path.startswith('block.') and sb[0][1] != sa[0][1]) and len(sb) > 1 and sb[1][1] == sa[0][1] and sb[1][0] - sa[0][0] <= 1:
        sb = sb[1:]
    for i in range(max(len(sa), len(sb))):
        # "shift_trail": as "shift", but one more change at the very end of one trace is tolerated (a periodic change whose phase
        # is set by a random draw, e.g. the dragon's crystal heal, may fit once more into the window on one server)
        if f.mode == "shift_trail" and abs(len(sa) - len(sb)) <= 1 and i == min(len(sa), len(sb)):
            break
        if i >= len(sa) or i >= len(sb):
            extra = sa[i] if i < len(sa) else sb[i]
            return [f"{where} change #{i} only on {'vanilla' if i < len(sa) else 'pumpkin'} (tick {extra[0]}: {str(extra[1])[:200]})"]
        (ta, va), (tb, vb) = sa[i], sb[i]
        if set(va) != set(vb) or not all(close(va[k], vb[k], f.tol) for k in va):
            return [f"{where} change #{i}: vanilla tick {ta} {str(va)[:200]} / pumpkin tick {tb} {str(vb)[:200]}"]
        if f.mode in ("shift", "shift_trail") and abs(ta - tb) > f.shift:
            return [f"{where} change #{i} at vanilla tick {ta} / pumpkin tick {tb} (> {f.shift} ticks apart): {str(va)[:200]}"]
    return []


def fmt(v):
    if isinstance(v, str):
        return et.fmt(v)
    return repr(v)


def compare_events(ev_v, ev_p, names, shift, ticks, where, ignore=()):
    """Per-tick event multisets; an event may be matched in the other trace up to `shift` ticks away."""
    def canon(e):
        return json.dumps({k: v for k, v in json.loads(e).items() if k not in ignore}, sort_keys=True) if ignore else e

    def ambient(n, e):
        # debug19: a mob's ambient sound is a random draw per tick (`Mob.baseTick` `nextInt(1000) < ambientSoundTime`),
        # not comparable between two runs; every other sound stays compared
        return n in ("sound", "sound_entity") and '.ambient"' in e

    def driver(n, e):
        # the vanilla driver steps with console `tick step 1` / `tick freeze`, which an opped bot receives as an admin
        # broadcast every tick; Pumpkin's probe steps without a command. Harness noise, not server behaviour
        return n == "system_chat" and ('"commands.tick.step.success"' in e or '"commands.tick.status.frozen"' in e)

    def flat(ev):
        return [[t, n, canon(e), False] for t in ticks for (n, e), c in ev.get(t, {}).items()
                if n in names and not ambient(n, e) and not driver(n, e) for _ in range(c)]
    a, b = flat(ev_v), flat(ev_p)
    dump = os.environ.get("LIVE_DUMP_EVENTS")      # e.g. LIVE_DUMP_EVENTS=set_equipment: print every such event of both servers
    if dump:
        for side, lst in (("vanilla", a), ("pumpkin", b)):
            for t, n, c, _ in sorted(lst, key=lambda x: x[0]):
                if n in dump.split(","):
                    print(f"DUMP {where} {side} tick {t} {n} {c}")
    bad = []
    for x in a:
        hit = next((y for y in b if not y[3] and y[1] == x[1] and y[2] == x[2] and abs(y[0] - x[0]) <= shift), None)
        if hit is None:
            bad.append(f"{where} event only on vanilla at tick {x[0]}: {x[1]} {x[2][:EVENT_WIDTH]}")
        else:
            hit[3] = x[3] = True
    bad += [f"{where} event only on pumpkin at tick {y[0]}: {y[1]} {y[2][:EVENT_WIDTH]}" for y in b if not y[3]]
    # unmatched pair of the same packet at the same tick: where the two payloads first differ (long raw hex is cut in the
    # lines above)
    for x in a:
        if x[3]:
            continue
        y = next((y for y in b if not y[3] and y[1] == x[1] and y[0] == x[0]), None)
        if y is not None:
            k = next((i for i, (p, q) in enumerate(zip(x[2], y[2])) if p != q), min(len(x[2]), len(y[2])))
            bad.append(f"{where} NOTE first difference of {x[1]} at tick {x[0]}: offset {k} (lengths vanilla {len(x[2])} / pumpkin {len(y[2])}) "
                       f"vanilla ...{x[2][max(0, k - 60):k + 100]} / pumpkin ...{y[2][max(0, k - 60):k + 100]}")
            y[3] = True
    # diagnostics for the next run: per packet name with an unmatched event, the totals and every event of that name the
    # other side has (tick, content) so a missing packet is told from a differently-timed or differently-encoded one
    for n in sorted({x[1] for x in a if not x[3]} | {y[1] for y in b if not y[3]}):
        av, bp = [x for x in a if x[1] == n], [y for y in b if y[1] == n]
        bad.append(f"{where} NOTE {n}: vanilla {len(av)} (ticks {sorted({x[0] for x in av})[:12]}) / pumpkin {len(bp)} (ticks {sorted({y[0] for y in bp})[:12]})")
        if len(bp) <= 6:
            bad += [f"{where} NOTE   pumpkin has {n} at tick {y[0]}: {y[2][:EVENT_WIDTH]}" for y in bp if y[3] is False or True]
    return bad


def compare(scens, V, P):
    """V/P: dict(trace=..., packets=..., self_eids=...). -> {scenario: [mismatch strings]}, excluded notes."""
    report, excluded, known = {}, [], {}
    for s in scens:
        ticks = list(range(0, s.ticks + 1))
        bad, kn = [], []
        for h, f in s.records:
            if f.mode == "random":
                excluded.append(f"{s.name}: {h.label}.{f.path} not compared ({f.reason})")
                continue
            sv = {t: _select(V["trace"].get(t, {}), h.label, f.path) for t in ticks}
            sp = {t: _select(P["trace"].get(t, {}), h.label, f.path) for t in ticks}
            r = compare_series(sv, sp, f, ticks, f"{h.label}.{f.path}")
            if f.must:
                bad.extend(vacuous(sv, f"{h.label}.{f.path}"))      # never "known": the scenario itself is broken
            (kn if f.known else bad).extend(f"[{f.known}] {x}" if f.known else x for x in r)
        folded, need = {}, {}
        for bh, target, fields in s.watches:       # fold only the bots that watch something, keeping only the watched targets
            need.setdefault(bh.label, set()).update([target.label] if fields else [])
        for bh, *_ in s.events:
            need.setdefault(bh.label, set())
        for side, D in (("v", V), ("p", P)):
            for bh, *_ in s.bots:
                if bh.label in need:
                    folded[(side, bh.label)] = fold(s, D["packets"].get(bh.label, []), bh.label, D["self_eids"].get(bh.label),
                                                    lambda u, s=s: _label_in(s, u), s.ticks, wanted=need[bh.label])
        for bh, target, fields in s.watches:
            (sv_all, _), (sp_all, _) = folded[("v", bh.label)], folded[("p", bh.label)]
            for f in fields:
                if f.mode == "random":
                    excluded.append(f"{s.name}: {bh.label} sees {target.label}.{f.path} not compared ({f.reason})")
                    continue
                sv = {t: _select(sv_all.get(t, {}), target.label, f.path) for t in ticks}
                sp = {t: _select(sp_all.get(t, {}), target.label, f.path) for t in ticks}
                r = compare_series(sv, sp, f, ticks, f"{bh.label} sees {target.label}.{f.path}")
                (kn if f.known else bad).extend(f"[{f.known}] {x}" if f.known else x for x in r)
        for bh, names, shift, k, ignore, only_self, ek in s.events:
            (_, ev), (_, ep) = folded[("v", bh.label)], folded[("p", bh.label)]
            if only_self:
                def keep(e, lab=bh.label):
                    try:
                        return json.loads(e[1]).get("entity", lab) == lab
                    except (ValueError, AttributeError):
                        return True
                ev = {t: {k2: c for k2, c in d.items() if keep(k2)} for t, d in ev.items()}
                ep = {t: {k2: c for k2, c in d.items() if keep(k2)} for t, d in ep.items()}
            if s.drop_foreign_events:
                def local(e):
                    try:
                        j = json.loads(e[1])
                        if isinstance(j.get("entities"), list) and j["entities"]:      # remove_entities of entities unknown to the scenario only
                            return not all(str(x).startswith("?") or "@" in str(x) for x in j["entities"])
                        # `<type>@<id>`: an entity first seen far from the scenario (a terrain villager's POI happy event)
                        ent = str(j.get("entity", ""))
                        return not (ent.startswith("?") or "@" in ent)
                    except (ValueError, AttributeError, TypeError):
                        return True
                ev = {t: {k2: c for k2, c in d.items() if local(k2)} for t, d in ev.items()}
                ep = {t: {k2: c for k2, c in d.items() if local(k2)} for t, d in ep.items()}
            if s.near_events:
                ev, ep = _near_filter(ev, s), _near_filter(ep, s)
            r = compare_events(ev, ep, names, shift, ticks, f"{bh.label} events", ignore)
            nb0 = len(bad)
            notes = [x for x in r if " NOTE " in x]
            for x in r:
                if " NOTE " in x:
                    continue
                if k:
                    kn.append(f"[{k}] {x}")
                elif ek and (hit := next((e for e in (ek if isinstance(ek[0], (tuple, list)) else [ek]) if _ek_sub(e[0]) in x), None)):
                    kn.append(f"[{hit[1]}] {x}")
                else:
                    bad.append(x)
            if notes:                      # diagnostics follow the strict mismatches only (known ones keep the count honest)
                (bad if len(bad) > nb0 else kn).extend(notes if len(bad) > nb0 else [f"[diagnostic] {x}" for x in notes])
        report[s.name] = bad
        known[s.name] = kn
    return report, excluded, known


def _near_filter(ev, s):
    """`Scenario.near_events`: keep block change (and light update) packets within the radius of the scenario origin only (and none at
    ticks 0-1: the arena the harness builds in the setup reaches Pumpkin bots as block updates there)."""
    r = s.near_events
    # (terrain far below or above the arena is noise as well: the box is cubic around the arena floor)
    inside = lambda p: abs(p[0] - s.ox) <= r and abs(p[2] - s.oz) <= r and abs(p[1] - Y0) <= r  # noqa: E731
    out = {}
    for t, d in ev.items():
        nd = {}
        for (n, e), c in d.items():
            if n in ("block_update", "section_blocks_update"):
                if t <= 1:
                    continue
                j = json.loads(e)
                if n == "block_update":
                    if not inside(j["pos"]):
                        continue
                else:
                    keep = sorted(b for b in j["blocks"] if inside(b[0]))
                    if not keep:
                        continue
                    e = json.dumps({**j, "blocks": keep}, sort_keys=True)
            elif n == "light_update":    # light of far terrain (fluids flowing in caves) reaching the bot's view border: noise too
                cx, cz = json.loads(e)["chunk"]
                if cx * 16 + 15 < s.ox - r or cx * 16 > s.ox + r or cz * 16 + 15 < s.oz - r or cz * 16 > s.oz + r:
                    continue
            elif n == "level_event":     # far terrain events (natural block breaks 130 blocks below the arena) are noise too
                j = json.loads(e)
                if "pos" in j and not inside(j["pos"]):
                    continue
            nd[(n, e)] = nd.get((n, e), 0) + c
        out[t] = nd
    return out


def _label_in(s, u):
    for _, h, _ in s.spawns:
        if h.uuid == u:
            return h.label
    for h, *_ in s.bots:
        if h.uuid == u:
            return h.label
    return u


def _ek_sub(sub):
    """An `event_known` substring may carry the deviation id used by the L3 audit (`D58: text`): match on `text`."""
    return re.sub(r"^[DB]\d+: ", "", sub)


# ------------------------------------------------------------------------------------------------ corpus runner
# Bump when Run/VanillaDriver change what the vanilla run records (the comparison and the packet decoders do not
# invalidate cached vanilla runs: logs keep the raw payload and are decoded again at comparison time).
RUN_REV = 4   # live_lib.py is NOT hashed any more: bump this by hand when the vanilla driver/recording changes


def _source_key(module):
    h = hashlib.sha256(str(RUN_REV).encode())
    bot = Path(__file__).parent / "bot"
    for p in [Path(inspect.getfile(module)), bot / "client.py", bot / "proto.py", Path(__file__).parent / "oracle" / "ParityAgent.java"]:
        h.update(p.read_bytes())
    return h.hexdigest()[:16]


def _jsonable_trace(trace):
    return {str(t): [[k[0], k[1], v] for k, v in row.items()] for t, row in trace.items()}


def _unjson_trace(d):
    return {int(t): {(a, b): v for a, b, v in rows} for t, rows in d.items()}


def _jsonable_log(log):
    return [[t, n, d, sz] for t, n, d, sz in log]


def _tuplify(x):
    if isinstance(x, list):
        return tuple(_tuplify(i) for i in x)
    if isinstance(x, dict):
        return {k: _tuplify(v) for k, v in x.items()}
    return x


def redecode(log):
    """Decode a packet log again from its raw payloads with the current decoders (cached vanilla runs stay valid)."""
    import decode as D
    ctx, out = {}, []
    for t, n, d, raw in log:
        if isinstance(raw, str):
            d = D.decode(n, bytes.fromhex(raw), ctx)
            if d is not None:
                d = _tuplify(json.loads(json.dumps(d, default=str)))
        out.append((t, n, d, raw))
    return out


def _dump_json(path, obj, **kw):
    """json.dump streamed to the file: no second in-memory copy of a cache as one huge string."""
    with open(path, "w") as f:
        json.dump(obj, f, **kw)


def _load_cache(cache):
    V = json.loads(cache.read_text())
    V["trace"] = _unjson_trace(V["trace"])
    V["packets"] = {k: redecode(v) for k, v in V["packets"].items()}
    return V


# ------------------------------------------------------------------------------------------------ preset world fixture
def scenario_chunks(s):
    """Chunk coordinates of a scenario's force-loaded extent."""
    x0, z0, x1, z1 = s.extent
    return {(cx, cz) for cx in range((s.ox + x0) >> 4, ((s.ox + x1) >> 4) + 1) for cz in range((s.oz + z0) >> 4, ((s.oz + z1) >> 4) + 1)}


def _patch_world(level_dat, region_dir, scens, preset):
    """Patch `Data.Time` of level.dat (preset["time"]) and the `InhabitedTime` of the chunks of every scenario that sets `inhabited`."""
    if "time" in preset or preset.get("level_ints"):
        name, root = nbt.read_gzip(level_dat)
        if "time" in preset:
            nbt.put_long(nbt.find(root, "Data"), "Time", preset["time"])
        for key, val in (preset.get("level_ints") or {}).items():     # int tags of level.dat `Data` (e.g. WanderingTraderSpawnDelay)
            nbt.find(root, "Data")[1][key] = (3, int(val))
        nbt.write_gzip(level_dat, root, name)
    edits = {}
    for s in scens:
        if s.inhabited is not None:
            for c in scenario_chunks(s):
                edits[c] = lambda root, v=s.inhabited: nbt.put_long(root, "InhabitedTime", v)
    missing = set(edits) - anvil.patch_chunks(region_dir, edits) if edits else set()
    if missing:
        raise RuntimeError(f"preset world: {len(missing)} chunks were not saved by the first boot, e.g. {sorted(missing)[:3]}")


def _prepare_vanilla(drv, scens, vroot, preset):
    """First boot done (`drv`): load and save the scenario chunks, stop, patch the files. The caller boots the server again."""
    for s in scens:
        x0, z0, x1, z1 = s.extent
        drv.cmd(f"forceload add {s.ox + x0} {s.oz + z0} {s.ox + x1} {s.oz + z1}")
    for cx, cz in sorted(set().union(*(scenario_chunks(s) for s in scens))):
        end = time.time() + 300
        while time.time() < end:
            drv.srv.cmd(f"execute if loaded {cx * 16} 64 {cz * 16}")
            if "Test passed" in drv.srv.wait_for("Test ", 60):
                break
            time.sleep(0.02)
    drv.srv.cmd("save-all flush")
    drv.srv.wait_for("Saved the game", 300)
    drv.close()
    _patch_world(vroot / "world" / "level.dat", vroot / "world" / "dimensions" / "minecraft" / "overworld" / "region", scens, preset)


def _prepare_pumpkin(root, vroot, probe, scens, preset, packs, env, files=None):
    """Boot Pumpkin once on a copy of the (patched) vanilla level.dat, load and save the scenario chunks, stop, patch the files."""
    d = PumpkinDriver(root, vroot, probe, packs, env, files=files)
    try:
        for c in sorted(set().union(*(scenario_chunks(s) for s in scens))):
            d.op(f"chunk {c[0]} {c[1]}")
        d.step(5)
    finally:
        d.close()
    _patch_world(root / "level.dat", root / "dimensions" / "minecraft" / "overworld" / "region", scens, preset)


def _run_group(lab, module, scens, fresh):
    """One vanilla server run (cached by scenario sources) and one Pumpkin run for scenarios sharing world rules."""
    key = lab.sha(lab.jar_id(), _source_key(module), json.dumps([(s.idx, s.name, s.ticks) for s in scens]))[:16]
    wfiles = module.world_files(scens) if hasattr(module, "world_files") else None    # world files both servers get before their first boot (ENTITY-16 data fixing)
    vroot = lab.LOCAL / "worlds" / f"vanilla-live-{key}"
    cache = vroot / "live.json"
    if not cache.exists() or fresh:
        shutil.rmtree(vroot, ignore_errors=True)
        preset = getattr(module, "PRESET", None)
        drv = VanillaDriver(vroot, getattr(module, "DATAPACKS", None), getattr(module, "SERVER_PROPS", None), wfiles)
        if preset is not None:       # boot, load + save the scenario chunks, stop, patch level.dat / chunk NBT, boot again on the same world
            _prepare_vanilla(drv, scens, vroot, preset)
            drv = VanillaDriver(vroot, getattr(module, "DATAPACKS", None), getattr(module, "SERVER_PROPS", None))
        try:
            r = Run(drv, scens)
            r.go()
            pk, eids = r.packets()
            ids = {}
            for b in r.bots.values():
                ids.update({u: e for e, u in b.ctx.get("uuids", {}).items()})
            ids.update(eids)
        finally:
            drv.close()
        _dump_json(cache, {"trace": _jsonable_trace(r.trace), "packets": {k: _jsonable_log(v) for k, v in pk.items()},
                                     "self_eids": eids, "ids": ids}, default=str)
        del r, pk            # the live packet logs: reloaded from the cache below (else both copies stay alive through the Pumpkin run)
    V = _load_cache(cache)
    pcache = lab.LOCAL / "worlds" / f"pumpkin-live-{key}.json"
    if not (os.environ.get("LIVE_REUSE_PUMPKIN") and pcache.exists()):
        proot = lab.LOCAL / "worlds" / f"pumpkin-live-{key}"
        if getattr(module, "PRESET", None) is not None:
            _prepare_pumpkin(proot, vroot, lab.probe_binary(), scens, module.PRESET, getattr(module, "DATAPACKS", None), getattr(module, "PUMPKIN_ENV", None),
                             wfiles)
        penv = dict(getattr(module, "PUMPKIN_ENV", None) or {})
        if scens[0].idle_after:          # one value per group (`run_corpus` groups by it)
            penv["PARITY_IDLE_AFTER"] = str(scens[0].idle_after)
        pdrv = PumpkinDriver(proot, vroot, lab.probe_binary(), getattr(module, "DATAPACKS", None), penv,
                             reuse=getattr(module, "PRESET", None) is not None, files=wfiles)
        try:
            r = Run(pdrv, scens, id_plan={} if getattr(module, "NO_ID_PLAN", False) else V["ids"])   # NO_ID_PLAN: Pumpkin allocates its own entity ids (ENTITY-01)
            r.go()
            pk, eids = r.packets()
        finally:
            pdrv.close()
        for n in r.notes:
            print(f"  pumpkin run: {n}")
        _dump_json(pcache, {"trace": _jsonable_trace(r.trace), "packets": {k: _jsonable_log(v) for k, v in pk.items()},
                                      "self_eids": eids, "ids": {}}, default=str)
        del r, pk
    return V, _load_cache(pcache)


def run_corpus(lab, module, fresh=False, show=8):
    only = os.environ.get("LIVE_ONLY")
    scens = []
    for idx, (name, build, ticks) in enumerate(module.SCENARIOS):
        if only and not any(o in name for o in only.split(",")):
            continue
        s = Scenario(idx, name, int(os.environ.get("LIVE_TICKS", ticks)))
        build(s)
        scens.append(s)
    if not scens:
        print("  no scenarios selected")
        return {"cases": 0, "mismatches": 0}
    t0 = time.time()
    groups = collections.defaultdict(list)
    # One server run per rule set, at most LIVE_BATCH scenarios each: with dozens of scenarios (hundreds of forced
    # chunks) Pumpkin's runs lost scenario floors, and a vanilla tick costs one round trip per bot.
    batch = int(os.environ.get("LIVE_BATCH", "8"))
    bot_ticks = getattr(module, "LIVE_BOT_TICKS", float("inf"))
    for s in scens:
        rk = (s.difficulty or "normal", 6000 if s.time is None else s.time, json.dumps(s.gamerules, sort_keys=True), s.idle_after)
        n = 0
        # max-players is 50 (VanillaDriver): a group whose bots exceed it is refused with server_full (live_l3_ench, integ_8ffc57ce5)
        # module.LIVE_BOT_TICKS: cap on sum(bots x ticks) per group; the live packet logs of every bot stay in memory until the
        # run ends, so packet-heavy corpora (8-bot fishing statistics) get their own server runs (live_l3_scn_items: 3.2 GB)
        def full(g):
            return g and (len(g) >= batch or sum(len(x.bots) for x in g) + len(s.bots) > 48
                          or sum(len(x.bots) * x.ticks for x in g) + len(s.bots) * s.ticks > bot_ticks)
        while full(groups[rk + (n,)]):
            n += 1
        groups[rk + (n,)].append(s)
    nbad, dump = 0, {}
    for gk, group in groups.items():
        V, P = _run_group(lab, module, group, fresh)
        if os.environ.get("LIVE_DUMP"):        # else every group's packet logs would stay alive until the end of the corpus
            dump[str(gk)] = {"vanilla": {"trace": _jsonable_trace(V["trace"]), "packets": V["packets"]},
                             "pumpkin": {"trace": _jsonable_trace(P["trace"]), "packets": P["packets"]}}
        for lbl, e in V["self_eids"].items():
            if P["self_eids"].get(lbl) != e:
                print(f"  note: {lbl} entity id vanilla {e} / pumpkin {P['self_eids'].get(lbl)}")
        report, excluded, known = compare(group, V, P)
        for s in group:
            bad, kn = report[s.name], known[s.name]
            print(f"  {s.name}: " + ("ok" if not bad else f"{len(bad)} mismatch(es)") + (f", {len(kn)} known open" if kn else ""))
            for b in bad[:show]:
                print(f"      {b}")
            for b in kn[:show]:
                print(f"      KNOWN {b}")
            nbad += bool(bad)
        for e in excluded:
            print(f"  excluded: {e}")
        check = getattr(module, "check_traces", None)
        if check:        # module.check_traces(group, V, P) -> failure strings: fixture / envelope checks the per-tick compare cannot express
            for msg in check(group, V, P):
                print(f"  CHECK FAILED: {msg}")
                nbad += 1
    if os.environ.get("LIVE_DUMP"):
        Path(os.environ["LIVE_DUMP"]).write_text(json.dumps(dump, default=str))
        print(f"  traces written to {os.environ['LIVE_DUMP']}")
    print(f"  ({len(scens)} scenarios in {len(groups)} server runs, {time.time() - t0:.0f}s)")
    return {"cases": len(scens), "mismatches": nbad}
