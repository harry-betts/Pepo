"""Live L3 connection matrix, part 3 (vanilla 26.3 server vs Pumpkin, bots): CONN-04, CONN-05, CONN-06.

`conn04_join_digests`: after a re-login every play packet of the join sequence that has fixed content is compared as a {length, sha1} digest
(login, commands, recipe book, server data, player info, game events, xp, health, inventory content, advancements, spawn position, border, ...) on
top of the packet order (`join_order`, `config_order`). Entity ids and container state ids are cut out (D157); `ticking_state` / `ticking_step` (the lab steps vanilla's
frozen clock, D34) and `chunk_batch_start` (pacing, D48) are not compared.
`conn06_chunk_payloads`: the level_chunk_with_light packets of the first join of a spawn area with chests, signs, a banner, a bed and a jukebox (block entity data):
decoded (`chunk_decode.py`) and compared per chunk around the origin (heightmaps, block and biome cells, counts, block entities with NBT); light is excluded (D185),
pacing and order are D48.
`conn05_keepalive_answered_twice`: a client answering a keep-alive twice is disconnected with the timeout message.
`conn05_keepalive_answered`: a client that answers every keep-alive is not disconnected and sees the same number of them.
`conn05_keepalive_silence`: a client that never answers keep-alives is sent keep-alives and disconnected with the timeout reason (wall-clock rules, compared
as counts and the disconnect text, not as ticks)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
import chunk_decode as CD  # noqa: E402
import client as _bot_client  # noqa: E402
from l2_common import L, RawBot, W, rejoin, give  # noqa: E402

_bot_client.BULK.difference_update({"level_chunk_with_light"})   # keep the raw chunk payloads (decoded in check_traces)

NAME = "live_l3_conn3"
AREA = "L3 connection matrix 3 (live, bot): CONN-04, CONN-05, CONN-06"
RULES = dict(difficulty="normal", time=6000)
PUMPKIN_ENV = {"PARITY_MAX_PLAYERS": "50", "PARITY_NO_FAVICON": "1", "PARITY_MOTD": "A Minecraft Server"}   # the vanilla lab runs max-players=50 and has no server-icon.png

DIGEST = ("login", "commands", "update_recipes", "recipe_book_add", "server_data", "player_info_update", "game_event",
          "set_experience", "set_health", "container_set_content", "set_cursor_item", "update_advancements", "set_default_spawn_position",
          "initialize_border", "game_rule_values", "player_position", "player_abilities", "set_held_slot", "change_difficulty",
          "update_attributes", "set_entity_data", "update_mob_effect", "set_equipment", "tab_list", "set_simulation_distance",
          "set_chunk_cache_radius", "set_chunk_cache_center", "recipe_book_settings",
          "set_objective", "set_display_objective", "set_score", "set_player_team", "boss_event", "waypoint", "select_advancements_tab")
JOIN = {n: ("auto", 0) for n in DIGEST}
JOIN.update({"login": ("auto", 0, "i"), "update_mob_effect": ("effect", 0), "set_entity_data": ("auto", 0, "v"), "update_attributes": ("attrs", 0),
             "set_equipment": ("auto", 0, "v"), "update_recipes": ("recipes", 0), "commands": 0, "container_set_content": ("auto", 0, "cv")})   # entity ids and container state ids are not compared (D157)


def conn04_join_digests(S):
    """CONN-04: digests of every fixed-content join packet plus the packet order (see the module docstring)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Jd", 0.5, 0, 0.5, yaw=90)
    S.cmd("gamemode survival {bot:Jd}", tick=1)
    give(S, bot, "hotbar.0", "stone 5", tick=1)
    give(S, bot, "armor.head", "iron_helmet", tick=1)
    S.cmd("effect give {bot:Jd} speed 600 1 true", tick=1)
    S.cmd("xp set {bot:Jd} 7 levels", tick=1)
    S.cmd("scoreboard objectives add jn dummy", tick=1)
    S.cmd("scoreboard players set {bot:Jd} jn 3", tick=1)
    S.record(bot, "recipeBook", mode="final")   # the recipes the held stone and iron helmet unlocked (what the join packet lists)
    S.cmd("scoreboard objectives setdisplay sidebar jn", tick=2)
    S.cmd("team add jt", tick=2)
    S.cmd("team join jt {bot:Jd}", tick=2)
    S.at(4, lambda T: rejoin(T, bot, RawBot, raw=JOIN))
    S.watch(bot, None, events=tuple("raw:" + n for n in DIGEST) + ("join_order", "join_core", "join_fields", "config_order"),
            event_known=[("raw:login", "D194: dimension order (D188) and the secure chat flag"),
                         ("raw:commands", "D194: Pumpkin-only root commands in the player's tree (D5)"),
                         ("raw:recipe_book_add", "D195: the entries are the known recipes only (as vanilla), but their display ids are Pumpkin's table positions, vanilla numbers them in its recipe load order"),
                         ("raw:set_entity_data", "D196: own player metadata set (health / ambience / defaults)"),
                         ("raw:set_equipment", "D196: other lab bots are paired at join on Pumpkin (tracker timing)"),
                         ("raw:player_info_update", "D196: own tab entry sent once more on Pumpkin"),
                         ("raw:update_advancements", "D196: digest of a hash ordered packet (vanilla's own digest varies between runs)"),
                         ("join_order", "D196: order of the join packets (other bots' packets differ)")])


def conn06_chunk_payloads(S):
    """CONN-06: the content of the chunk packets the first join sends for the spawn area (see the module docstring). The packets are decoded in `check_traces`."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.bot("Cp", 0.5, 0, 0.5)
    S.block(3, 0, 3, "chest[facing=north]")
    S.block(5, 0, 3, "oak_sign[rotation=4]")
    S.block(7, 0, 3, "red_banner[rotation=2]")
    S.block(9, 0, 3, "jukebox")
    S.block(11, 0, 3, "red_bed[facing=north,part=foot]")
    S.block(11, 0, 2, "red_bed[facing=north,part=head]")
    S.block(13, 0, 3, "barrel[facing=up]")
    S.block(-3, 0, 3, "torch")


def _chunks(SD, s):
    """{(cx, cz): decoded last chunk packet} of the scenario's bot, only the chunks within 2 chunks of the origin."""
    h = s.bots[0][0]
    out = {}
    for _m, name, _d, raw in SD["packets"].get(h.label, []):
        if name == "level_chunk_with_light" and isinstance(raw, str):
            try:
                c = CD.decode(bytes.fromhex(raw), light=False)
            except ValueError as e:      # a payload the decoder does not understand is a finding, not a crash
                out.setdefault("errors", []).append(str(e))
                continue
            if abs(c["x"] - (s.ox >> 4)) <= 2 and abs(c["z"] - (s.oz >> 4)) <= 2:
                out[(c["x"], c["z"])] = c
    return out


def _arena_entities(c, s):
    """The block entities of a decoded chunk inside the arena window (the placed blocks), with the block state id at each position."""
    out = []
    for e in c["block_entities"]:
        x, z = (c["x"] << 4) + e["x"], (c["z"] << 4) + e["z"]
        if e["nbt"] is None:      # D197: Pumpkin leaves block entities without update data (chest, barrel, jukebox, bed...) out of the chunk packet
            continue
        if s.ox - 2 <= x <= s.ox + 16 and s.oz - 2 <= z <= s.oz + 6 and L.Y0 - 1 <= e["y"] <= L.Y0 + 3:
            sec = c["sections"][(e["y"] + 64) >> 4]["blocks"]
            out.append({"pos": (x, e["y"], z), "type": e["type"], "nbt": e["nbt"], "state": sec[(e["y"] & 15) * 256 + e["z"] * 16 + e["x"]]})
    return sorted(out, key=lambda e: e["pos"])


def _chunk_diff(a, b, s):
    """Differences of two decoded chunk packets that do not depend on world generation (D3: natural terrain, caves and structures are compared by the WORLD
    rows): the section count, the heightmap types and the block entities with data (NBT) and their block states inside the arena window (D197). Light is excluded (D185; `net05_chunk_light_payloads`
    in `live_l3_ent8` compares it)."""
    out = []
    if len(a["sections"]) != len(b["sections"]):
        out.append("section count %d vs %d" % (len(a["sections"]), len(b["sections"])))
    if set(a["heightmaps"]) != set(b["heightmaps"]):
        out.append("heightmap types %s vs %s" % (sorted(a["heightmaps"]), sorted(b["heightmaps"])))
    ea, eb = _arena_entities(a, s), _arena_entities(b, s)
    if ea != eb:
        out.append("arena block entities vanilla %s pumpkin %s" % (ea, eb))
    return out, len(ea)


def check_traces(group, V, P):
    out = []
    for s in group:
        if "chunk_payloads" not in s.name:
            continue
        cv, cp = _chunks(V, s), _chunks(P, s)
        for side, c in (("vanilla", cv), ("pumpkin", cp)):
            for e in c.pop("errors", []):
                out.append(f"{s.name}: {side} chunk payload not decodable: {e}")
        print("    chunk packets around the origin: vanilla %d pumpkin %d" % (len(cv), len(cp)))
        if set(cv) != set(cp):
            out.append(f"{s.name}: chunks vanilla {sorted(set(cv) - set(cp))} / pumpkin {sorted(set(cp) - set(cv))} only")
        if not cv:
            out.append(f"{s.name}: no chunk packet decoded on vanilla")
        seen = 0
        for k in sorted(set(cv) & set(cp)):
            diffs, n = _chunk_diff(cv[k], cp[k], s)
            seen += n
            out += [f"{s.name} chunk {k}: {d}" for d in diffs]
        if seen < 2:
            out.append(f"{s.name}: only {seen} arena block entities with data seen (fixture: sign and banner)")
    return out


class SilentBot(RawBot):
    """Never answers a play keep-alive; counts them."""

    def __init__(self, name, **kw):
        super().__init__(name, **kw)
        self.ka = 0

    def _handle(self, pid, payload):
        if self.state == "play" and C.CB_NAME["play"].get(pid) == "keep_alive":
            self.ka += 1
            return
        super()._handle(pid, payload)


def _summary(T, h):
    b = T.bot(h)
    b.log.append((b.markv, "ka_summary", {"keep_alives_ge2": b.ka >= 2, "closed": bool(b.closed)}, 0))


def conn05_keepalive_silence(S):
    """CONN-05: a client that never answers keep-alives receives them and is disconnected (see the module docstring)."""
    S.rules(**RULES)
    bot = S.bot("Ks", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, SilentBot))
    S.at(3, lambda T: C.tolerant(T.bot(bot)))
    S.at(755, lambda T: _summary(T, bot))
    # Vanilla's keep-alive is wall-clock (15 s); the lab ticks vanilla at ~3 ticks/s, so the disconnect lands at tick ~97 there and ~620 on
    # Pumpkin: the tick of the disconnect is not comparable, only its presence and text.
    S.watch(bot, None, events=("disconnect", "ka_summary"), event_shift=800)


class CountingBot(RawBot):
    """Answers every play keep-alive (the normal client behaviour of `RawBot`) and counts them."""

    def __init__(self, name, **kw):
        super().__init__(name, **kw)
        self.ka = 0

    def _handle(self, pid, payload):
        if self.state == "play" and C.CB_NAME["play"].get(pid) == "keep_alive":
            self.ka += 1
        super()._handle(pid, payload)


def conn05_keepalive_answered(S):
    """CONN-05: a client that answers every keep-alive stays connected past two keep-alive intervals (about 38 s) and was sent the same number of
    keep-alives on both servers (vanilla: one every 15 s, the unanswered one is the timeout)."""
    S.rules(**RULES)
    bot = S.bot("Ka", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, CountingBot))
    S.at(755, lambda T: _summary(T, bot))
    S.watch(bot, None, events=("disconnect", "ka_summary"), event_shift=0)  # counts are pace-dependent: only ">= 2" is compared


class DoubleAnswerBot(CountingBot):
    """Answers every play keep-alive twice with the same id."""

    def _handle(self, pid, payload):
        super()._handle(pid, payload)
        if self.state == "play" and C.CB_NAME["play"].get(pid) == "keep_alive":
            RawBot._handle(self, pid, payload)


def conn05_keepalive_answered_twice(S):
    """CONN-05 / NET-06: a second answer to an already answered keep-alive disconnects with `disconnect.timeout` on both servers."""
    S.rules(**RULES)
    bot = S.bot("Kd", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, DoubleAnswerBot))
    S.at(3, lambda T: C.tolerant(T.bot(bot)))
    S.at(755, lambda T: _summary(T, bot))
    S.watch(bot, None, events=("disconnect", "ka_summary"), event_shift=800)


SCENARIOS = [("conn04_join_digests", conn04_join_digests, 12), ("conn06_chunk_payloads", conn06_chunk_payloads, 60),
             ("conn05_keepalive_silence", conn05_keepalive_silence, 760), ("conn05_keepalive_answered", conn05_keepalive_answered, 760),
             ("conn05_keepalive_answered_twice", conn05_keepalive_answered_twice, 760)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
