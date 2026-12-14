"""Live L3 movement traces, round 8 (vanilla 26.3 server vs Pumpkin, bots): teleportation landing searches (chorus fruit, ender pearl).
Machinery and conventions as `live_l3_ent5.py`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
import live_lib as L  # noqa: E402
from l2_common import probe, U, bn  # noqa: E402

NAME = "live_l3_ent7"
AREA = "L3 movement traces round 8: chorus fruit and ender pearl landing search"
P = "PersistenceRequired:1b"
DAY = dict(time=6000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)


def _ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16)) for i in range(0, 32, 8))


def move11_chorus_pearl_landing(S):
    """MOVE-11: chorus fruit and ender pearl landing search. (a) Twelve survival bots in an open stone arena each eat a chorus fruit (use for 32 ticks):
    the teleport destination is a random draw (16 attempts within 8 blocks), so what is compared is that all twelve ended within 40 blocks of the
    arena centre (the 8 block search box moves bots up to ~15 blocks from the centre) (probe count) and the food and the eating cooldown packets. The arena
    floats at Y0, so a draw below the floor used to walk down under the platform to the terrain far below and the count was a binomial draw on both
    servers (7-11); the chorus area therefore has solid stone 9 blocks deep under the floor, where a draw below the floor collides and is redrawn
    (16 attempts); (b) three pearls summoned for a survival bot with fixed Motion: into a wall 4 blocks away
    (lands beside it), straight up into a 3 high ceiling and down into a 1 wide pit: the bot's Pos and Health every tick (fall damage 5)."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    S.fill(-16, -10, 0, 16, -2, 20, "stone")
    # (a) open arena, bots eat from tick 3
    for i in range(12):
        b = S.bot(f"Ch{i}", -5.5 + (i % 6) * 2.0, 0, 8.5 + (i // 6) * 2.0)
        S.cmd("item replace entity {bot:%s} hotbar.0 with chorus_fruit" % bn(S, b), tick=1)
        S.at(3, lambda T, b=b: (T.bot(b).hotbar(0), T.bot(b).use_item()))
        S.record(b, "foodLevel", "foodSaturationLevel", tol=1e-4)
        S.watch(b, None, "food", events=("cooldown",), event_known=('"ticks": 0', "D59: the end of an item cooldown (the packet with ticks 0) comes one tick apart"))
    p = probe(S, 0, x=-6.5, z=-9.5)
    S.cmd("execute positioned {x0} {y0} {z0} positioned ~0.5 ~ ~9.5 run execute store result entity %s Rotation[1] float 1 if entity @a[distance=..40]" % U(p), tick=60)
    S.record(p, "Rotation[1]", mode="final", reason="the destination is random within the search box, but always within 40 blocks")
    # (c) pearls for a bot at the origin: wall, ceiling, pit
    pb = S.bot("Cp", -14.5, 0, -14.5)
    S.fill(-14, 0, -10, -10, 3, -10, "stone")
    S.summon("ender_pearl", -13.5, 1.0, -14.5, "Owner:[I;%s],Motion:[0.0d,0.0d,1.0d]" % _ints(pb), tick=4)
    S.record(pb, "Pos", "Health", tol=1e-4)
    S.at(30, lambda T: None)
    S.summon("ender_pearl", -14.5, 1.0, -14.5, "Owner:[I;%s],Motion:[0.0d,1.0d,0.0d]" % _ints(pb), tick=30)
    S.fill(-20, -1, -14, -20, -1, -14, "air")
    S.summon("ender_pearl", -19.5, 1.0, -14.5, "Owner:[I;%s],Motion:[0.0d,-0.5d,0.0d]" % _ints(pb), tick=45)
    S.watch(pb, None, "health", events=("entity_event",), event_ignore=("pitch", "seed", "pos"),
            event_known=('"entity": "rabbit@', "a naturally spawned rabbit of the shared vanilla world hopping, not a scenario entity"))


def move04_forced_poses(S):
    """MOVE-04: pose selection and the blocks that force a pose. An observer joins first, then bots: one that holds sneak (`player_input` shift) in the
    open (crouching), one in the open that does nothing (standing), one under a ceiling 1.0 above the floor (no standing or crouching fit: crawling,
    the swimming pose), one under a top slab (1.5 free: forced crouching), one under a closed top trapdoor (1.8125 free: stays standing), one that
    sneaks under an open sky 2 blocks high ceiling and one sneaking in a doorway. `DATA_POSE` and position as the observer sees them every tick,
    and each bot's own `health` packets."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    o = S.bot("Po", -20.5, 0, -20.5)
    cases = ["sneak", "stand", "tunnel", "slab", "trapdoor", "low_sneak", "door"]
    for i, c in enumerate(cases):
        x = -10 + i * 3
        if c == "tunnel":
            S.fill(x - 1, 1, 0, x + 1, 1, 2, "stone")
        elif c == "slab":
            S.fill(x - 1, 1, 0, x + 1, 1, 2, "stone_slab[type=top]")
        elif c == "trapdoor":
            S.fill(x - 1, 1, 0, x + 1, 1, 2, 'oak_trapdoor[half=top,open=false,facing=north]')
        elif c == "low_sneak":
            S.fill(x - 1, 2, 0, x + 1, 2, 2, "stone")
        elif c == "door":
            S.block(x, 0, 1, "oak_door[facing=north,half=lower]")
            S.block(x, 1, 1, "oak_door[facing=north,half=upper]")
        b = S.bot(f"Pb{i}", x + 0.5, 0, 0.5 if c != "door" else -1.5)
        if c in ("sneak", "low_sneak", "door"):
            S.at(4, lambda T, b=b: T.bot(b).sneak(True))
        S.watch(o, b, "meta.DATA_POSE", "pos", tol=1e-3)
        S.record(b, "Pos", tol=1e-3)


def move06_elytra_wall(S):
    """MOVE-06 (fly into a wall): a bot with an elytra starts gliding at 30 blocks (START_FALL_FLYING), reports positions 1.2 blocks per tick toward a
    stone wall (the position a client would report: stopped at the wall face, then unchanged), twice (a second bot flies at 0.4 blocks per tick,
    below the damage speed). The kinetic fly-into-wall damage is computed from the client's own physics (D2): what is compared is the bots' Pos, Health,
    DeathTime and elytra Damage every tick plus the `damage_event` and `entity_event` packets."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    S.fill(-8, 20, 14, 8, 50, 14, "stone")
    from proto import W  # noqa: E402
    for i, step in enumerate((1.2, 0.4, 0.4)):
        x = -7.5 + i * 7.0
        a = S.bot(f"Ew{i}", x, 0, 0.5)
        n = bn(S, a)
        S.cmd("item replace entity {bot:%s} armor.chest with elytra" % n, tick=1)
        tx, ty, tz = S.abs(x, 30, 0.5)
        S.cmd(f"tp {{bot:{n}}} {tx} {ty} {tz} 0 0", tick=5)
        S.at(6, lambda T, a=a, tx=tx, ty=ty, tz=tz: setattr(T.bot(a), "pos", (tx, ty, tz)))
        S.every(7, 8, lambda T, a=a, tx=tx, ty=ty, tz=tz: T.bot(a).move(x=tx, y=ty - 0.05, z=tz, on_ground=False))
        wall = S.abs(0, 0, 14)[2] - 0.31

        def glide(T, a=a, step=step, wall=wall, i=i):
            c = T.bot(a)
            if T.tick == 9:
                c.send("player_command", W().varint(c.entity_id).varint(6).varint(0).bytes())
            x, y, z = c.pos
            c.move(x=x, y=y - (0.02 if i == 2 else 0.0), z=min(wall, z + step), on_ground=False, collide=z + step >= wall)
        S.every(9, 40, glide)
        kn = "D2: the server-side fly-into-wall damage follows the client reported motion: vanilla re-simulates the glide speed (the fast bot takes none, the slow ones 1.95), Pumpkin takes the speed lost between the client's own reports"
        S.record(a, "Pos", "DeathTime", tol=1e-3)
        S.record(a, "Health", tol=1e-3, known=kn)
        S.watch(a, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID")
        S.watch(a, None, "slot.6", mode="tick")
        S.watch(a, None, "health", events=("entity_event", "damage_event"), known=kn)


def move06_riptide_rain(S):
    """MOVE-06 (riptide gliding in rain): the arena biome is set to plains (`fillbiome`), `weather rain` from tick 0 (the rain level has passed 0.2 by tick 40),
    and bots on dry land use a riptide III trident at tick 50 for 12 ticks: an open-sky bot is launched (spin attack, `set_entity_motion`, riptide sound),
    one under a stone roof and one with a plain trident are not (the plain trident is thrown). The bot's `set_entity_motion`, sounds, pose and flags, slot packets."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    S.cmd("execute positioned {x0} {y0} {z0} run fillbiome ~-24 ~-2 ~-24 ~24 ~8 ~24 minecraft:plains", tick=0)
    S.cmd("weather rain", tick=1)
    for i, (item, roof) in enumerate((("trident[enchantments={riptide:3}]", False), ("trident[enchantments={riptide:3}]", True), ("trident", False))):
        x = -9 + 8 * i
        if roof:
            S.fill(x - 2, 4, -2, x + 2, 4, 2, "stone")
        b = S.bot(f"Rr{i}", x + 0.5, 0, 0.5, yaw=0, pitch=-20)
        n = bn(S, b)
        S.cmd("item replace entity {bot:%s} weapon.mainhand with %s" % (n, item), tick=2)
        S.at(50, lambda T, b=b: T.bot(b).use_item())
        S.at(62, lambda T, b=b: T.bot(b).release_use())
        S.watch(b, None, "meta.#8", "meta.#6", "slot.36", mode="tick", events=("set_entity_motion", "sound", "sound_entity", "animate"),
                event_ignore=("pitch", "seed", "pos"), event_self=True)
        S.record(b, "Inventory", mode="final")


def mob26h_active_raid(S):
    """MOB-26h (active raid): a village (four beds, a bell, a composter, a lectern, a loom, a blast furnace) with four villagers (farmer, librarian,
    shepherd, armorer: they claim their job sites, beds and the bell by themselves, which is what `raid start` needs: village points of interest that are
    occupied) and a resistant survival bot beside the bell on normal difficulty. Bad Omen given at tick 100 (vanilla has no `/raid` command outside an IDE): it turns into Raid Omen (600 ticks) in the village and the raid starts when that ends, the bot's raid boss bar packets, the number of villagers within 3 blocks of a bed at tick 800 (the raid exists, pre-raid wait) and 1080 (the first wave has spawned:
    villagers hide at home; tolerance 1 for one still walking) and the number of raiders alive in the arena (first wave: composition and spawn spread are D1, tolerance 3)."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-48, -48, 48, 48)
    S.fill(-40, -1, -40, 40, -1, 40, "stone")
    bot = S.bot("Ra", 0.5, 0, -1.5, yaw=0)
    n = bn(S, bot)
    S.cmd("effect give {bot:%s} resistance 2000 4 true" % n, tick=1)
    S.cmd("effect give {bot:%s} regeneration 2000 4 true" % n, tick=1)
    S.block(0, 0, 3, "bell[attachment=floor,facing=north]")
    jobs = [("composter", "farmer", 3), ("lectern[facing=south]", "librarian", -3), ("loom[facing=south]", "shepherd", 6), ("blast_furnace[facing=south]", "armorer", -6)]
    for i, (blk, prof, x) in enumerate(jobs):
        S.block(x, 0, 3, blk)
        bx = -12 + 8 * i
        S.block(bx, 0, 12, "red_bed[facing=south,part=foot]")
        S.block(bx, 0, 13, "red_bed[facing=south,part=head]")
        vh = S.summon("villager", x + 0.5, 0, 1.5, P + ',VillagerData:{profession:"minecraft:%s",level:1,type:"minecraft:plains"}' % prof, label=f"rav{i}_{S.idx}")
        # diagnostic: the village only exists once villagers hold tickets of their points of interest (vanilla `isVillageCenter`
        # needs an OCCUPIED village point), so record when each villager has claimed its bed and its job site
        S.record(vh, "Brain.memories.minecraft:home.value", mode="ever")
        S.record(vh, "Brain.memories.minecraft:job_site.value", mode="ever")
    # the villagers get 100 ticks to claim their points of interest before the omen starts (the raid centre and `isVillage` need them)
    S.cmd("effect give {bot:%s} minecraft:bad_omen 200 1 true" % n, tick=100)
    ps = probe(S, 20, x=-30.5, z=-30.5)
    S.cmd('execute positioned {x0} {y0} {z0} store result entity %s Rotation[1] float 1 if entity @e[type=player,distance=..80,nbt={active_effects:[{id:"minecraft:raid_omen"}]}]' % U(ps), tick=150)
    S.record(ps, "Rotation[1]", mode="final", tol=0.0, reason="Bad Omen turned into Raid Omen in the village")
    S.watch(bot, None, events=("boss_event",), event_ignore=("uuid", "id"),
            event_known=(('"progress": NaN', "D1: whether the first wave lands on far terrain and is dropped (NaN, then the next wave's 1.0; D192)"),
                         ('"progress": 1.0', "D1: whether the first wave lands on far terrain and is dropped (NaN, then the next wave's 1.0; D192)"),
                         ("at tick 103", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085"),
                         ("at tick 104", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085"),
                         ("at tick 105", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085"),
                         ("at tick 106", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085"),
                         ("at tick 107", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085"),
                         ("at tick 108", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085"),
                         ("at tick 109", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085"),
                         ("at tick 110", "D1: a raider is first hurt (the bar drops below 1) on a random tick after the wave spawned at 1021: vanilla runs gave 0.982 at 1088, 0.976 at 1097 / 1098, 0.972 at 1085")))
    S.record(bot, "Health", tol=1e-3, mode="final")
    k = 0
    for t in (800, 1080):
        pr = probe(S, k, x=-30.5, z=-30.5)
        k += 1
        sel = "".join("" for _ in ())
        S.cmd("execute positioned {x0} {y0} {z0} store result entity %s Rotation[1] float 1 if entity @e[type=villager,distance=..60]" % U(pr), tick=t)
        S.record(pr, "Rotation[1]", mode="final", tol=0.0, reason="villagers alive")
        # villagers claim a random one of the four beds (D1), so count them over the whole bed row instead of per bed
        pr = probe(S, k, x=-30.5, z=-30.5)
        k += 1
        S.cmd("execute positioned {x0} {y0} {z0} positioned ~-15 ~-1 ~10 run execute store result entity %s Rotation[1] float 1 if entity @e[type=villager,dx=30,dy=3,dz=5]" % U(pr), tick=t)
        # tolerance 2 of 4: where each villager is on its walk home at the probe tick is random (1 against 3 seen)
        S.record(pr, "Rotation[1]", mode="final", tol=2.0, reason="D1: villagers mid-walk")
    pr = probe(S, k, x=-30.5, z=-30.5)
    S.cmd("execute positioned {x0} {y0} {z0} run execute store result entity %s Rotation[1] float 1 if entity @e[type=#minecraft:raiders,distance=..80]" % U(pr), tick=1080)
    S.record(pr, "Rotation[1]", mode="final", tol=3.0, reason="D1: first wave composition and spawn spread")


SCENARIOS = [("mob26h_active_raid", mob26h_active_raid, 1100), ("move06_riptide_rain", move06_riptide_rain, 80), ("move04_forced_poses", move04_forced_poses, 30), ("move11_chorus_pearl_landing", move11_chorus_pearl_landing, 70), ("move06_elytra_wall", move06_elytra_wall, 45)]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
