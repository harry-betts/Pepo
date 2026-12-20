"""Live connection / persistence smoke traces, round conn9 (L0 -> L1): offline-mode login (login_finished uuid/name),
play-state join sequence after a re-login (login packet fields, difficulty, abilities, held slot, command tree, first
position, chunk batch, packet order), server-initiated disconnects (`/kick`, wrong keep-alive id, duplicate login),
reconnect with the same name, block change batching (single block updates vs section updates), plugin channel
payloads (`minecraft:brand`, register/unregister/unknown channels sent by the client), player data round trip over a
disconnect/reconnect, entity NBT persistence over `save-all flush` and a forceload unload/reload cycle.
Same machinery and DSL as live_player/live_items/live_misc (`tools/parity/live_lib.py`, METHODS.md "Writing a live
scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`). Day, normal difficulty.

Re-login idiom: the scenario action `rejoin` closes (or keeps, for the duplicate-login case) the bot's connection and
connects a `ConnBot` with the same name; the new bot continues the old bot's packet log (same list) so the harness'
per-tick folding sees both sessions. `ConnBot` adds synthetic log entries (events) summarising the login/config/join
packets the stock bot does not log: `login_finished`, `custom_payload` (channel only; the brand string differs by
server name), `config_order`, `join_fields`, `join_core`, `join_order`. The pumpkin driver is stepped while joining."""
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
import live_lib as L  # noqa: E402
from client import Bot  # noqa: E402
from proto import CB_NAME, Buf, W  # noqa: E402

NAME = "live_conn"
AREA = "login/join sequence, disconnect and reconnect, block change batching, plugin channels, player/entity persistence (live vanilla vs Pumpkin, bot)"

RULES = dict(difficulty="normal", time=6000)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b"

# packets that are not part of the (comparable) join order: bulk data, per-entity traffic, measured values
NOISY = {"level_chunk_with_light", "light_update", "chunks_biomes", "keep_alive", "ping", "move_entity_pos",
         "move_entity_pos_rot", "move_entity_rot", "teleport_entity", "entity_position_sync", "add_entity",
         "remove_entities", "sound", "sound_entity", "set_entity_motion", "rotate_head", "set_equipment",
         "level_particles", "update_mob_effect", "block_update", "section_blocks_update", "award_stats",
         "forget_level_chunk", "set_entity_data", "update_attributes", "player_info_update", "bundle_delimiter",
         "block_entity_data", "set_time", "ticking_state", "ticking_step"}
# the join order named by CONN-04 (relative order of these only)
CORE = ("login", "change_difficulty", "player_abilities", "set_held_slot", "commands", "player_position",
        "chunk_batch_start")


def _collapse(names):
    out = []
    for n in names:
        if not out or out[-1] != n:
            out.append(n)
    return out


def _first_seen(names):
    out = []
    for n in names:
        if n not in out:
            out.append(n)
    return out


# ------------------------------------------------------------------------------------------------ bot with join summary
class ConnBot(Bot):
    """Bot that also logs synthetic summary events (see module docstring). Synthetic entries use the log layout
    `(mark, name, dict, 0)`; key names avoid those `live_lib.fold` rewrites (entity, item, collector, player)."""

    def __init__(self, name):
        super().__init__(name)
        self.cfg_names = []
        self.play_names = []
        self.fields = {}
        self.join_done = False

    def _syn(self, name, d):
        self.log.append((self.markv, name, d, 0))   # int raw: not re-decoded from a cache

    def _handle(self, pid, payload):
        st = self.state
        name = CB_NAME[st].get(pid, f"#{pid}")
        try:
            self._observe(st, name, payload)
        except Exception as e:  # noqa: BLE001 - a layout surprise must not kill the bot; it shows as an event
            self._syn("conn_observe_error", {"packet": name, "error": type(e).__name__})
        super()._handle(pid, payload)

    def _observe(self, st, name, payload):
        b = Buf(payload)
        if st == "login":
            if name == "login_finished":
                u = b.uuid()
                n = b.string()
                self._syn("login_finished", {"uuid": u, "name": n, "properties": b.varint()})
            return
        if st == "config":
            self.cfg_names.append(name)
            if name == "custom_payload":
                self._syn("custom_payload", {"channel": b.string()})
            elif name == "finish_configuration":
                self._syn("config_order", {"names": _collapse(self.cfg_names)})
            return
        # play
        if self.join_done:
            if name == "custom_payload":
                self._syn("custom_payload", {"channel": b.string()})
            return
        if name == "login":
            self.play_names = []
            self.fields = {}
            self.fields["login"] = self._login(b)
        self.play_names.append(name)
        f = self.fields
        if name == "custom_payload":
            self._syn("custom_payload", {"channel": b.string()})
        elif name == "change_difficulty":
            f["difficulty"] = [b.u8(), b.bool()]
        elif name == "player_abilities":
            f["abilities"] = [b.u8(), round(b.f32(), 4), round(b.f32(), 4)]
        elif name == "set_held_slot":
            f["held"] = b.varint()
        elif name == "commands":
            f["has_commands"] = b.varint() > 0
        elif name == "recipe_book_add":
            f["has_recipes"] = b.varint() > 0
        elif name == "player_position":
            b.varint()
            f["first_position"] = [round(b.f64(), 3), round(b.f64(), 3), round(b.f64(), 3)]
            b.f64(); b.f64(); b.f64()
            f["first_rotation"] = [round(b.f32(), 2), round(b.f32(), 2)]
        elif name == "set_default_spawn_position":
            f["spawn"] = [b.string(), list(b.blockpos())]
        elif name == "game_event":
            f.setdefault("game_events", []).append([b.u8(), round(b.f32(), 3)])
        elif name == "set_chunk_cache_center":
            f["chunk_center"] = [b.varint(), b.varint()]
        elif name == "level_chunk_with_light":
            f["chunks_sent"] = True
        elif name == "chunk_batch_finished":
            f["chunk_batch_size_positive"] = b.varint() > 0
            self.join_done = True
            seq = [n for n in self.play_names if n not in NOISY]
            self._syn("join_fields", dict(f))
            self._syn("join_order", {"names": _first_seen(seq)})
            # probe: the same list in short chunks (the report truncates long events), watched only by l2_player_game_net
            fs = _first_seen(seq)
            for i in range(0, len(fs), 5):
                self._syn("join_order_%d" % (i // 5), {"names": fs[i:i + 5]})
            self._syn("join_core", {"names": [n for n in _first_seen(self.play_names) if n in CORE]})

    @staticmethod
    def _login(b):
        """Stable fields of the login packet (entity id, seed, registry id and distances are server specific)."""
        out = {}
        try:
            b.i32()
            out["hardcore"] = b.bool()
            out["levels"] = sorted(b.string() for _ in range(b.varint()))
            b.varint(); b.varint(); b.varint()
            out["reduced_debug"] = b.bool()
            out["show_death_screen"] = b.bool()
            out["limited_crafting"] = b.bool()
            b.varint()
            out["dimension"] = b.string()
            b.i64()
            out["gamemode"] = b.u8()
            out["previous_gamemode"] = b.i8()
            out["is_debug"] = b.bool()
            out["is_flat"] = b.bool()
            out["has_death_location"] = b.bool()
            if out["has_death_location"]:
                b.string(); b.blockpos()
            b.varint()
            out["sea_level"] = b.varint()
            out["secure_chat"] = b.bool()
        except Exception as e:  # noqa: BLE001
            out["parse_stopped"] = type(e).__name__
        return out


def tolerant(b):
    """A bot the server is about to disconnect: later sends (client_tick_end, the harness' stats round trip) are
    dropped instead of raising, and the stats round trip counts as answered."""
    orig = b.send

    def send(name, payload=b""):
        if b.closed:
            if name == "client_command":
                b.stats_seen += 1
            return
        try:
            orig(name, payload)
        except (ConnectionError, OSError):
            if name == "client_command":
                b.stats_seen += 1
    b.send = send


def _wait_gone(d, name):
    for _ in range(60):
        try:
            lines = d.feedback("list")
        except Exception:  # noqa: BLE001
            lines = []
        if not any(name in line for line in lines):
            break
        d.step(1)
        time.sleep(0.1)
    d.step(2)


def rejoin(T, h, close_old=True):
    """Re-login `h` with the same name. close_old=False keeps the old connection open (duplicate login: the server
    must kick it). The new bot continues the old bot's packet log and is registered in the run in its place."""
    run, d = T.run, T.run.d
    old = run.bots[h.label]
    if close_old:
        old.close()
        _wait_gone(d, h.label)
    nb = ConnBot(h.label)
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
    for _ in range(100):               # the chunk batch finishes while the server steps
        if nb.join_done:
            break
        d.step(1)
        time.sleep(0.05)
    time.sleep(0.3)
    d.settle_bot(nb)


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


# ------------------------------------------------------------------------------------------------ login / join
def conn_login_uuid(S):
    """CONN-02: offline-mode login. The bot logs out and in again under the same name: login_finished carries the
    name-derived (offline) uuid and the same name, the player entity keeps its UUID, the second bot sees the leave and
    join chat messages."""
    S.rules(**RULES)
    bot = S.bot("Lu", 0.5, 0, 0.5)
    obs = S.bot("Lo", 4.5, 0, 0.5)
    S.at(4, lambda T: rejoin(T, bot))
    S.record(bot, "UUID", "Pos", tol=1e-3)
    S.watch(bot, None, events=("login_finished",))
    S.watch(obs, None, events=("system_chat",))


def conn_join_fields(S):
    """CONN-04: after a re-login the join packets carry the same key fields: login packet (hardcore flag, dimension list,
    dimension, game mode, flat/debug flags, sea level, secure chat), difficulty, abilities, held slot, command tree
    present, recipe book present, first position/rotation (the restored saved position), spawn position, game events,
    chunk cache center, chunk batch sent."""
    S.rules(**RULES)
    bot = S.bot("Jf", 0.5, 0, 0.5, yaw=90)
    S.at(4, lambda T: rejoin(T, bot))
    S.watch(bot, None, events=("join_fields",))


def conn_join_core(S):
    """CONN-04: relative order of login, change_difficulty, player_abilities, set_held_slot, commands, player_position and
    chunk_batch_start in the join sequence after a re-login."""
    S.rules(**RULES)
    bot = S.bot("Jc", 0.5, 0, 0.5)
    S.at(4, lambda T: rejoin(T, bot))
    S.watch(bot, None, events=("join_core",))


def conn_join_order(S):
    """CONN-04/NET-06: the whole join sequence after a re-login (order of the distinct play packet names up to the first
    finished chunk batch, bulk/entity/measured packets left out) and the configuration-state packet order. Stricter than
    conn_join_core; a difference here with conn_join_core passing is ordering only."""
    S.rules(**RULES)
    bot = S.bot("Jo", 0.5, 0, 0.5)
    S.at(4, lambda T: rejoin(T, bot))
    S.watch(bot, None, events=("join_order", "config_order"))


# ------------------------------------------------------------------------------------------------ disconnects
def conn_keepalive_wrong_id(S):
    """CONN-05/NET-06: an unsolicited keep-alive with a wrong id makes the server disconnect the client (timeout
    message, same reason component), the second bot sees the player leave, and the same name can log in again."""
    S.rules(**RULES)
    bot = S.bot("Ka", 0.5, 0, 0.5)
    obs = S.bot("Kb", 4.5, 0, 0.5)

    def bad(T):
        b = T.bot(bot)
        tolerant(b)
        b.send("keep_alive", W().i64(0x1234567).bytes())
    S.at(4, bad)
    S.at(10, lambda T: rejoin(T, bot))
    S.record(bot, "UUID", "Pos", tol=1e-3, window=(11, 14))
    S.watch(bot, None, events=("disconnect", "login_finished"))
    S.watch(obs, None, events=("system_chat",))


def conn_kick_reconnect(S):
    """CONN-05/NET-06: `/kick <player> <reason>` sends the disconnect reason to the client, the second bot sees the leave
    message, and re-login with the same name works (join message seen by the second bot, same login_finished)."""
    S.rules(**RULES)
    bot = S.bot("Kk", 0.5, 0, 0.5)
    obs = S.bot("Ko", 4.5, 0, 0.5)

    def kick(T):
        tolerant(T.bot(bot))
        T.cmd("kick {bot:Kk} parity kick")
    S.at(4, kick)
    S.at(10, lambda T: rejoin(T, bot))
    S.record(bot, "UUID", "Pos", tol=1e-3, window=(11, 14))
    S.watch(bot, None, events=("disconnect", "login_finished"))
    S.watch(obs, None, events=("system_chat",))


def conn_dead_disconnect(S):
    """D80/D257: a player that is dead for more than 20 ticks (removed from the level on vanilla and Pumpkin) leaves while dead
    (kick at tick 34) and logs in again at tick 40. The observer sees the corpse vanish (tick ~29), the leave message and the
    join; Health of the new login is compared."""
    S.rules(**RULES, keep_inventory=True, respawn_radius=0)
    obs = S.bot("Do2", 4.5, 0, 0.5)
    bot = S.bot("Dd", 0.5, 0, 0.5)
    S.cmd("damage {bot:Dd} 100 minecraft:generic", tick=4)

    def kick(T):
        tolerant(T.bot(bot))
        T.cmd("kick {bot:Dd} parity kick")
    S.at(34, kick)
    S.at(40, lambda T: rejoin(T, bot))
    S.record(bot, "Health", "DeathTime", window=(41, 48))
    S.watch(bot, None, events=("disconnect", "login_finished"))
    S.watch(obs, bot, "present")
    S.watch(obs, None, events=("system_chat",))


def conn_credits_disconnect(S):
    """D100: a player that leaves the End by the exit portal and disconnects while the credits play (it is out of the level
    on vanilla and Pumpkin, only the connection stays): kick at tick 24, login again at tick 30. The player is saved where
    it was (End, at the portal), `seenCredits` is true, the observer sees the leave message and the join."""
    S.rules(**RULES, keep_inventory=True, respawn_radius=0)
    END = "execute in minecraft:the_end run "
    obs = S.bot("Cq", 4.5, 0, 0.5)
    bot = S.bot("Cd", 0.5, 0, 0.5)
    for t in (3, 8):
        S.cmd(f"{END}forceload add 0 0 15 15", tick=t)
        S.cmd(f"{END}fill 0 100 0 2 100 2 minecraft:end_portal", tick=t + 1)
    S.cmd(f"{END}tp {{bot:Cd}} 1.5 100 1.5", tick=12)
    S.every(13, 14, lambda T: T.bot(bot).move(dx=0.0))

    def kick(T):
        tolerant(T.bot(bot))
        T.cmd("kick {bot:Cd} parity kick")
    S.at(24, kick)
    S.at(30, lambda T: rejoin(T, bot))
    S.record(bot, "Dimension", "Pos", "seenCredits", tol=1e-3, window=(33, 38),
             known="a player that logs in standing inside the End exit portal is moved to its respawn point by vanilla at once; Pumpkin checks portal contact only when the player moves (saved data equal: End, portal position, seenCredits)")
    S.watch(bot, None, events=("disconnect", "login_finished"))
    S.watch(obs, None, events=("system_chat",))


def conn_dead_reconnect(S):
    """D80/D257: a player that leaves while the death screen is up before the 20 death ticks passed (kick at tick 10) logs in
    again at tick 14: the saved player is still dead, its DeathTime goes on and the observer sees it leave the level 20 death
    ticks after the death like vanilla. A reloaded player's DeathTime is one tick behind vanilla's (the login tick), hence the
    1 tick shift of the presence and the excluded DeathTime."""
    S.rules(**RULES, keep_inventory=True, respawn_radius=0)
    obs = S.bot("Dq", 4.5, 0, 0.5)
    bot = S.bot("Dr", 0.5, 0, 0.5)
    S.cmd("damage {bot:Dr} 100 minecraft:generic", tick=4)

    def kick(T):
        tolerant(T.bot(bot))
        T.cmd("kick {bot:Dr} parity kick")
    S.at(10, kick)
    S.at(14, lambda T: rejoin(T, bot))
    S.record(bot, "Health", mode="shift", shift=1)
    S.exclude(bot, "DeathTime", "a reloaded player's DeathTime is one tick behind vanilla's (the login tick)")
    S.watch(bot, None, events=("disconnect", "login_finished"))
    S.watch(obs, bot, "present", mode="shift", shift=1)
    S.watch(obs, None, events=("system_chat",))


def conn_duplicate_login(S):
    """CONN-02/CONN-05/NET-06: a second connection with the name of a logged-in player: the old connection is disconnected
    (duplicate-login reason), the new one logs in with the same uuid and takes over the player."""
    S.rules(**RULES)
    bot = S.bot("Dl", 0.5, 0, 0.5)
    obs = S.bot("Do", 4.5, 0, 0.5)

    def dup(T):
        tolerant(T.bot(bot))
        rejoin(T, bot, close_old=False)
    S.at(4, dup)
    S.record(bot, "UUID", "Pos", tol=1e-3, window=(5, 10))
    S.watch(bot, None, events=("disconnect", "login_finished"))
    S.watch(obs, None, events=("system_chat",))


# ------------------------------------------------------------------------------------------------ block updates
def conn_block_batching(S):
    """CONN-08: block changes seen by the client: a 3x2x3 fill inside one section arrives as one section_blocks_update
    (packet count compared, entry order is not), a single setblock as block_update, a fill across two sections as two
    section packets, an unchanged fill as nothing, a set-and-reset in one tick as a single update; the client's block
    states follow."""
    S.rules(**RULES)
    S.near_events = 24                 # terrain fluid ticks far from the arena (other scenarios' chunks) are noise
    bot = S.bot("Bb", 0.5, 0, 0.5)
    X, Y, Z = S.abs(2, 0, 4)
    S.cmd(f"fill {X} {Y} {Z} {X + 2} {Y + 1} {Z + 2} glass", tick=2)
    A = S.abs(6, 0, 4)
    S.cmd(f"setblock {A[0]} {A[1]} {A[2]} gold_block", tick=4)
    P = S.abs(-3, 7, 5)
    S.cmd(f"fill {P[0]} {P[1]} {P[2]} {P[0] + 1} {P[1] + 1} {P[2] + 1} stone", tick=6)
    S.cmd(f"fill {X} {Y} {Z} {X + 2} {Y + 1} {Z + 2} glass", tick=8)
    S.cmd(f"fill {X} {Y} {Z} {X + 2} {Y + 1} {Z + 2} air replace glass", tick=10)
    R = S.abs(0, 0, 8)
    S.cmd(f"setblock {R[0]} {R[1]} {R[2]} stone", tick=12)
    S.cmd(f"setblock {R[0]} {R[1]} {R[2]} air", tick=12)
    for dx in range(3):
        for dy in range(2):
            for dz in range(3):
                S.watch(bot, None, S.blk(2 + dx, dy, 4 + dz), mode="shift", shift=1)
    for dx in range(2):
        for dy in range(2):
            for dz in range(2):
                S.watch(bot, None, S.blk(-3 + dx, 7 + dy, 5 + dz), mode="shift", shift=1)
    S.watch(bot, None, S.blk(6, 0, 4), S.blk(0, 0, 8), mode="shift", shift=1,
            events=("block_update", "section_blocks_update"), event_shift=1, event_ignore=("blocks",))


# ------------------------------------------------------------------------------------------------ plugin channels
def conn_plugin_channels(S):
    """CONN-10/NET-06: custom payloads. After a re-login the server's `minecraft:brand` payload is present (channel
    compared, not the brand string), and the client's `minecraft:register`, `minecraft:brand`, `minecraft:unregister`
    and an unknown-channel payload are accepted without a disconnect (the player stays and keeps ticking)."""
    S.rules(**RULES)
    bot = S.bot("Pc", 0.5, 0, 0.5)
    S.at(3, lambda T: rejoin(T, bot))
    S.at(6, lambda T: T.bot(bot).send("custom_payload", W().string("minecraft:register").raw(b"parity:a\x00parity:b").bytes()))
    S.at(7, lambda T: T.bot(bot).send("custom_payload", W().string("minecraft:brand").string("parity-client").bytes()))
    S.at(8, lambda T: T.bot(bot).send("custom_payload", W().string("parity:unknown").raw(b"\x01\x02\x03").bytes()))
    S.at(9, lambda T: T.bot(bot).send("custom_payload", W().string("minecraft:unregister").raw(b"parity:a").bytes()))
    S.record(bot, "Health", "Pos", tol=1e-3)
    S.watch(bot, None, events=("custom_payload",))


# ------------------------------------------------------------------------------------------------ persistence
def pers_player_roundtrip(S):
    """PERS-03, SAVE-02: player data written on disconnect and read on re-login: inventory (hotbar, main, armor, offhand),
    ender chest, attribute bases, xp level, game mode and abilities, position, selected slot are the same after the
    bot logs out and in (state compared on the last tick, also between the servers)."""
    S.rules(**RULES)
    bot = S.bot("Pd", 0.5, 0, 0.5)
    n = "Pd"
    for slot, item in (("hotbar.0", "diamond_sword[enchantments={sharpness:3}]"), ("hotbar.4", "bread 9"),
                       ("inventory.5", "apple 12"), ("armor.head", "iron_helmet"), ("weapon.offhand", "shield"),
                       ("enderchest.3", "emerald 7"), ("enderchest.26", "stick 3")):
        S.cmd(f"item replace entity {{bot:{n}}} {slot} with {item}", tick=1)
    S.cmd(f"attribute {{bot:{n}}} minecraft:max_health base set 24", tick=1)
    S.cmd(f"attribute {{bot:{n}}} minecraft:movement_speed base set 0.12", tick=1)
    S.cmd(f"xp set {{bot:{n}}} 5 levels", tick=2)
    S.cmd(f"gamemode adventure {{bot:{n}}}", tick=2)
    S.at(3, lambda T: T.bot(bot).hotbar(4))
    S.at(5, lambda T: rejoin(T, bot))
    S.record(bot, "Inventory", "equipment", "EnderItems", "attributes", "XpLevel", "playerGameType", "abilities",
             "SelectedItemSlot", mode="final")
    S.record(bot, "Pos", tol=1e-3, mode="final")
    S.watch(bot, None, "slot.36", "slot.40", "slot.5", "held", mode="final")


def _reload_cycle(S, mob_nbt, etype, records, tag):
    """Summon `etype` 100 blocks away in its own force-loaded chunk, `save-all flush`, drop the forceload (the chunk and
    its entities unload) and force-load it again: the entity is read back from the saved chunk."""
    S.rules(**RULES)
    S.bot(tag, 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 100)
    S.setup.append(f"forceload add {X} {Z}")
    e = S.summon(etype, 0.5, 0, 100.5, mob_nbt, tick=1)
    S.cmd("save-all flush", tick=3)
    S.cmd(f"forceload remove {X} {Z}", tick=4)
    S.cmd("save-all flush", tick=8)
    S.cmd(f"forceload add {X} {Z}", tick=12)
    for r in records[0]:
        S.record(e, r, mode="tick", window=(1, 2), tol=1e-6)
    for r in records[1]:
        S.record(e, r, mode="final", tol=1e-6)
    return e


def pers_mob_nbt(S):
    """PERS-04: a zombie with custom NBT (name, tags, health, equipment, attribute base, effect, flags) read back
    after `save-all flush` and a forceload unload/reload of its chunk."""
    nbt = (NOAI + ',CustomName:\'"Zed"\',CustomNameVisible:1b,Tags:["pa","pb"],Health:7f,Invulnerable:1b,LeftHanded:1b,'
           'IsBaby:1b,CanBreakDoors:1b,Rotation:[90f,10f],Air:120s,'
           'equipment:{mainhand:{id:"minecraft:stick",count:2},head:{id:"minecraft:leather_helmet",count:1}},'
           'attributes:[{id:"minecraft:max_health",base:30d}],'
           'active_effects:[{id:"minecraft:speed",amplifier:1b,duration:100000,show_particles:0b}]')
    # a husk: a NoAI zombie in daylight burns at random (4% per tick) on both servers, which makes the helmet wear
    # and the fire flag unpredictable
    e = _reload_cycle(S, nbt, "husk", (("Pos", "Health", "CustomName"),
                                       ("Pos", "Rotation", "Health", "CustomName", "CustomNameVisible", "Tags", "Invulnerable",
                                        "LeftHanded", "IsBaby", "CanBreakDoors", "equipment", "attributes",
                                        "PersistenceRequired", "NoAI", "Silent", "NoGravity")), "Pm")
    # Pumpkin ticks an entity loaded from a chunk once in its load tick (one more air refill / effect tick than vanilla)
    S.record(e, "Air", "active_effects", mode="final", tol=1e-6, known="D59: entity loaded from a chunk is ticked in the load tick on Pumpkin")


def pers_armor_stand_nbt(S):
    """PERS-04: an armor stand with pose, size/arms/base-plate flags, disabled slots, name, tags and a helmet read
    back after `save-all flush` and a forceload unload/reload of its chunk."""
    nbt = ('NoGravity:1b,Invulnerable:1b,ShowArms:1b,Small:1b,NoBasePlate:1b,DisabledSlots:4144959,Rotation:[90f,0f],'
           'Pose:{Head:[10f,20f,30f],LeftArm:[0f,0f,45f]},CustomName:\'"Stand"\',Tags:["t1"],'
           'equipment:{head:{id:"minecraft:iron_helmet",count:1}}')
    _reload_cycle(S, nbt, "armor_stand", (("Pos", "Pose"),
                                          ("Pos", "Rotation", "Pose", "ShowArms", "Small", "NoBasePlate", "Marker",
                                           "Invisible", "DisabledSlots", "CustomName", "Tags", "equipment", "Invulnerable")), "Pa")


SCENARIOS = [
    ("conn_login_uuid", conn_login_uuid, 14),
    ("conn_join_fields", conn_join_fields, 12),
    ("conn_join_core", conn_join_core, 12),
    ("conn_join_order", conn_join_order, 12),
    ("conn_keepalive_wrong_id", conn_keepalive_wrong_id, 16),
    ("conn_kick_reconnect", conn_kick_reconnect, 16),
    ("conn_dead_disconnect", conn_dead_disconnect, 50),
    ("conn_dead_reconnect", conn_dead_reconnect, 34),
    ("conn_credits_disconnect", conn_credits_disconnect, 40),
    ("conn_duplicate_login", conn_duplicate_login, 12),
    ("conn_block_batching", conn_block_batching, 16),
    ("conn_plugin_channels", conn_plugin_channels, 14),
    ("pers_player_roundtrip", pers_player_roundtrip, 12),
    ("pers_mob_nbt", pers_mob_nbt, 24),
    ("pers_armor_stand_nbt", pers_armor_stand_nbt, 24),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
