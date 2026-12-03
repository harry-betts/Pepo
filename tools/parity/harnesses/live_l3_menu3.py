"""Live L3 menu scenarios 3 (vanilla 26.3 server vs Pumpkin, bot): MENU-08 edit packets of block editors
(`set_command_block`, `set_beacon`, `set_jigsaw_block`, `set_structure_block`, `edit_book`, crafter slot toggles): validation,
permission checks and the resulting block state / block entity data."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
import live_lib as L  # noqa: E402
import live_blocks2 as B  # noqa: E402
import live_misc2 as M  # noqa: E402
from live_l2_mobs_a import dash  # noqa: E402

NAME = "live_l3_menu3"
AREA = "L3 block editor edit packets (live, bot)"
SERVER_PROPS = {"enable-command-block": "true", "broadcast-console-to-ops": "false"}
RULES = dict(difficulty="normal", time=6000, command_blocks_work=True, send_command_feedback=False)
floor = B.floor


def _w():
    from proto import W
    return W()


def menu08_command_block(S):
    """MENU-08: `set_command_block` from (A) an operator in creative, (B) a creative player without operator rights and (C) an operator
    in survival (rejected: needs `canUseGameMasterBlocks`). A sets a redstone impulse block, a conditional chain block with track-output
    off/on and an automatic repeating block (runs `scoreboard players add`), then changes the mode of the same block twice.
    Compared: block state per tick, the block entity fields (`Command`, `auto`, `conditional`, `TrackOutput`) through probes, the
    scoreboard counter and the block entity packets."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Ca", 0.5, 0, 0.5, gamemode="creative")
    b = S.bot("Cb", 1.5, 0, 0.5, gamemode="creative")
    c = S.bot("Cc", 2.5, 0, 0.5, gamemode="survival")
    S.cmd("op {bot:Ca}", tick=1)
    S.cmd("op {bot:Cc}", tick=1)
    S.setup.append("scoreboard objectives add cbn dummy")
    spots = [(0, 0, 3, "command_block[facing=up,conditional=false]"), (1, 0, 3, "chain_command_block[facing=up,conditional=false]"),
             (2, 0, 3, "repeating_command_block[facing=up,conditional=false]"), (3, 0, 3, "command_block[facing=up,conditional=false]"),
             (4, 0, 3, "command_block[facing=up,conditional=false]")]
    for x, y, z, st in spots:
        S.block(x, y, z, st)

    def cb(bot, tick, p, cmd, mode, flags):
        X, Y, Z = S.abs(*p)
        S.at(tick, lambda T: T.bot(bot).send("set_command_block", _w().blockpos(X, Y, Z).string(cmd).varint(mode).u8(flags).bytes()))

    cb(a, 4, (0, 0, 3), "scoreboard players add #imp cbn 1", 2, 0)                     # impulse
    cb(a, 5, (1, 0, 3), "scoreboard players add #chain cbn 1", 0, 2 | 1)                # chain, conditional, track output
    cb(a, 6, (2, 0, 3), "scoreboard players add #rep cbn 1", 1, 4)                      # repeating, automatic
    cb(b, 7, (3, 0, 3), "scoreboard players add #nop cbn 1", 1, 4)                      # no operator rights
    cb(c, 8, (4, 0, 3), "scoreboard players add #nos cbn 1", 1, 4)                      # operator, survival
    cb(a, 12, (2, 0, 3), "scoreboard players add #rep2 cbn 1", 2, 0)                    # repeating -> impulse
    cb(a, 14, (0, 0, 3), "say second", 0, 0)                                            # impulse -> chain
    cb(a, 15, (1, 0, 3), "", 1, 1)                                                      # empty command, repeating
    cb(a, 16, (0, 0, 3), "x" * 300, 2, 0)                                               # long command
    ps = [M.probe(S, i) for i in range(14)]
    n = 0
    for p, pat in [((0, 0, 3), "{Command:\"say second\",auto:0b}"), ((0, 0, 3), "{auto:0b}"), ((1, 0, 3), "{TrackOutput:1b,auto:0b}"),
                   ((1, 0, 3), "{Command:\"\"}"), ((2, 0, 3), "{auto:0b,Command:\"scoreboard players add #rep2 cbn 1\"}"),
                   ((2, 0, 3), "{auto:1b}"), ((3, 0, 3), "{Command:\"\"}"), ((4, 0, 3), "{Command:\"\"}"), ((3, 0, 3), "{auto:1b}"),
                   ((0, 0, 3), "{TrackOutput:1b}"), ((1, 0, 3), "{conditional:1b}")]:
        X, Y, Z = S.abs(*p)
        # round 28: value lives in Rotation[1], not AbsorptionAmount (mobs clamp absorption on a periodic tick, see l2_player_game_net.py)
        S.cmd(f"execute store success entity {M.U(ps[n])} Rotation[1] float 1 if data block {X} {Y} {Z} {pat}", tick=20)
        S.record(ps[n], "Rotation[1]", mode="final")
        n += 1
    for nm in ("#imp", "#chain", "#rep", "#rep2", "#nop", "#nos"):
        pass
    S.cmd("execute store result entity %s Rotation[1] float 1 run scoreboard players get #rep cbn" % M.U(ps[11]), tick=20)
    S.record(ps[11], "Rotation[1]", mode="final")
    S.cmd("execute store result entity %s Rotation[1] float 1 run scoreboard players get #rep2 cbn" % M.U(ps[12]), tick=20)
    S.record(ps[12], "Rotation[1]", mode="final")
    S.cmd("execute store result entity %s Rotation[1] float 1 run scoreboard players get #nop cbn" % M.U(ps[13]), tick=20)
    S.record(ps[13], "Rotation[1]", mode="final")
    for x in range(5):
        S.watch(a, None, S.blk(x, 0, 3), mode="tick")
    S.watch(a, None, events=("block_entity_data",), event_ignore=("state",))


def menu08_jigsaw_structure(S):
    """MENU-08: `set_jigsaw_block` (name, target, pool, final state, joint, priorities) and `set_structure_block` (`UPDATE_DATA` with every
    field, clamped offsets / sizes, an invalid name, a `LOAD_AREA` of a missing structure, a `SAVE_AREA` with size 0, a mode change) from
    an operator in creative, and the same packets from a creative player without operator rights (ignored). Compared: the block entity
    packets (decoded NBT) and the client messages."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Ja", 0.5, 0, 0.5, gamemode="creative")
    b = S.bot("Jb", 1.5, 0, 0.5, gamemode="creative")
    S.cmd("op {bot:Ja}", tick=1)
    S.block(0, 0, 3, "jigsaw[orientation=up_south]")
    S.block(2, 0, 3, "structure_block[mode=save]")
    S.block(4, 0, 3, "structure_block[mode=save]")

    def jig(bot, tick, p, name, target, pool, final, joint, sel, plc):
        X, Y, Z = S.abs(*p)
        S.at(tick, lambda T: T.bot(bot).send("set_jigsaw_block", _w().blockpos(X, Y, Z).string(name).string(target).string(pool).string(final).string(joint).varint(sel).varint(plc).bytes()))

    def sb(bot, tick, p, action, mode, name, off, size, mirror, rot, meta, integ, seed, flags):
        X, Y, Z = S.abs(*p)

        def go(T):
            w = _w().blockpos(X, Y, Z).varint(action).varint(mode).string(name)
            for v in off:
                w.u8(v & 0xFF)
            for v in size:
                w.u8(v & 0xFF)
            w.varint(mirror).varint(rot).string(meta).f32(integ).varlong(seed).u8(flags)
            T.bot(bot).send("set_structure_block", w.bytes())
        S.at(tick, go)

    jig(a, 4, (0, 0, 3), "pump:a", "pump:b", "minecraft:empty", "minecraft:stone", "rollable", 3, 5)
    jig(b, 5, (0, 0, 3), "no:no", "no:no", "minecraft:empty", "minecraft:dirt", "aligned", 1, 1)
    jig(a, 6, (0, 0, 3), "minecraft:empty", "minecraft:empty", "minecraft:village/plains/houses", "minecraft:chest[facing=north]", "bogus", -4, 100)
    jig(a, 7, (1, 0, 3), "pump:a", "pump:b", "minecraft:empty", "minecraft:air", "aligned", 0, 0)    # not a jigsaw
    sb(a, 9, (2, 0, 3), 0, 0, "pump:t1", (1, 2, 3), (4, 5, 6), 1, 1, "meta", 0.5, 77, 7)
    sb(b, 10, (2, 0, 3), 0, 1, "ignored", (9, 9, 9), (9, 9, 9), 2, 2, "no", 1.0, 5, 0)
    sb(a, 11, (2, 0, 3), 0, 0, "pump:t1", (100, -100, 127), (200, 255, 49), 2, 3, "m2", 2.5, -1, 8)
    sb(a, 12, (2, 0, 3), 0, 0, "Bad Name!", (0, 0, 0), (1, 1, 1), 0, 0, "", -3.0, 0, 0)
    sb(a, 13, (2, 0, 3), 2, 1, "pump:missing", (0, 0, 0), (3, 3, 3), 0, 0, "", 1.0, 0, 0)         # LOAD_AREA, missing structure
    sb(a, 14, (4, 0, 3), 1, 0, "pump:empty", (0, 0, 0), (0, 0, 0), 0, 0, "", 1.0, 0, 0)         # SAVE_AREA with size 0
    sb(a, 15, (4, 0, 3), 0, 3, "", (0, 0, 0), (0, 0, 0), 0, 0, "mydata", 1.0, 0, 0)             # DATA mode
    sb(a, 16, (4, 0, 3), 0, 2, "pump:t2", (0, 0, 0), (0, 0, 0), 0, 0, "", 1.0, 0, 0)            # CORNER mode
    S.watch(a, None, events=("block_entity_data", "system_chat"), event_ignore=("state",),
            event_known=[("commands.op.success", "D113: Pumpkin always relays console feedback (here the `/op` of the bot) to operators; the vanilla server runs with broadcast-console-to-ops=false"),
                         ("at tick 1: block_entity_data", "D198: Pumpkin's setup block entity packet arrives in tick 1, vanilla's in tick 0"),
                         ("chat.type.advancement.task", "D46: shared-run noise: the advancement of ANOTHER scenario's bot is broadcast to every player (timing differs per server, not related to the edit packets)"),
                         ("multiplayer.player.left", "D46: shared-run noise: another scenario's bot leaving is broadcast to every player")])
    for p in ((0, 0, 3), (2, 0, 3), (4, 0, 3)):
        S.watch(a, None, S.blk(*p), mode="final")


def menu08_beacon_crafter(S):
    """MENU-08: a beacon on a full level-1 iron pyramid: an operator-less player opens it, puts an iron ingot into the payment slot and
    `set_beacon` selects speed as primary effect (payment consumed, `primary_effect` stored); a second `set_beacon` without payment
    disconnects; the 80 tick pulse applies the effect. A crafter: `container_slot_state_changed` disables and re-enables grid slots
    (`disabled_slots`), including slot 9 (result) and a stale container id."""
    # The pyramid level is computed on a game time multiple of 80, at a different scenario tick on each server (the Pumpkin
    # world starts at the saved game time of the finished vanilla run). Every interaction therefore waits `T0` ticks: an
    # effect chosen while the level is still 0 is invalid and gets the player disconnected (both servers).
    T0 = 82
    S.rules(**RULES)
    floor(S)
    a = S.bot("Be", 0.5, 0, 0.5, gamemode="survival")
    S.fill(-1, -1, 2, 1, -1, 4, "iron_block")
    S.block(0, 0, 3, "beacon")
    S.block(3, 0, 3, "crafter[orientation=north_up,crafting=false,triggered=false]")
    B.give(S, a, "hotbar.0", "iron_ingot")
    B.give(S, a, "hotbar.1", "iron_ingot")
    B.use_on(S, a, T0 + 3, 0, 0, 3)
    S.at(T0 + 6, lambda T: T.bot(a).container_click(28, 0, 1))                                  # shift-click the ingot into the payment slot
    S.at(T0 + 8, lambda T: T.bot(a).send("set_beacon", _w().bool(True).varint(0).bool(False).bytes()))
    S.at(T0 + 12, lambda T: T.bot(a).close_container())
    B.use_on(S, a, T0 + 14, 3, 0, 3)

    def slot(T, s, state, cid=None):
        c = T.bot(a).open_container_id() if cid is None else cid
        T.bot(a).send("container_slot_state_changed", _w().varint(s).varint(c).bool(state).bytes())
    for i, (s, st) in enumerate([(3, False), (5, False), (3, True), (9, False), (0, False)]):
        S.at(T0 + 17 + i, lambda T, s=s, st=st: slot(T, s, st))
    S.at(T0 + 23, lambda T: slot(T, 8, False, 99))
    S.at(T0 + 25, lambda T: T.bot(a).close_container())
    # a second choice without a payment item: vanilla disconnects (`BeaconMenu.updateEffects` returns false)
    B.use_on(S, a, T0 + 99, 0, 0, 3)
    S.at(T0 + 102, lambda T: T.bot(a).send("set_beacon", _w().bool(True).varint(0).bool(False).bytes()))
    R200 = "D200 (draft): the 80 tick beacon pulse of the vanilla server never gave the bot the speed effect (probe: Levels and primary_effect equal on both servers at tick 100)"
    S.watch(a, None, "effects", known=R200)
    S.watch(a, None,
            events=("block_entity_data", "set_container_slot", "container_set_data", "update_mob_effect", "sound", "disconnect"), event_ignore=("state", "pitch", "seed"),
            event_shift=6,   # the 80 tick pulse (level update, activate sound) is 1-5 ticks apart per run (D174 family)
            event_known=[("at tick 1: block_entity_data", "D198: Pumpkin's setup block entity packet arrives in tick 1, vanilla's in tick 0"),
                         ("update_mob_effect", R200)])
    S.watch(a, None, "slot.0", mode="final")
    # probes: the beacon's `Levels` and whether `primary_effect` is stored, read by a command at tick 100 (zombie AbsorptionAmount)
    BX, BY, BZ = S.abs(0, 0, 3)
    for i, (tag, q) in enumerate((("lv", f"run data get block {BX} {BY} {BZ} Levels"), ("pe", f"if data block {BX} {BY} {BZ} primary_effect"))):
        z = S.summon("zombie", -12.5 + i, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pr_{tag}_{S.idx}")
        S.cmd("execute store result entity %s AbsorptionAmount float 1 %s" % (dash(z), q), tick=T0 + 100)
        S.record(z, "AbsorptionAmount", window=(T0 + 100, T0 + 101))
    for p in ((0, 0, 3), (3, 0, 3)):
        S.watch(a, None, S.blk(*p), mode="final")


SCENARIOS = [
    ("menu08_command_block", menu08_command_block, 24),
    ("menu08_jigsaw_structure", menu08_jigsaw_structure, 20),
    ("menu08_beacon_crafter", menu08_beacon_crafter, 187),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
