"""PROG-05, PERS-04 and OPS-04 row scenarios that need a restart or a boot configuration (vanilla 26.3 vs the real `pumpkin` binary, no
player): custom boss bars and boss mobs across a restart; passengers, leashes, equipment, attributes and brain memories across a
restart; a configuration matrix (difficulty, game mode, status text, player limit, status off). Written code-only (2026-12-07, never
run): expect tuning on the first run. Run: python3 tools/parity/parity.py l3_scn_restart"""
import json
import os
import socket
import struct
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
import l2_pers as P  # noqa: E402
import server_ops as so  # noqa: E402
from client import Bot  # noqa: E402
from proto import PROTOCOL, SB, Framer, W  # noqa: E402

NAME = "l3_scn_restart"
AREA = "L3 PROG-05 / PERS-04 restart round trips and OPS-04 configuration matrix"

BARS = ["bossbar add p:a \"A\"", "bossbar set p:a max 40", "bossbar set p:a value 17", "bossbar set p:a color red",
        "bossbar set p:a style notched_10", "bossbar set p:a visible false", "bossbar add p:b {\"text\":\"B\",\"color\":\"gold\"}"]
BAR_QUERIES = ["bossbar list", "bossbar get p:a value", "bossbar get p:a max", "bossbar get p:a visible", "bossbar get p:b value"]

ENTITIES = [
    "summon pig 2.5 250 2.5 {Tags:[\"e\",\"stack\"],NoAI:1b,PersistenceRequired:1b,Passengers:[{id:\"minecraft:zombie\",Tags:[\"e\",\"rider\"],"
    "NoAI:1b,PersistenceRequired:1b,Passengers:[{id:\"minecraft:chicken\",Tags:[\"e\",\"top\"],NoAI:1b}]}]}",
    "setblock 6 250 2 oak_fence",
    "summon cow 5.5 250 2.5 {Tags:[\"e\",\"leashed\"],NoAI:1b,PersistenceRequired:1b,leash:[I;6,250,2]}",
    "summon villager 2.5 250 6.5 {Tags:[\"e\",\"brain\"],NoAI:1b,PersistenceRequired:1b,VillagerData:{profession:\"minecraft:librarian\",level:3,"
    "type:\"minecraft:desert\"},Brain:{memories:{\"minecraft:home\":{value:{pos:[1,250,1],dimension:\"minecraft:overworld\"}},"
    "\"minecraft:job_site\":{value:{pos:[2,250,1],dimension:\"minecraft:overworld\"}},\"minecraft:last_slept\":{value:123L}}},"
    "attributes:[{id:\"minecraft:max_health\",base:30.0d}],Gossips:[{Target:[I;1,2,3,4],Type:\"trading\",Value:5}]}",
    "summon skeleton 6.5 250 6.5 {Tags:[\"e\",\"gear\"],NoAI:1b,PersistenceRequired:1b,equipment:{head:{id:\"minecraft:diamond_helmet\",count:1},"
    "mainhand:{id:\"minecraft:bow\",count:1}},drop_chances:{head:1.0f},active_effects:[{id:\"minecraft:speed\",duration:-1}]}",
]
ENTITY_PATHS = {"stack": ["Passengers[0].id", "Passengers[0].Passengers[0].id"], "rider": ["id", "Tags"], "leashed": ["leash"],
                "brain": ["Brain", "attributes", "VillagerData", "Gossips", "Health"], "gear": ["equipment", "drop_chances", "active_effects"]}


def start(perf, kind, workdir, props=None, cfg=None):
    if kind == "vanilla":
        return perf.Server("vanilla", workdir, seed=P.SEED, jvm=["-Xmx1g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=3, sd=3,
                           props=dict({"sync-chunk-writes": "true", "spawn-protection": "0", "online-mode": "false"}, **(props or {})))
    return perf.Server("pumpkin", workdir, seed=P.SEED, vd=3, sd=3, extra_cfg=cfg)


def ask(srv, cmd):
    return [so.clean(line) for line in so.console(srv, cmd)]


def persistence(perf, kind, base):
    r = {}
    srv = start(perf, kind, base)
    try:
        srv.ready(300)
        ask(srv, "forceload add 0 0 15 15")
        ask(srv, "fill 0 249 0 15 249 15 stone")
        time.sleep(1)
        for c in BARS + ENTITIES:
            r[f"setup_{len(r)}"] = ask(srv, c)
        r = {}
        time.sleep(1)

        def facts(prefix):
            for c in BAR_QUERIES:
                r[f"{prefix}prog05 {c}"] = ask(srv, c)
            for tag, paths in ENTITY_PATHS.items():
                for path in paths:
                    flat = P.snbt_flat(ask(srv, f"data get entity @e[tag={tag},limit=1] {path}"))
                    r[f"{prefix}pers04 {tag} {path}"] = _by_id(flat) if path == "attributes" else flat

        facts("before ")
        srv.cmd("save-all flush")
        time.sleep(3)
        srv.cmd("stop")
        srv.p.wait(timeout=120)
        srv = so._restart(perf, kind, srv)
        srv.ready(300)
        P.wait_loaded(srv, [(2, 250, 2)])
        time.sleep(3)
        facts("after ")
    finally:
        _stop(srv)
    return r


def _by_id(flat):
    """A flattened `[{id:..}, ..]` list renumbered in id order. Vanilla `AttributeMap` saves from an `Object2ObjectOpenHashMap`
    keyed by `Holder.Reference`, which has identity hashing: its list order changes from one JVM run to the next."""
    if not isinstance(flat, dict) or "#len" not in flat:
        return flat
    groups = {}
    for k, v in flat.items():
        if k.startswith("[") and "]" in k:
            i = k[1:k.index("]")]
            groups.setdefault(i, {})[k[k.index("]") + 1:]] = v
    order = sorted(groups, key=lambda i: str(groups[i].get(".id")))
    out = {"#len": flat["#len"]}
    for n, i in enumerate(order):
        for rest, v in groups[i].items():
            out[f"[{n}]{rest}"] = v
    return out


def _bars(bot, fold=False):
    """[progress, color, overlay, flags] hex of every boss bar `add` the bot received (progress rounded to one decimal).
    `fold=True` (one bar only): later progress updates replace the add's progress, i.e. the bar as the client shows it at the
    end of the wait. The dragon bar needs it: after a restart vanilla adds the bar with the default progress 1.0 when the
    player is seen before the loaded dragon's first tick (`EndDragonFight.updateDragon`) and corrects it with an update
    (4 vanilla runs of the unfolded check: 3 x 1.0, 1 x 0.7)."""
    out = []
    for _, name, d, _raw in list(bot.log):
        if name == "boss_event" and d.get("action") == 0:
            style = d["style"]
            out.append((round(struct.unpack(">f", bytes.fromhex(style[:8]))[0], 1), style[8:]))
        elif fold and name == "boss_event" and d.get("action") == 2 and len(out) == 1:
            out[0] = (round(d["progress"], 1), out[0][1])
    return sorted(out)


def dragon_bar(perf, kind, base):
    """PROG-05: the dragon fight's boss bar (and the dragon's health on it) across a restart."""
    r = {}
    srv = start(perf, kind, base)
    try:
        srv.ready(300)
        for phase in ("before", "after"):
            bot = Bot("Pbar").connect("127.0.0.1", srv.port, timeout=120)
            ask(srv, "gamemode creative Pbar")
            if phase == "before":
                ask(srv, "execute in minecraft:the_end run tp Pbar 0 100 40")
                time.sleep(15)
                ask(srv, "execute in minecraft:the_end run kill @e[type=end_crystal]")
                time.sleep(3)
                merged = ask(srv, "execute in minecraft:the_end run data merge entity @e[type=ender_dragon,limit=1] {Health:140.0f}")
                print(f"  [{kind}] dragon health merge: {merged}")
                time.sleep(3)
                bot.close()
                time.sleep(2)
                bot = Bot("Pbar").connect("127.0.0.1", srv.port, timeout=120)
            time.sleep(8)
            # the bar shows the dragon's health once the saved dragon is loaded and ticks (the arena ticket loads 19x19
            # chunks first): on a busy machine that took more than 8 s after the restart (Pumpkin 1.0, 2026-12-14), so wait for it
            for _ in range(60):
                if any(pr < 1.0 for pr, _style in _bars(bot, fold=True)):
                    break
                time.sleep(1)
            r[f"{phase} prog05 dragon bar"] = _bars(bot, fold=True)
            r[f"{phase} prog05 dragon bar present"] = bool(_bars(bot))
            bot.close()
            if phase == "before":
                srv.cmd("save-all flush")
                time.sleep(3)
                srv.cmd("stop")
                srv.p.wait(timeout=120)
                srv = so._restart(perf, kind, srv)
                srv.ready(300)
        if kind == "vanilla" and not r["before prog05 dragon bar present"]:
            r["prog05 vacuous_failure"] = "vanilla showed no dragon bar"
    except BaseException as e:  # noqa: BLE001
        r["prog05 dragon _failure"] = f"{type(e).__name__}: {e}"
    finally:
        _stop(srv)
    return r


RAID_SETUP = ["forceload add -48 -48 47 47", "fill -40 199 -40 40 199 40 stone", "time set 6000", "difficulty normal",
              "setblock 0 200 3 bell[attachment=floor,facing=north]"]
for _i, (_blk, _prof, _x) in enumerate((("composter", "farmer", 3), ("lectern", "librarian", -3), ("loom", "shepherd", 6),
                                        ("blast_furnace", "armorer", -6))):
    _bx = -12 + 8 * _i
    RAID_SETUP += [f"setblock {_x} 200 3 {_blk}", f"setblock {_bx} 200 12 red_bed[facing=south,part=foot]",
                   f"setblock {_bx} 200 13 red_bed[facing=south,part=head]",
                   f"summon villager {_x}.5 200 1.5 {{PersistenceRequired:1b,VillagerData:{{profession:\"minecraft:{_prof}\","
                   "level:1,type:\"minecraft:plains\"}}"]


def raid_bar(perf, kind, base):
    """PROG-05 / ENTITY-10: a running raid's boss bar across a restart (the raid is saved data; the bar comes back to the player
    when he rejoins). Bad Omen turns into Raid Omen for 600 ticks before the raid starts."""
    r = {}
    srv = start(perf, kind, base)
    try:
        srv.ready(300)
        for c in RAID_SETUP:
            ask(srv, c)
        for phase in ("before", "after"):
            bot = Bot("Praid").connect("127.0.0.1", srv.port, timeout=120)
            if phase == "before":
                ask(srv, "gamemode creative Praid")
                ask(srv, "tp Praid 0.5 200 -1.5")
                time.sleep(10)
                ask(srv, "effect give Praid minecraft:bad_omen 200 1 true")
                time.sleep(50)
                bot.close()
                time.sleep(2)
                bot = Bot("Praid").connect("127.0.0.1", srv.port, timeout=120)
            time.sleep(8)
            # colour, overlay and flags of the bar; its progress only as "a valid fraction": it is the raiders' health sum at
            # the moment of the join, which depends on where the wave spawned and what hurt it (D1 / D192; five vanilla runs
            # gave 1.0, 1.0, 1.0 then 0.9, and 0.8)
            r[f"{phase} prog05 raid bar"] = [[0.0 <= pr <= 1.0, style] for pr, style in _bars(bot)]
            r[f"{phase} prog05 raid bar present"] = bool(_bars(bot))
            bot.close()
            if phase == "before":
                srv.cmd("save-all flush")
                time.sleep(3)
                srv.cmd("stop")
                srv.p.wait(timeout=120)
                srv = so._restart(perf, kind, srv)
                srv.ready(300)
        if kind == "vanilla" and not r["before prog05 raid bar present"]:
            r["prog05 raid vacuous_failure"] = "vanilla showed no raid bar"
    except BaseException as e:  # noqa: BLE001
        r["prog05 raid _failure"] = f"{type(e).__name__}: {e}"
    finally:
        _stop(srv)
    return r


def _stop(srv):
    try:
        srv.stop()
    except Exception:  # noqa: BLE001
        pass


def status(port):
    """Server list ping: the status JSON reduced to description and player limit (version name and favicon are not compared)."""
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=15) as s:
            f = Framer(s)
            f.write(0, W().varint(PROTOCOL).string("127.0.0.1").u16(port).varint(1).bytes())
            f.write(0)
            _, payload = f.read()
        i = 0
        while payload[i] & 0x80:
            i += 1
        j = json.loads(payload[i + 1:].decode())
        d = j.get("description")
        return {"text": d if isinstance(d, str) else d.get("text"), "max": j.get("players", {}).get("max")}
    except (OSError, ValueError, ConnectionError) as e:
        return f"<no status: {type(e).__name__}>"


# name -> (server.properties, pumpkin.toml)
CONFIGS = {
    "defaults": ({}, {}),
    "hard_creative": ({"difficulty": "hard", "gamemode": "creative", "motd": "scn motd", "max-players": "7"},
                      {("", "default_difficulty"): '"Hard"', ("", "default_gamemode"): '"Creative"',
                       ("networking.java", "motd"): '"scn motd"', ("networking.java", "max_players"): "7"}),
    # perf.Server's own player limits differ (vanilla 100, pumpkin 200): both sides get the same explicit value
    "peaceful_nostatus": ({"difficulty": "peaceful", "enable-status": "false", "force-gamemode": "true", "white-list": "true",
                           "max-players": "100"},
                          {("", "default_difficulty"): '"Peaceful"', ("networking.java", "enable_status"): "false",
                           ("", "force_gamemode"): "true", ("", "white_list"): "true", ("networking.java", "max_players"): "100"}),
}
CONFIG_QUERIES = ["difficulty", "defaultgamemode", "list", "whitelist list", "forceload query"]


def configs(perf, kind, base):
    r = {}
    for name, (props, cfg) in CONFIGS.items():
        if name == "defaults":   # perf.Server forces max-players on both sides: set the same explicit value
            props, cfg = {"max-players": "20", "motd": "d"}, {("networking.java", "max_players"): "20", ("networking.java", "motd"): '"d"'}
        srv = start(perf, kind, base / name, props, cfg)
        try:
            srv.ready(300)
            time.sleep(2)
            for c in CONFIG_QUERIES:
                r[f"ops04 {name} {c}"] = ask(srv, c)
            r[f"ops04 {name} status"] = status(srv.port)
        except BaseException as e:  # noqa: BLE001
            r[f"ops04 {name} _failure"] = f"{type(e).__name__}: {e}"
        finally:
            _stop(srv)
    return r


def side(perf, kind, base):
    r = persistence(perf, kind, base / "pers")
    r.update(dragon_bar(perf, kind, base / "dragon"))
    r.update(raid_bar(perf, kind, base / "raid"))
    r.update(configs(perf, kind, base))
    return r


def run(lab, fresh=False, show=8):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / NAME
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = json.loads(json.dumps(side(perf, "vanilla", out / "vanilla"), default=str))   # tuples -> lists, as when cached
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p = json.loads(json.dumps(side(perf, "pumpkin", out / "pumpkin"), default=str))
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True))
    keys = sorted(set(v) | set(p))
    bad = [k for k in keys if v.get(k) != p.get(k) or k.endswith("_failure") or (k.endswith("bar present") and not v.get(k))]
    for k in bad:
        print(f"  != {k}\n      vanilla: {json.dumps(v.get(k))[:300]}\n      pumpkin: {json.dumps(p.get(k))[:300]}")
    for row in ("prog05", "pers04", "ops04"):
        n = sum(row in k for k in bad)
        print(f"  {row}: " + ("ok" if not n else f"{n} mismatch(es)"))
    print(f"[{NAME}] {len(keys)} checks, {len(bad)} mismatches")
    return {"cases": len(keys), "mismatches": len(bad)}
