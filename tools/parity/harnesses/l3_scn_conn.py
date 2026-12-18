"""CONN-12a/b/c/e/g row scenarios beyond `l2_mv`, with a small Python client speaking the old protocol (packet ids from
`assets/multiversion/<version>.json.gz`):
  conn12a_kick_*     login of unsupported protocols on vanilla 26.3 and Pumpkin: the `login_disconnect` reason must be equal;
  conn12b_<v>_nocore a client that answers `select_known_packs` with nothing (it then needs full registry data), against the official
                     server of that version: per registry the entry names with / without data, and per registry the tag names and sizes;
  conn12<c|e|g>_<v>  play: the same console script (blocks with states, entities, items, effects, weather, titles) on both; the block
                     state, entity type, item and metadata bytes the old client receives (semantic remaps) and the packet kinds seen.
Run: python3 tools/parity/parity.py l3_scn_conn"""
import gzip
import importlib.util
import json
import socket
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
sys.path.insert(0, str(HERE.parents[1] / "multiversion"))
import lab  # noqa: E402
from proto import Buf, Framer, W, offline_uuid  # noqa: E402

NAME = "l3_scn_conn"
AREA = "older protocols: kick messages, configuration without the core pack, play remaps (vanilla vs Pumpkin)"
VERSIONS = [("26.3", "i"), ("26.2", "c"), ("26.1.2", "e"), ("1.21.11", "g")]
KICK = [47, 340, 753, 754, 773, 778, 100000]
CLIENT = "scncli"

SCRIPT = ["gamemode creative " + CLIENT, f"tp {CLIENT} 0.5 200 0.5"] + [
    f"setblock {i % 8} 199 {2 + i // 8} {b}" for i, b in enumerate((
        "stone", "oak_stairs[facing=east,half=top]", "redstone_wire[power=7]", "water[level=3]", "note_block[note=5]", "chest[facing=west]",
        "pale_oak_planks", "copper_bulb[lit=true]", "crafter", "vault", "deepslate_tile_wall", "oak_fence[east=true]",
        "snow[layers=5]", "furnace[lit=true]", "cherry_leaves[distance=3,persistent=true]", "tuff_brick_slab[type=top]"))
] + [f"summon {e} {2 + i} 200 6 {{NoAI:1b,Silent:1b}}" for i, e in enumerate(("pig", "zombie", "armor_stand", "villager", "wolf", "creeper"))] + [
    f"give {CLIENT} diamond_sword[enchantments={{sharpness:2}}]", f"give {CLIENT} potion[potion_contents={{potion:\"swiftness\"}}]",
    f"effect give {CLIENT} speed 30 1", "weather rain", f"title {CLIENT} title \"t\"", f"xp add {CLIENT} 3 levels", "time set 6000",
    f"particle flame 0 201 2", f"playsound minecraft:block.anvil.land block {CLIENT} 0.5 200 0.5"]
REMAPPED = ("block_update", "section_blocks_update", "add_entity", "set_entity_data", "container_set_slot", "set_player_inventory",
            "update_mob_effect", "level_particles", "sound", "set_title_text", "set_experience")


def mv_data(version):
    return json.loads(gzip.open(lab.ROOT / "assets" / "multiversion" / f"{version}.json.gz").read())


def mvbot():
    spec = importlib.util.spec_from_file_location("mv_server", lab.ROOT / "tools" / "multiversion" / "bot.py")
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def varint(b):
    return Buf(b).varint()


class Client:
    """Offline login and configuration; in play only keep-alive, ping, teleport and chunk batch are answered."""

    def __init__(self, port, data, core=True):
        self.p, self.core, self.protocol = data["packets"], core, data["protocol"]
        self.log = []
        self.state = "login"
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=60)
        self.f = Framer(self.sock)
        self.f.write(0, W().varint(data["protocol"]).string("127.0.0.1").u16(port).varint(2).bytes())
        self.send("hello", W().string(CLIENT).uuid(offline_uuid(CLIENT)).bytes())
        threading.Thread(target=self.loop, daemon=True).start()

    def send(self, name, payload=b""):
        self.f.write(self.p["serverbound"][self.state].index(name), payload)

    def loop(self):
        try:
            while True:
                pid, payload = self.f.read()
                state = self.state
                name = self.p["clientbound"][state][pid]
                self.log.append((state, name, payload))
                if name in ("login_compression", "setup_compression"):
                    pending_threshold = varint(payload)
                    if self.protocol < 778:   # 26.4: compression starts after login_acknowledged
                        self.f.threshold = pending_threshold
                elif name == "login_finished":
                    self.send("login_acknowledged")
                    if self.protocol >= 778:
                        if payload[-1] & 2:
                            self.f.threshold = pending_threshold
                    self.state = "configuration"
                    self.send("client_information", W().string("en_us").u8(2).varint(0).bool(True).u8(0x7F).varint(1)
                              .bool(False).bool(True).varint(0).bytes())
                elif name == "select_known_packs":
                    self.send("select_known_packs", payload if self.core else W().varint(0).bytes())
                elif name in ("keep_alive", "ping"):
                    self.send("keep_alive" if name == "keep_alive" else "pong", payload)
                elif name == "finish_configuration":
                    self.send("finish_configuration")
                    self.state = "play"
                elif name == "player_position":
                    b = Buf(payload)
                    tid = b.varint()
                    x, y, z = b.f64(), b.f64(), b.f64()
                    reply = W().varint(tid)
                    if self.protocol >= 777:     # 26.3 clients echo the position and rotation they accepted
                        b.f64(), b.f64(), b.f64()
                        reply = reply.f64(x).f64(y).f64(z).f32(b.f32()).f32(b.f32())
                    self.send("accept_teleportation", reply.bytes())
                    if "player_loaded" in self.p["serverbound"]["play"]:
                        self.send("player_loaded")
                    # Like a real client, report the position it now stands at: vanilla moves the player's chunk
                    # tracking (and so sends the chunks around a teleport target) only from client movement.
                    if self.protocol >= 777:     # 26.3 kicks a second position packet in the same server tick
                        wait = getattr(self, "_last_pos", 0.0) + 0.06 - time.time()
                        if wait > 0:
                            time.sleep(wait)
                        self._last_pos = time.time()
                    self.send("move_player_pos_rot", W().f64(x).f64(y).f64(z).f32(0.0).f32(0.0).u8(0).bytes())
                elif name == "chunk_batch_finished":
                    self.send("chunk_batch_received", W().f32(25.0).bytes())
        except Exception as e:  # noqa: BLE001
            if not getattr(self, "closing", False):   # our own close() is not the server closing the connection
                self.log.append((self.state, "_closed", repr(e).encode()))

    def close(self):
        self.closing = True
        self.sock.close()


def kick_reason(port, protocol):
    # The current protocol is admitted: both servers then wait for `hello` until their 30 s login timeout, so wait
    # less than that (a 30 s read raced the servers' own timeouts).
    wait = 10 if protocol == 778 else 30
    with socket.create_connection(("127.0.0.1", port), timeout=wait) as s:
        f = Framer(s)
        f.write(0, W().varint(protocol).string("127.0.0.1").u16(port).varint(2).bytes())
        try:
            pid, payload = f.read()
        except ConnectionError:
            return "<closed>"
        except TimeoutError:
            return f"<no reply in {wait} s>"
    b = Buf(payload)
    text = b.string()
    try:
        return pid, json.loads(text)
    except ValueError:
        return pid, text


def registries(log):
    """-> ({registry: [(entry, has data)]}, {registry: {tag: size}})."""
    regs, tags = {}, {}
    for state, name, payload in log:
        if state != "configuration":
            continue
        b = Buf(payload)
        if name == "registry_data":
            rid = b.string()
            entries = []
            for _ in range(b.varint()):
                key, has = b.string(), b.bool()
                if has:
                    b.nbt()
                entries.append((key, has))
            regs[rid] = entries
        elif name == "update_tags":
            for _ in range(b.varint()):
                rid = b.string()
                out = tags.setdefault(rid, {})
                for _ in range(b.varint()):
                    tag, n = b.string(), b.varint()
                    for _ in range(n):
                        b.varint()
                    out[tag] = n
    return regs, tags


def session(server, port, data, core, script):
    c = Client(port, data, core)
    try:
        end = time.time() + 90
        while time.time() < end and not any(n == "player_position" for _, n, _ in c.log):
            time.sleep(0.2)
        # Teleport first and give both servers time to send the chunks around the scripted cells: a setblock in a
        # chunk the client has not received yet reaches it inside the chunk, not as a block update.
        for cmd in script[:2]:
            server.cmd(cmd)
        if script:
            end = time.time() + 60
            while time.time() < end and not any(s == "play" and n == "level_chunk_with_light" and p[:8] == bytes(8)
                                                for s, n, p in list(c.log)):
                time.sleep(0.2)
        time.sleep(3 if script else 5)
        start = len(c.log)
        for cmd in script[2:]:
            server.cmd(cmd)
            time.sleep(0.25)
        time.sleep(2)
        return c.log, start
    finally:
        c.close()


SCRIPT_BLOCKS = {(i % 8, 199, 2 + i // 8) for i in range(16)}
SCRIPT_ENTITY_X = {2 + i for i in range(6)}


def remaps(log, start):
    """What the script produced, as the old client reads it. Everything else on the wire is world noise that differs between
    the two servers (terrain updates near spawn, ambient mobs), so only the scripted cells and mobs are compared:
      blocks: final block state per scripted cell (block_update and section_blocks_update);
      entities: per scripted mob, its type and position from add_entity and its synched data packets (entity ids and uuids
      are server-assigned, rotations random);
      the other kinds: multiset of payloads (slot ids and leading entity ids dropped, random sound pitch and seed dropped)."""
    out = {}
    blocks = {}
    ents = {}       # entity id -> (type, x, y, z)
    meta = {}       # entity id -> [payload after the id]
    for state, name, payload in log[start:]:
        if state != "play" or name not in REMAPPED:
            continue
        b = Buf(payload)
        if name == "block_update":
            pos = b.blockpos()
            if pos in SCRIPT_BLOCKS:
                blocks[pos] = b.varint()
            continue
        if name == "section_blocks_update":
            v = b.i64()
            sx, sz, sy = v >> 42, (v >> 20) & 0x3FFFFF, v & 0xFFFFF
            sz = sz - (1 << 22) if sz & (1 << 21) else sz
            sy = sy - (1 << 20) if sy & (1 << 19) else sy
            for _ in range(b.varint()):
                e = b.varlong()
                st, lp = e >> 12, e & 0xFFF
                pos = (sx * 16 + (lp >> 8), sy * 16 + (lp & 15), sz * 16 + ((lp >> 4) & 15))
                if pos in SCRIPT_BLOCKS:
                    blocks[pos] = st
            continue
        if name == "add_entity":
            eid = b.varint()
            b.uuid()
            typ = b.varint()
            x, y, z = b.f64(), b.f64(), b.f64()
            if int(x // 1) in SCRIPT_ENTITY_X and int(z // 1) == 6 and 195 <= y <= 205:
                ents[eid] = (typ, round(x, 3), round(y, 3), round(z, 3))
            continue
        if name == "set_entity_data":
            eid = b.varint()
            meta.setdefault(eid, []).append(b.rest().hex())
            continue
        if name == "update_mob_effect":
            b.varint()
        elif name == "container_set_slot":
            b.varint()
            b.varint()
        if name == "sound":
            mark = b.i
            if b.varint() == 0:
                b.string()
                if b.bool():
                    b.f32()
            b.varint()
            x, y, z = b.i32(), b.i32(), b.i32()
            b.i = mark
            if abs(x - 4) > 16 or abs(z - 4) > 16 or abs(y - 1600) > 32:
                continue              # not the scripted playsound at the player: world noise (splashes, mobs)
        body = b.rest()
        if name == "sound":
            body = body[:-12]         # random pitch and seed
        out.setdefault(name, []).append(body.hex())
    out = {k: sorted(v) for k, v in out.items()}
    out["blocks"] = sorted(blocks.items())
    out["entities"] = sorted(ents.values())
    out["entity_data"] = sorted((ents[e], m[0]) for e, m in meta.items() if e in ents)
    # Not compared: where chunk (0, 0) and the player's position went, relative to the script start (diagnostics).
    out["_chunk_events"] = [(i - start, n, Buf(p).i32(), Buf(p, 4).i32()) if n != "player_position" else (i - start, n)
                            for i, (s, n, p) in enumerate(log) if s == "play" and (
                                n == "player_position" or (n in ("level_chunk_with_light", "forget_level_chunk")
                                                           and len(p) >= 8 and p[:8] == bytes(8)))]
    return out


# Scenario names as printed by run(), with the rows they cover (tools/parity/raise_l3.py reads these docstrings).
def conn12a_kick_47():
    """CONN-12a: protocol 47 on vanilla 26.3 and Pumpkin gets the same login_disconnect reason."""

def conn12a_kick_340():
    """CONN-12a: protocol 340 on vanilla 26.3 and Pumpkin gets the same login_disconnect reason."""

def conn12a_kick_753():
    """CONN-12a: protocol 753 on vanilla 26.3 and Pumpkin gets the same login_disconnect reason."""

def conn12a_kick_754():
    """CONN-12a: protocol 754 on vanilla 26.3 and Pumpkin gets the same login_disconnect reason."""

def conn12a_kick_773():
    """CONN-12a: protocol 773 on vanilla 26.3 and Pumpkin gets the same login_disconnect reason."""

def conn12a_kick_778():
    """CONN-12a: protocol 778 on vanilla 26.4 and Pumpkin gets the same login_disconnect reason."""

def conn12a_kick_100000():
    """CONN-12a: protocol 100000 on vanilla 26.3 and Pumpkin gets the same login_disconnect reason."""

def conn12b_26_2_nocore():
    """CONN-12b: a 26.2 client without the core pack gets the same registry data entries and tags as from the official 26.2 server."""

def conn12b_26_1_2_nocore():
    """CONN-12b: a 26.1.2 client without the core pack gets the same registry data entries and tags as from the official 26.1.2 server."""

def conn12b_1_21_11_nocore():
    """CONN-12b: a 1.21.11 client without the core pack gets the same registry data entries and tags as from the official 1.21.11 server."""

def conn12c_26_2_remaps():
    """CONN-12c: the same console script on the official 26.2 server and Pumpkin; scripted block states, mobs and their metadata, items, effects, titles, xp and sound as the 26.2 client reads them."""

def conn12e_26_1_2_remaps():
    """CONN-12e: the same console script on the official 26.1.2 server and Pumpkin; scripted block states, mobs and their metadata, items, effects, titles, xp and sound as the 26.1.2 client reads them."""

def conn12g_1_21_11_remaps():
    """CONN-12g: the same console script on the official 1.21.11 server and Pumpkin; scripted block states, mobs and their metadata, items, effects, titles, xp and sound as the 1.21.11 client reads them."""


META_SIZE = {0: 1, 8: 1, 3: 4}     # serializer ids with the same meaning in 1.21.11..26.3: byte, boolean, float


def meta_items(hexs):
    """Items (index, serializer, value bytes as hex) of one set_entity_data body, or None for a serializer outside META_SIZE."""
    b, out = bytes.fromhex(hexs), []
    i = 0
    while i < len(b) and b[i] != 0xFF:
        idx, ser = b[i], b[i + 1]
        if ser not in META_SIZE:
            return None
        out.append(b[i:i + 2 + META_SIZE[ser]].hex())
        i += 2 + META_SIZE[ser]
    return out


def entity_data_diffs(vr, pr):
    """Every item of vanilla's spawn metadata of a scripted mob must be in Pumpkin's spawn metadata, byte for byte in the
    client's version (index, serializer id, value). Pumpkin's spawn packet also lists default-valued fields and orders
    them differently (D258); later updates (burning, damage) are timing and are not compared."""
    pd = {tuple(k): v for k, v in pr.get("entity_data", [])}
    out = []
    for k, v in vr.get("entity_data", []):
        k = tuple(k)
        if k not in pd:
            out.append(f"entity_data {k}: no spawn metadata from pumpkin")
            continue
        items = meta_items(v)
        missing = [x for x in items if x not in pd[k]] if items is not None else ([] if v == pd[k] else [v])
        if missing:
            out.append(f"entity_data {k}: vanilla items {missing} not in pumpkin's {pd[k]}")
    return out


def report(case, diffs, show):
    print(f"  {case}: " + ("ok" if not diffs else f"{len(diffs)} mismatch(es)"))
    for d in diffs[:show]:
        print(f"      {d[:300]}")
    return 1 if diffs else 0


def run(lab_, fresh=False, show=8):
    M = mvbot()
    work = lab.LOCAL / NAME
    cases = bad = 0
    ports = {s: lab.free_port() for s in ("v", "p")}
    servers = {"v": M.vanilla_server("26.4", work / "kick-v", ports["v"]), "p": M.pumpkin_server(work / "kick-p", ports["p"])}
    try:
        for proto in KICK:
            a, b = (kick_reason(ports[s], proto) for s in ("v", "p"))
            cases += 1
            bad += report(f"conn12a_kick_{proto}", [] if a == b else [f"vanilla {a} pumpkin {b}"], show)
    finally:
        for s in servers.values():
            s.stop()
    for version, letter in VERSIONS:
        data = mv_data(version)
        got = {}
        for side in ("v", "p"):
            port = lab.free_port()
            d = work / f"{version}-{side}"
            srv = M.vanilla_server(version, d, port) if side == "v" else M.pumpkin_server(d, port)
            try:
                nocore, _ = session(srv, port, data, False, [])
                log, start = session(srv, port, data, True, SCRIPT)
                got[side] = (registries(nocore), remaps(log, start), {n for s, n, _ in log if s == "play"},
                             [x for x in nocore + log if x[1] == "_closed"][:1])
            finally:
                srv.stop()
                (d / "harness-server.log").write_text("".join(getattr(srv, "log", [])))
        (va, vt), vr, vk, _ = got["v"]
        (pa, pt), pr, pk, closed = got["p"]
        tag = version.replace(".", "_")
        diffs = [f"{r}: vanilla {va.get(r, [])[:5]} pumpkin {pa.get(r, [])[:5]}" for r in sorted(set(va) | set(pa)) if va.get(r) != pa.get(r)]
        diffs += [f"tags {r}: {sorted(set(vt.get(r, {}).items()) ^ set(pt.get(r, {}).items()))[:6]}"
                  for r in sorted(set(vt) | set(pt)) if vt.get(r) != pt.get(r)]
        cases += 2
        bad += report(f"conn12b_{tag}_nocore", diffs, show)
        kinds = [k for k in REMAPPED if k not in ("block_update", "section_blocks_update", "add_entity", "set_entity_data")]
        diffs = [f"{k}: only vanilla {sorted(set(map(str, vr.get(k, []))) - set(map(str, pr.get(k, []))))[:3]} "
                 f"only pumpkin {sorted(set(map(str, pr.get(k, []))) - set(map(str, vr.get(k, []))))[:3]}"
                 for k in kinds + ["blocks", "entities"] if vr.get(k) != pr.get(k)]
        diffs += entity_data_diffs(vr, pr)
        if (vk - pk) & set(REMAPPED):
            diffs.append(f"remapped packet kinds never sent by pumpkin: {sorted((vk - pk) & set(REMAPPED))}")
        (work / f"{version}-remaps.json").write_text(json.dumps({"vanilla": vr, "pumpkin": pr}, indent=1, default=str))
        diffs += [f"pumpkin closed the connection: {x[2]}" for x in closed]
        bad += report(f"conn12{letter}_{tag}_remaps", diffs, show)
    return {"cases": cases, "mismatches": bad}
