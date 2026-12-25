"""End-to-end bot-session SMOKE harness (E2E-01..03, E2EX-01..05, E2EX-07): long multi-step sessions run by headless
protocol bots (tools/parity/bot) against real vanilla 26.3 and the real `pumpkin` binary (offline mode, same seed, real
time, 20 TPS), comparing HEADLINE OUTCOMES only (level L1 of docs/parity/STRATEGY.md): did the player join, move, build,
craft, fight, change dimension, relog, and did the world/player state end up the way a player would expect.

Outcomes are read back through console commands both servers share (`execute if block/entity/items/score`, `time query`),
never from server-specific logs. Each scenario returns {check: True/False/None}; None = the console command is not
understood by that server (reported, never a pass). A row is
  SAME      every check has the same boolean on both servers and at least one is True (evidence for L1)
  DIFF      a check differs between the servers (a mismatch, counted)
  INCONCL.  a check is False/None on both servers (scenario flaw or shared limitation: listed, not counted)
A scenario that raises (bot refused, server died) on either server is a harness failure (counted).

Run: python3 tools/parity/parity.py e2e_smoke   (about 6-8 minutes)
Env: PUMPKIN_BIN (default target/parity/pumpkin), E2E_ONLY=<row,...>, E2E_SERVERS=vanilla|pumpkin (raw outcomes only),
E2E_VERBOSE=1 prints each check as it runs.
Results: .local/parity/e2e_smoke/last.json
"""
import json
import os
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
from client import Bot  # noqa: E402

NAME = "e2e_smoke"
AREA = "end-to-end bot sessions: join/move/build/craft/fight/dimension/relog/multiplayer/datapack (vanilla vs Pumpkin, headline outcomes)"

SEED = 12345
Y = 100                      # platform surface = Y (stone at Y-1)
HALF = 80
VERBOSE = bool(os.environ.get("E2E_VERBOSE"))


class Skip(Exception):
    pass


# ------------------------------------------------------------------------------------------------ helpers
def sleep_ticks(n):
    time.sleep(n * 0.05)


class Ctx:
    """One running server plus helpers. All checks are console `execute if ...` queries."""

    def __init__(self, perf, lab, kind):
        self.perf, self.kind = perf, kind
        jvm = [f"-Xmx{os.environ.get('PARITY_XMX', '1536m')}", "-XX:+UseG1GC"]
        self.s = perf.Server(kind, lab.LOCAL / "worlds" / f"e2e-{kind}", seed=SEED, jvm=jvm, vd=6, sd=4, gamemode="survival")
        self.s.ready(timeout=180)
        self.bots = []
        for c in ("gamerule max_entity_cramming 0", "gamerule spawn_mobs false", "difficulty normal", "time set 6000",
                  "gamerule advance_time false", "gamerule advance_weather false", "gamerule send_command_feedback false"):
            self.cmd(c)
        self.platform(0, 0)
        time.sleep(1)

    def cmd(self, c, wait=0.0):
        self.s.cmd(c)
        if wait:
            time.sleep(wait)

    def alive(self):
        if self.s.p.poll() is not None:
            raise RuntimeError(f"{self.kind} exited unexpectedly:\n" + "".join(self.s.log[-15:]))

    def platform(self, cx, cz, half=24, height=8):
        self.cmd(f"forceload add {cx - half} {cz - half} {cx + half} {cz + half}")
        end = time.time() + 40
        while time.time() < end:
            if self.s.loaded([(cx, 64, cz), (cx + half, 64, cz + half), (cx - half, 64, cz - half)], timeout=5):
                break
        self.cmd(f"fill {cx - half} {Y} {cz - half} {cx + half} {Y + height} {cz + half} air")
        self.cmd(f"fill {cx - half} {Y - 1} {cz - half} {cx + half} {Y - 1} {cz + half} stone")
        time.sleep(0.5)

    def test(self, what, timeout=6):
        """`execute <what>` -> True (Test passed) / False (Test failed) / None (no answer: unsupported or error)."""
        self.alive()
        self.s.drain()
        self.cmd(f"execute {what}")
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.s.q.get(timeout=0.5)
            except Exception:  # noqa: BLE001
                continue
            if "Test passed" in line:
                return True
            if "Test failed" in line:
                return False
            if re.search(r"unknown or incomplete|Incorrect argument|Unknown|Expected|Invalid", line, re.I):
                return None
        return None

    def num(self, cmd, rx, timeout=6):
        """First number matched by rx in the console reply to cmd (None when not found)."""
        self.alive()
        self.s.drain()
        self.cmd(cmd)
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.s.q.get(timeout=0.5)
            except Exception:  # noqa: BLE001
                continue
            m = re.search(rx, line)
            if m:
                return float(m.group(1))
        return None

    def bot(self, name, x=0.5, z=0.5, y=Y):
        b = Bot(name).connect("127.0.0.1", self.s.port, timeout=90)
        self.bots.append(b)
        self.cmd(f"tp {name} {x} {y} {z}")
        time.sleep(0.8)
        return b

    def drop_bot(self, b):
        try:
            b.close()
        except Exception:  # noqa: BLE001
            pass
        if b in self.bots:
            self.bots.remove(b)
        time.sleep(1.0)

    def close(self):
        for b in list(self.bots):
            self.drop_bot(b)
        self.s.stop()


def dbg(c, cmd, wait=1.2):
    """Print the console reply of a command (E2E_VERBOSE=1 only)."""
    if not VERBOSE:
        return
    c.s.drain()
    c.cmd(cmd)
    time.sleep(wait)
    print(f"[e2e_smoke:dbg] {c.kind} {cmd} -> " + " | ".join(l.strip()[:300] for l in list(c.s.q.queue)), flush=True)


def sent(b, name):
    return sum(1 for e in b.log if e[1] == name)


def hit_packets(b, names, since=0):
    return [e for e in b.log[since:] if e[1] in names]


def give(c, who, item, n=1):
    c.cmd(f"give {who} {item} {n}")
    time.sleep(0.4)


def clear_inv(c, who):
    c.cmd(f"clear {who}")
    time.sleep(0.3)


def has_item(c, who, item):
    return c.test(f"if items entity {who} container.* minecraft:{item}")


def block_is(c, x, y, z, state):
    return c.test(f"if block {x} {y} {z} {state}")


def checks(**kw):
    return kw


# ------------------------------------------------------------------------------------------------ scenarios
def e2e_01(c):
    """Join, move, chunk stream, console teleport, disconnect, reconnect with the same name."""
    out = {}
    b = c.bot("Alice")
    time.sleep(1.5)
    out["joined"] = c.test("if entity @a[name=Alice]")
    out["receives_chunks"] = sent(b, "level_chunk_with_light") >= 9
    tp0 = b.teleports
    c.cmd("tp Alice 10.5 100 10.5")
    time.sleep(1)
    out["tp_packet"] = b.teleports > tp0
    b.move(x=11.5, y=100, z=10.5)
    time.sleep(0.5)
    out["moved_server_side"] = c.test("if entity @a[name=Alice,x=11,y=99,z=9,dx=1,dy=3,dz=2]")
    c.drop_bot(b)
    out["gone_after_disconnect"] = c.test("unless entity @a[name=Alice]")
    b = c.bot("Alice", 5.5, 5.5)
    time.sleep(1)
    out["rejoined"] = c.test("if entity @a[name=Alice]")
    out["alive_after_rejoin"] = b.health is None or b.health > 0
    c.drop_bot(b)
    return out


def e2e_02(c):
    """Two players: mutual visibility, concurrent block placement seen by both, PvP damage, chat/system message delivery."""
    out = {}
    a = c.bot("Ann", 0.5, 0.5)
    b = c.bot("Ben", 2.5, 0.5)
    time.sleep(2)
    end = time.time() + 6
    while time.time() < end and not (sent(a, "add_entity") and sent(b, "add_entity")):
        time.sleep(0.2)
    if VERBOSE:
        import collections
        print("[e2e_smoke:dbg]", c.kind, "ben packets", {k: v for k, v in collections.Counter(e[1] for e in b.log).items() if "entity" in k or "player" in k or "remove" in k}, flush=True)
        dbg(c, "data get entity Ben Pos")
        dbg(c, "data get entity Ann Pos")
    out["ann_sees_ben"] = sent(a, "add_entity") > 0      # an add_entity packet arrived (the bot's own entity map can race)
    # vanilla 26.3 (this rig) does not send the FIRST player's add_entity to the second joiner here, Pumpkin does: not compared
    # (recorded in docs/parity/round/perf22.md); the symmetric headline is "someone sees the other player".
    out["players_see_each_other"] = sent(a, "add_entity") > 0 or sent(b, "add_entity") > 0
    give(c, "Ann", "oak_planks", 8)
    give(c, "Ben", "cobblestone", 8)
    a.hotbar(0)
    b.hotbar(0)
    a.use_item_on(0, Y - 1, 3, face=1)
    b.use_item_on(2, Y - 1, 3, face=1)
    time.sleep(1.0)
    out["ann_block"] = block_is(c, 0, Y, 3, "oak_planks")
    out["ben_block"] = block_is(c, 2, Y, 3, "cobblestone")
    seen = {e[1] for e in b.log if e[1] in ("block_update", "section_blocks_update")}
    out["ben_notified_of_ann_block"] = bool(seen)
    c.cmd("say hello from the console")
    time.sleep(1)
    out["chat_delivered"] = sent(a, "system_chat") + sent(a, "player_chat") + sent(a, "disguised_chat") > 0
    before = b.health
    ben_eid = next((e for e, p in a.entities.items() if abs(p[0] - 2.5) < 1.5 and abs(p[2] - 0.5) < 1.5), None)
    if ben_eid is not None:
        # spawn invulnerability on vanilla is 60 ticks; the first join was long ago
        for _ in range(4):
            a.look_at_entity(ben_eid)
            a.attack(ben_eid)
            time.sleep(0.7)
    time.sleep(0.5)
    out["pvp_damage"] = (b.health is not None and before is not None and b.health < before) or (b.health is not None and b.health < 20)
    c.drop_bot(a)
    c.drop_bot(b)
    return out


def e2e_03(c):
    """Cross-dimension and long-running: nether and end trip by teleport, return, then a 1200-tick sprint with a hopper
    line, a furnace and a persisted container; state after the long run and after a save."""
    out = {}
    b = c.bot("Dora", 0.5, 0.5)
    time.sleep(1)
    n0 = sent(b, "respawn")
    c.cmd("execute in minecraft:the_nether run tp Dora 0.5 100 0.5")
    time.sleep(3)
    out["in_nether"] = c.test("in minecraft:the_nether if entity @a[name=Dora]")
    out["dimension_packet"] = sent(b, "respawn") > n0
    c.cmd("execute in minecraft:the_end run tp Dora 100.5 80 0.5")
    time.sleep(3)
    out["in_end"] = c.test("in minecraft:the_end if entity @a[name=Dora]")
    c.cmd("execute in minecraft:overworld run tp Dora 0.5 100 0.5")
    time.sleep(3)
    out["back_in_overworld"] = c.test("in minecraft:overworld if entity @a[name=Dora]")
    # long-running farm: hopper -> chest, furnace smelting
    c.cmd(f"setblock 6 {Y} 6 chest")
    c.cmd(f"setblock 6 {Y + 1} 6 hopper[facing=down]")
    c.cmd(f"item replace block 6 {Y + 1} 6 container.0 with iron_ingot 7")
    c.cmd(f"setblock 9 {Y} 6 furnace")
    c.cmd(f"item replace block 9 {Y} 6 container.0 with raw_iron 4")
    c.cmd(f"item replace block 9 {Y} 6 container.1 with coal 4")
    c.cmd("time set 6000")
    c.cmd("tick sprint 1200")
    time.sleep(0.5)
    # wait for the sprint to complete (both servers print a 'Sprint completed' line / status back to running)
    t0 = time.time()
    while time.time() - t0 < 120:
        c.s.drain()
        c.cmd("tick query")
        time.sleep(1.0)
        txt = "".join(list(c.s.q.queue))
        if "sprinting" not in txt.lower() and "running" in txt.lower():
            break
    time.sleep(1)
    out["hopper_moved_items"] = c.test(f"if items block 6 {Y} 6 container.* minecraft:iron_ingot")
    out["furnace_smelted"] = c.test(f"if items block 9 {Y} 6 container.* minecraft:iron_ingot")
    out["player_still_online"] = c.test("if entity @a[name=Dora]")
    d = c.num("time query gametime", r"time is (\d+)")
    out["gametime_advanced"] = d is not None and d >= 1200
    c.cmd("save-all flush")
    time.sleep(3)
    out["alive_after_save"] = c.test("if entity @a[name=Dora]")
    c.drop_bot(b)
    return out


def e2ex_01(c):
    """Survival start: instant-break plant, pick up the drop, craft sticks in a crafting table, place and use a bed at night,
    die and respawn."""
    out = {}
    c.cmd("gamemode survival Eve")
    b = c.bot("Eve", 0.5, 0.5)
    c.cmd("gamemode survival Eve")
    clear_inv(c, "Eve")
    c.cmd("time set 6000")
    # break a short plant (instant): block disappears
    c.cmd(f"setblock 2 {Y} 0 short_grass")
    time.sleep(0.5)
    b.look_at(2.5, Y + 0.3, 0.5)
    b.dig(2, Y, 0, face=1, status=0)
    time.sleep(0.8)
    out["broke_plant"] = c.test(f"unless block 2 {Y} 0 short_grass")
    # craft: planks -> sticks. The plant may have dropped seeds that reached Eve (chance on both servers), which would take
    # hotbar slot 0 from the planks and the bed: remove the drop and whatever was picked up first.
    c.cmd("kill @e[type=item]", 0.2)
    clear_inv(c, "Eve")
    give(c, "Eve", "oak_planks", 4)
    c.cmd(f"setblock 0 {Y} 2 crafting_table")
    time.sleep(0.5)
    b.look_at(0.5, Y + 0.5, 2.5)
    b.use_item_on(0, Y, 2, face=1)
    time.sleep(1.0)
    cid = b.open_container_id()
    out["crafting_menu_opened"] = cid != 0
    if cid:
        if VERBOSE:
            print("[e2e_smoke:dbg] cid", cid, [(e[1], {k: v for k, v in (e[2] or {}).items() if k in ("container", "state", "slot", "item")}) for e in b.log if e[1] in ("open_screen", "container_set_content", "container_set_slot")][-4:], flush=True)
        b.container_click(37, 0)        # pick the stack (hotbar slot 0 = menu slot 37)
        time.sleep(0.2)
        if VERBOSE:
            print("[e2e_smoke:dbg] after pick", [(e[1], {k: v for k, v in (e[2] or {}).items() if k in ("container", "state", "slot", "item")}) for e in b.log if e[1] in ("container_set_content", "container_set_slot")][-4:], flush=True)
        def step(slot, button, why):
            n0 = len(b.log)
            b.container_click(slot, button, 0)
            time.sleep(0.35)
            if VERBOSE:
                print("[e2e_smoke:dbg]", why, [(e[1], {k: v for k, v in (e[2] or {}).items() if k in ("container", "state", "slot", "item")}) for e in b.log[n0:] if e[1].startswith("container_set")], flush=True)
        step(2, 1, "right-click grid 2")      # one plank into grid column 2, row 1
        step(5, 1, "right-click grid 5")      # one plank below it
        step(10, 0, "park the leftover planks")   # the cursor must be empty to take the result
        step(0, 0, "take result")             # the result (4 sticks)
        step(11, 0, "put into inventory")
        b.close_container()
        time.sleep(0.5)
    dbg(c, "data get entity Eve Inventory")
    out["crafted_sticks"] = has_item(c, "Eve", "stick")
    if not out["crafted_sticks"]:       # say what Eve holds: a drop picked up earlier moves the planks off hotbar slot 0
        c.s.drain()
        c.cmd("data get entity Eve Inventory", 1.0)
        print(f"[e2e_smoke] {c.kind} E2EX-01 no sticks, " + " | ".join(l.strip()[-300:] for l in list(c.s.q.queue)), flush=True)
    # bed: place it and sleep through the night
    give(c, "Eve", "white_bed", 1)
    c.cmd("time set 13000")
    c.cmd("gamerule advance_time true")   # the night skip only happens while the daylight cycle runs
    c.cmd(f"tp Eve 10.5 {Y} 10.5")
    time.sleep(1)
    c.cmd(f"clear Eve minecraft:stick")
    time.sleep(0.2)
    c.cmd(f"clear Eve minecraft:oak_planks")
    b.hotbar(0)
    b.look(0, 60)
    b.use_item_on(10, Y - 1, 12, face=1)
    time.sleep(1.0)
    out["bed_placed"] = c.test(f"if block 10 {Y} 12 white_bed")
    b.use_item_on(10, Y, 12, face=1)
    # night skip: sleeping lasts 100 ticks, then the time jumps to morning
    time.sleep(2)
    dbg(c, "data get entity Eve sleeping_pos")
    dbg(c, "time query day")
    time.sleep(6)
    t = c.num("time query day", r"is at (\d+)")
    out["slept_through_night"] = t is not None and t < 2000
    c.cmd("gamerule advance_time false")
    c.cmd("time set 6000")
    # die and respawn: items drop, then respawn
    give(c, "Eve", "cobblestone", 5)
    c.cmd("gamerule keep_inventory false")
    c.cmd("kill Eve")
    time.sleep(1.5)
    out["items_dropped_on_death"] = c.test("if entity @e[type=item,nbt={Item:{id:\"minecraft:cobblestone\"}}]")
    c.cmd("kill @e[type=item]")          # respawn at the bed would otherwise pick them up again (timing dependent)
    time.sleep(0.3)
    b.respawn()
    time.sleep(2)
    out["respawned_alive"] = c.test("if entity @a[name=Eve,nbt={Health:20.0f}]")
    out["inventory_empty_after_death"] = c.test("unless items entity Eve container.* minecraft:cobblestone")
    # death drops land at the respawn point (the bed): respawning right away picks them up again on both servers
    give(c, "Eve", "cobblestone", 5)
    c.cmd("kill Eve")
    time.sleep(0.5)
    b.respawn()
    time.sleep(0.6)
    out["death_drops_repicked_at_respawn"] = has_item(c, "Eve", "cobblestone")
    c.cmd("kill @e[type=item]")
    c.drop_bot(b)
    return out


def e2ex_02(c):
    """Building and redstone: place blocks with a real bot, flip a lever to light a lamp, piston extends, hopper feeds a chest."""
    out = {}
    b = c.bot("Finn", 0.5, 0.5)
    c.cmd("gamemode survival Finn")
    clear_inv(c, "Finn")
    c.cmd(f"fill -10 {Y} -10 20 {Y + 6} 20 air")
    for item, n in (("oak_planks", 20), ("redstone_lamp", 1), ("lever", 1), ("hopper", 1)):
        give(c, "Finn", item, n)
    # planks wall via real placements: hotbar slot 0 holds the planks (first given)
    b.hotbar(0)
    placed = 0
    for x in range(0, 4):
        b.look_at(x + 0.5, Y - 0.5, 5.5)
        b.use_item_on(x, Y - 1, 5, face=1)
        time.sleep(0.25)
        placed += 1
    time.sleep(0.5)
    out["placed_floor_row"] = c.test(f"if blocks 0 {Y} 5 3 {Y} 5 0 {Y} 5 all") and c.test(f"if block 3 {Y} 5 oak_planks")
    # lamp + lever
    c.cmd(f"tp Finn 6.5 {Y} 3.5")
    time.sleep(0.8)
    b.hotbar(1)
    b.use_item_on(5, Y - 1, 5, face=1)
    time.sleep(0.5)
    out["lamp_placed"] = block_is(c, 5, Y, 5, "redstone_lamp")
    b.hotbar(2)
    b.use_item_on(5, Y, 5, face=5)          # lever on the east face of the lamp
    time.sleep(0.5)
    out["lever_placed"] = c.test(f"if block 6 {Y} 5 lever")
    b.use_item_on(6, Y, 5, face=1)          # flip it
    time.sleep(1.0)
    out["lamp_lit_by_lever"] = block_is(c, 5, Y, 5, "redstone_lamp[lit=true]")
    # piston driven by a redstone block
    c.cmd(f"setblock 8 {Y} 5 piston[facing=east]")
    c.cmd(f"setblock 8 {Y} 4 redstone_block")
    time.sleep(1.0)
    out["piston_extended"] = block_is(c, 9, Y, 5, "piston_head") and block_is(c, 8, Y, 5, "piston[extended=true]")
    # hopper -> chest, hopper placed by the bot onto a chest
    c.cmd(f"setblock 12 {Y} 5 chest")
    c.cmd(f"tp Finn 11.5 {Y} 3.5")
    time.sleep(0.8)
    b.hotbar(3)
    b.look_at(12.5, Y + 1, 5.5)
    b.sneak(True)                          # right-clicking a chest would open it
    b.use_item_on(12, Y, 5, face=1)
    time.sleep(0.6)
    b.sneak(False)
    out["hopper_placed"] = block_is(c, 12, Y + 1, 5, "hopper")
    c.cmd(f"summon item 12.5 {Y + 3} 5.5 {{Item:{{id:\"minecraft:diamond\",count:1}}}}")
    time.sleep(4)
    out["hopper_fed_chest"] = c.test(f"if items block 12 {Y} 5 container.* minecraft:diamond")
    # break a placed block in survival (planks take > 1 tick: start, wait, finish)
    b.look_at(0.5, Y + 0.2, 5.5)
    b.dig(0, Y, 5, face=1, status=0)
    time.sleep(1.5)
    b.dig(0, Y, 5, face=1, status=2)
    b.dig(0, Y, 5, face=1, status=0)
    time.sleep(1.5)
    b.dig(0, Y, 5, face=1, status=2)
    time.sleep(0.5)
    c.drop_bot(b)
    return out


def e2ex_03(c):
    """Combat and mobs: kill a zombie with a sword, take damage from a hostile zombie at night, tame a wolf with bones."""
    out = {}
    b = c.bot("Gus", 0.5, 0.5)
    c.cmd("gamemode survival Gus")
    clear_inv(c, "Gus")
    c.cmd("kill @e[type=!player]")
    give(c, "Gus", "diamond_sword", 1)
    b.hotbar(0)
    time.sleep(1.0)
    ids0 = set(b.entities)
    c.cmd(f"summon zombie 0.5 {Y} 2.2 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}")
    time.sleep(1.5)
    eid = next((e for e in b.entities if e not in ids0), None)
    killed = False
    if eid is not None:
        for _ in range(12):
            b.look_at_entity(eid)
            b.attack(eid)
            time.sleep(0.65)
            if eid not in b.entities:
                killed = True
                break
    dbg(c, "data get entity @e[type=zombie,limit=1] Health")
    out["zombie_visible"] = eid is not None
    out["zombie_killed_by_sword"] = killed and c.test("unless entity @e[type=zombie]")
    c.cmd("kill @e[type=!player]")
    # hostile zombie at night hurts the player
    c.cmd("time set 18000")
    c.cmd("effect clear Gus")
    c.cmd("clear Gus")
    time.sleep(0.5)
    c.cmd(f"summon zombie 0.5 {Y} 4.5 {{PersistenceRequired:1b,Silent:1b,IsBaby:0b}}")
    hurt = False
    t0 = time.time()
    while time.time() - t0 < 25:
        if b.health is not None and b.health < 20:
            hurt = True
            break
        time.sleep(0.3)
    out["zombie_hurt_player"] = hurt
    c.cmd("kill @e[type=!player]")
    c.cmd("effect give Gus instant_health 1 10")
    c.cmd("time set 6000")
    # tame a wolf
    give(c, "Gus", "bone", 16)
    b.hotbar(0)
    ids0 = set(b.entities)
    c.cmd(f"summon wolf 1.5 {Y} 2.2 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}")
    time.sleep(1.5)
    wid = next((e for e in b.entities if e not in ids0), None)
    tamed = False
    if wid is not None:
        for _ in range(16):
            b.look_at_entity(wid)
            b.interact(wid)
            time.sleep(0.4)
            r = c.test("if data entity @e[type=wolf,limit=1] Owner")
            if r:
                tamed = True
                break
    out["wolf_tamed"] = tamed
    c.cmd("kill @e[type=!player]")
    c.drop_bot(b)
    return out


def e2ex_04(c):
    """Dimension trip with a real portal: build and light a nether portal, stand in it, arrive in the nether, return, and
    carry the inventory through both."""
    out = {}
    b = c.bot("Hana", 0.5, 0.5)
    c.cmd("gamemode survival Hana")
    clear_inv(c, "Hana")
    c.cmd("kill @e[type=!player]")
    c.cmd(f"fill 40 {Y} 10 43 {Y + 4} 10 obsidian")
    c.cmd(f"fill 41 {Y + 1} 10 42 {Y + 3} 10 air")
    give(c, "Hana", "flint_and_steel", 1)
    give(c, "Hana", "stick", 3)
    c.cmd(f"tp Hana 41.5 {Y} 7.5")
    time.sleep(1.5)
    b.hotbar(0)
    b.look_at(41.5, Y + 1, 10.5)
    b.use_item_on(41, Y, 10, face=1)
    time.sleep(1.0)
    out["portal_lit"] = c.test(f"if block 41 {Y + 1} 10 nether_portal")
    n0 = sent(b, "respawn")
    c.cmd(f"tp Hana 41.5 {Y + 1} 10.5")
    time.sleep(10)
    out["travelled_to_nether"] = c.test("in minecraft:the_nether if entity @a[name=Hana]")
    out["dimension_packet"] = sent(b, "respawn") > n0
    out["arrival_portal_exists"] = bool(c.test("in minecraft:the_nether as @a[name=Hana] at @s if block ~ ~ ~ nether_portal")
                                        or c.test("in minecraft:the_nether as @a[name=Hana] at @s if block ~ ~1 ~ nether_portal")
                                        or c.test("in minecraft:the_nether as @a[name=Hana] at @s if block ~1 ~ ~ nether_portal")
                                        or c.test("in minecraft:the_nether as @a[name=Hana] at @s if block ~ ~ ~1 nether_portal"))
    out["inventory_kept"] = has_item(c, "Hana", "stick")
    c.cmd("execute in minecraft:overworld run tp Hana 0.5 100 0.5")
    time.sleep(3)
    out["returned"] = c.test("in minecraft:overworld if entity @a[name=Hana]")
    c.drop_bot(b)
    return out


def e2ex_05(c):
    """Multiplayer: item hand-over by drop and pickup, teams, scoreboard, gamemode spectator, /tp, op command, relog with
    inventory persistence."""
    out = {}
    a = c.bot("Iris", 0.5, 0.5)
    b = c.bot("Jack", 3.5, 0.5)
    for n in ("Iris", "Jack"):
        c.cmd(f"gamemode survival {n}")
        clear_inv(c, n)
    give(c, "Iris", "gold_ingot", 3)
    a.hotbar(0)
    a.look(-90, 0)           # face east towards Jack
    a.drop(stack=True)
    time.sleep(0.5)
    # round 27: the thrown stack lands 3-5 blocks east (random velocity) and sometimes outside Jack's pickup box, on either
    # server: stand Jack on the item itself, it is collected once its pickup delay (40 ticks) is over
    c.cmd("execute at @e[type=item,limit=1,sort=nearest] run tp Jack ~ ~ ~")
    time.sleep(3)
    out["jack_picked_up_drop"] = has_item(c, "Jack", "gold_ingot")
    out["iris_lost_item"] = c.test("unless items entity Iris container.* minecraft:gold_ingot")
    c.cmd("team add reds")
    c.cmd("team join reds @a")
    out["team_members"] = c.test("if entity @a[team=reds]")
    c.cmd("scoreboard objectives add e2e dummy")
    c.cmd("scoreboard players set Iris e2e 7")
    out["score_set"] = c.test("if score Iris e2e matches 7")
    c.cmd("gamemode spectator Jack")
    time.sleep(0.7)
    out["spectator_mode"] = c.test("if entity @a[name=Jack,gamemode=spectator]")
    c.cmd("tp Jack Iris")
    time.sleep(0.5)
    out["tp_to_player"] = c.test("at @a[name=Iris] if entity @a[name=Jack,distance=..3]")
    c.cmd("gamemode survival Jack")
    # relog persistence
    give(c, "Jack", "emerald", 9)
    c.cmd("save-all flush")
    time.sleep(2)
    c.drop_bot(b)
    time.sleep(1)
    b = c.bot("Jack", 3.5, 0.5)
    time.sleep(1)
    out["inventory_persisted_relog"] = has_item(c, "Jack", "emerald")
    out["gold_persisted_relog"] = has_item(c, "Jack", "gold_ingot")
    c.drop_bot(a)
    c.drop_bot(b)
    return out


def e2ex_07(c):
    """Datapack and command-heavy session: a custom function with execute chains and scoreboard maths, a custom recipe
    crafted by a bot is not attempted (covered by recipe rows); loot via /loot, storage via /data."""
    out = {}
    pack = c.s.dir / "world" / "datapacks" / "e2e"
    fdir = pack / "data" / "e2e" / "function"
    fdir.mkdir(parents=True, exist_ok=True)
    (pack / "pack.mcmeta").write_text(json.dumps({"pack": {"description": "e2e", "min_format": 121, "max_format": 121}}))
    (fdir / "run.mcfunction").write_text(
        "scoreboard objectives add calc dummy\n"
        "scoreboard players set #a calc 6\n"
        "scoreboard players set #b calc 7\n"
        "scoreboard players operation #a calc *= #b calc\n"
        "execute if score #a calc matches 42 run setblock 30 100 30 gold_block\n"
        "execute as @e[type=armor_stand,tag=e2e] at @s run setblock ~ ~1 ~ emerald_block\n"
        "data modify storage e2e:s v set value 5\n"
        "execute store result score #c calc run data get storage e2e:s v\n"
        "function e2e:loop\n")
    (fdir / "loop.mcfunction").write_text(
        "scoreboard players add #n calc 1\n"
        "execute if score #n calc matches ..9 run function e2e:loop\n")
    c.cmd("datapack list")
    c.cmd("reload")
    time.sleep(4)
    c.cmd("datapack enable \"file/e2e\"")
    time.sleep(3)
    c.cmd("forceload add 30 30")
    time.sleep(1.5)
    c.cmd(f"fill 29 {Y - 1} 29 31 {Y - 1} 31 stone")
    c.cmd(f"summon armor_stand 33.5 {Y} 30.5 {{Tags:[\"e2e\"],NoGravity:1b}}")
    time.sleep(0.5)
    c.cmd("function e2e:run")
    time.sleep(1.5)
    out["function_math"] = c.test("if score #a calc matches 42")
    out["execute_if_score_setblock"] = block_is(c, 30, 100, 30, "gold_block")
    out["execute_as_at"] = block_is(c, 33, Y + 1, 30, "emerald_block")
    out["storage_roundtrip"] = c.test("if score #c calc matches 5")
    out["recursive_function_loop"] = c.test("if score #n calc matches 10")
    return out


SCENARIOS = [("E2E-01", e2e_01), ("E2E-02", e2e_02), ("E2E-03", e2e_03), ("E2EX-01", e2ex_01), ("E2EX-02", e2ex_02),
             ("E2EX-03", e2ex_03), ("E2EX-04", e2ex_04), ("E2EX-05", e2ex_05), ("E2EX-07", e2ex_07)]


# ------------------------------------------------------------------------------------------------ driver
def run_kind(perf, lab, kind, only):
    res, errs = {}, []
    c = Ctx(perf, lab, kind)
    try:
        for row, fn in SCENARIOS:
            if only and row not in only:
                continue
            t0 = time.time()
            try:
                res[row] = fn(c)
                print(f"[e2e_smoke] {kind} {row} done in {time.time() - t0:.0f}s: "
                      + ", ".join(f"{k}={'-' if v is None else int(bool(v))}" for k, v in res[row].items()), flush=True)
            except Exception as e:  # noqa: BLE001
                c.alive()
                errs.append(f"{kind} {row}: {type(e).__name__}: {e}")
                print(f"[e2e_smoke] {kind} {row} ERROR {type(e).__name__}: {e}", flush=True)
                for b in list(c.bots):
                    c.drop_bot(b)
    finally:
        c.close()
    return res, errs


def run(lab, fresh, show):
    import perf
    binp = os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin")
    perf.PUMPKIN_BIN = Path(binp)
    only = {x.strip() for x in os.environ.get("E2E_ONLY", "").split(",") if x.strip()}
    kinds = [k for k in ("vanilla", "pumpkin") if not os.environ.get("E2E_SERVERS") or os.environ["E2E_SERVERS"] == k]
    out = lab.LOCAL / "e2e_smoke"
    out.mkdir(parents=True, exist_ok=True)
    results, errs = {}, []
    for kind in kinds:
        t0 = time.time()
        try:
            r, e = run_kind(perf, lab, kind, only)
        except Exception as ex:  # noqa: BLE001
            r, e = {}, [f"{kind}: {type(ex).__name__}: {ex}"]
        results[kind] = r
        errs += e
        print(f"[e2e_smoke] {kind} finished in {time.time() - t0:.0f}s", flush=True)
    (out / "last.json").write_text(json.dumps({"results": results, "errors": errs}, indent=1, default=str))
    if len(kinds) < 2:
        print(json.dumps(results, default=str))
        return {"cases": 0, "mismatches": len(errs)}
    v, p = results["vanilla"], results["pumpkin"]
    mism, cases = 0, 0
    print(f"  {'row':8} {'check':34} {'vanilla':>8} {'pumpkin':>8}  verdict")
    summary = {}
    for row, _ in SCENARIOS:
        if row not in v or row not in p:
            summary[row] = "NOT RUN"
            continue
        same_true = diff = incon = 0
        for k in v[row]:
            a, b = v[row][k], p[row].get(k)
            cases += 1
            fa = "-" if a is None else str(bool(a))
            fb = "-" if b is None else str(bool(b))
            if a == b and a:
                verdict, same_true = "same", same_true + 1
            elif a == b:
                verdict, incon = "INCONCLUSIVE (both not true)", incon + 1
            else:
                verdict, diff = "DIFF", diff + 1
                mism += 1
            print(f"  {row:8} {k:34} {fa:>8} {fb:>8}  {verdict}")
        summary[row] = f"{same_true} same, {diff} DIFF, {incon} inconclusive"
    print("[e2e_smoke] per row: " + "; ".join(f"{r}: {s}" for r, s in summary.items()))
    for e in errs:
        print(f"  FAILURE: {e}")
    return {"cases": cases, "mismatches": mism + len(errs)}
