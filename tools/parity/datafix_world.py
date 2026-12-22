#!/usr/bin/env python3
"""End-to-end check of the old-world upgrade with a genuine old world.

A real vanilla server of an older version (jar in ~/.cache/pumpkin-mc/old/<version>.jar) builds a world with chests,
signs, spawners, renamed blocks, entities, game rules, scoreboard and world border. A copy of it is then opened by
vanilla 26.4 and another by Pumpkin, and the answers of both to the same `data get` / query commands are compared.

    python3 tools/parity/datafix_world.py 1.20.1 [--keep]
"""
import os
import queue
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import nbt  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
CACHE = Path(os.environ.get("PUMPKIN_MC_CACHE", Path.home() / ".cache/pumpkin-mc"))
WORK = REPO / ".local/datafix_world"
ANSI = re.compile(r"\x1b\[[0-9;]*m")
CURRENT_JAR = CACHE / "versions/26.4.1/server.jar"


class Server:
    def __init__(self, cwd, argv, ready):
        self.p = subprocess.Popen(argv, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, text=True, bufsize=1)
        self.q = queue.Queue()
        self.log = []
        threading.Thread(target=self._read, daemon=True).start()
        self.wait(ready, 600)

    def _read(self):
        for line in self.p.stdout:
            line = ANSI.sub("", line.rstrip("\n"))
            self.log.append(line)
            self.q.put(line)

    def wait(self, pattern, timeout):
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.q.get(timeout=1)
            except queue.Empty:
                if self.p.poll() is not None:
                    break
                continue
            if pattern in line:
                return line
        raise RuntimeError(f"no `{pattern}`; last output:\n" + "\n".join(self.log[-30:]))

    def send(self, command):
        self.p.stdin.write(command + "\n")
        self.p.stdin.flush()

    def ask(self, command, settle=0.4):
        """The feedback lines of one command."""
        while not self.q.empty():
            self.q.get()
        self.send(command)
        out, last = [], time.time()
        while time.time() - last < settle or not out and time.time() - last < 10:
            try:
                line = self.q.get(timeout=0.05)
            except queue.Empty:
                continue
            out.append(line.split("]: ", 1)[-1])
            last = time.time()
        return out

    def stop(self):
        if self.p.poll() is None:
            self.send("stop")
            try:
                self.p.wait(120)
            except subprocess.TimeoutExpired:
                self.p.kill()


def free_port():
    import socket
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def vanilla(root, jar, flat=True):
    root.mkdir(parents=True, exist_ok=True)
    (root / "eula.txt").write_text("eula=true\n")
    (root / "server.properties").write_text(
        f"server-port={free_port()}\nserver-ip=127.0.0.1\nonline-mode=false\nlevel-seed=1\nview-distance=4\n"
        "simulation-distance=4\npause-when-empty-seconds=-1\nspawn-protection=0\n"
        + ("level-type=minecraft\\:flat\n" if flat else ""))
    return Server(root, ["choom", "-n", "800", "--", "java", "-Xmx2g", "-jar", str(jar), "nogui"], "Done (")


def pumpkin(root, extra=""):
    binary = Path(os.environ.get("PUMPKIN_BIN", REPO / "target/debug/pumpkin"))
    (root / "pumpkin.toml").write_text(
        "[telemetry]\nenabled = false\n"
        f'[networking.java]\naddress = "127.0.0.1:{free_port()}"\nonline_mode = false\nencryption = false\n'
        "[networking.bedrock]\nenabled = false\n" + extra)
    return Server(root, ["choom", "-n", "800", "--", str(binary)], "Server is now running")


# --- the old world -------------------------------------------------------------------------------------------------

Y = -60  # the surface of a flat world is at y=-61


def build_commands(version):
    old = tuple(int(p) for p in version.split("."))
    cmds = ["forceload add 0 0 47 31", "difficulty hard", "gamerule keepInventory true", "gamerule mobGriefing false",
            "gamerule doDaylightCycle false", "gamerule randomTickSpeed 7", "gamerule doWeatherCycle false",
            "time set 13000", "worldborder set 5000", "weather clear 100000",
            'scoreboard objectives add kills dummy {"text":"Kills","color":"red"}',
            "scoreboard players set steve kills 5", "scoreboard objectives setdisplay sidebar kills",
            "team add red", "team modify red color red"]
    item = ('{id:"minecraft:diamond_sword",Count:1b,Slot:0b,tag:{Damage:5,RepairCost:3,Unbreakable:1b,'
            'Enchantments:[{id:"minecraft:sharpness",lvl:3s}],display:{Name:\'{"text":"Blade","color":"red"}\','
            'Lore:[\'{"text":"old"}\']}}}')
    items = [item,
             '{id:"minecraft:grass",Count:3b,Slot:1b}',
             '{id:"minecraft:chain",Count:4b,Slot:2b}',
             '{id:"minecraft:potion",Count:1b,Slot:3b,tag:{Potion:"minecraft:swiftness"}}',
             '{id:"minecraft:written_book",Count:1b,Slot:4b,tag:{title:"T",author:"a",pages:[\'{"text":"p1"}\']}}',
             '{id:"minecraft:firework_rocket",Count:1b,Slot:5b,tag:{Fireworks:{Flight:2b,Explosions:[{Type:1b,Colors:[I;255]}]}}}',
             '{id:"minecraft:player_head",Count:1b,Slot:6b,tag:{SkullOwner:{Name:"Bob",Id:[I;1,2,3,4],Properties:{textures:[{Value:"e30="}]}}}}',
             '{id:"minecraft:shulker_box",Count:1b,Slot:7b,tag:{BlockEntityTag:{Items:[{Slot:3b,id:"minecraft:grass",Count:2b}]}}}',
             '{id:"minecraft:white_banner",Count:1b,Slot:8b,tag:{BlockEntityTag:{Patterns:[{Pattern:"mr",Color:14}]}}}',
             '{id:"minecraft:leather_helmet",Count:1b,Slot:9b,tag:{display:{color:255},CustomModelData:4,Custom:"kept"}}',
             '{id:"minecraft:netherite_chestplate",Count:1b,Slot:10b,tag:{AttributeModifiers:[{AttributeName:"minecraft:generic.armor",Name:"x",Amount:2.0d,Operation:0,UUID:[I;1,2,3,4],Slot:"chest"}]}}',
             '{id:"minecraft:filled_map",Count:1b,Slot:11b,tag:{map:0}}']
    cmds.append(f"setblock 1 {Y} 1 chest{{Items:[{','.join(items)}],CustomName:'{{\"text\":\"Old chest\"}}'}}")
    if old >= (1, 20):
        sign = ("{front_text:{messages:['{\"text\":\"Hello\"}','{\"text\":\"World\"}','{\"text\":\"\"}','{\"text\":\"\"}'],"
                'color:"blue",has_glowing_text:1b}}')
    else:
        sign = ("{Text1:'{\"text\":\"Hello\"}',Text2:'{\"text\":\"World\"}',Text3:'{\"text\":\"\"}',Text4:'{\"text\":\"\"}',"
                'Color:"blue",GlowingText:1b}')
    cmds += [f"setblock 3 {Y} 1 oak_sign{sign}",
             f'setblock 5 {Y} 1 spawner{{SpawnData:{{entity:{{id:"minecraft:zombie",HandItems:[{{id:"minecraft:grass",Count:1b}},{{}}]}}}}}}',
             f'setblock 7 {Y} 1 furnace{{Items:[{{Slot:0b,id:"minecraft:chain",Count:1b}}],BurnTime:0s,CookTime:0s,CookTimeTotal:200s}}',
             f"setblock 9 {Y} 1 grass", f"setblock 11 {Y} 1 chain[axis=x]",
             f"setblock 13 {Y} 1 lectern{{Book:{{id:\"minecraft:written_book\",Count:1b,tag:{{title:\"L\",author:\"b\",pages:['{{\"text\":\"q\"}}']}}}},Page:0}}",
             f'setblock 15 {Y} 1 jukebox{{RecordItem:{{id:"minecraft:music_disc_cat",Count:1b}}}}']
    p = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b"
    summon = {
        "zombie": p + ',CanPickUpLoot:0b,HandItems:[{id:"minecraft:iron_sword",Count:1b,tag:{Damage:9}},{}],ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",Count:1b}],HandDropChances:[0.5f,0.085f],CustomName:\'{"text":"Old Zed"}\',ActiveEffects:[{Id:11b,Amplifier:1b,Duration:999999}],Attributes:[{Name:"minecraft:generic.max_health",Base:30.0d}],Health:25.0f,Tags:["z"]',
        "pig": p + ',Saddle:1b,Tags:["pig"]',
        "horse": p + ',Tame:1b,ArmorItem:{id:"minecraft:iron_horse_armor",Count:1b},SaddleItem:{id:"minecraft:saddle",Count:1b},Tags:["horse"]',
        "donkey": p + ',Tame:1b,ChestedHorse:1b,Items:[{Slot:2b,id:"minecraft:chain",Count:2b}],Tags:["donkey"]',
        "villager": p + ',VillagerData:{level:2,profession:"minecraft:farmer",type:"minecraft:plains"},Xp:5,Offers:{Recipes:[{buy:{id:"minecraft:wheat",Count:20b},sell:{id:"minecraft:scute",Count:1b},maxUses:16}]},Tags:["villager"]',
        "item_frame": 'Facing:1b,Invulnerable:1b,Item:{id:"minecraft:grass",Count:1b},Tags:["frame"]',
        "armor_stand": 'NoGravity:1b,Invulnerable:1b,ArmorItems:[{},{},{},{id:"minecraft:leather_helmet",Count:1b,tag:{display:{color:255}}}],Tags:["stand"]',
        "item": 'Item:{id:"minecraft:chain",Count:5b},Age:-32768s,PickupDelay:32767s,NoGravity:1b,Tags:["item"]',
        "boat": 'Type:"spruce",NoGravity:1b,Invulnerable:1b,Tags:["boat"]',
        "cat": p + ',CatType:3,Tags:["cat"]',
        "wandering_trader": p + ',Tags:["trader"]',
    }
    for n, (kind, data) in enumerate(summon.items()):
        cmds.append(f"summon {kind} {2 + 3 * n} {Y} 8 {{{data}}}")
    return cmds


def check_commands(version):
    cmds = [f"data get block {x} {Y} 1 {key}".strip() for x, key in
            ((1, "Items"), (1, "CustomName"), (3, "front_text"), (5, "SpawnData.entity.equipment"), (7, "Items"), (13, "Book"),
             (15, "RecordItem"))]
    cmds += [f"execute if block {x} {Y} 1 {state}" for x, state in ((9, "short_grass"), (11, "iron_chain[axis=x]"))]
    for tag, keys in (("z", ("equipment", "drop_chances", "active_effects", "CustomName", "Health", "attributes[{id:\"minecraft:max_health\"}].base")),
                      ("pig", ("equipment",)), ("horse", ("equipment",)), ("donkey", ("Items",)),
                      ("villager", ("Offers.Recipes[0].sell",)), ("frame", ("Item",)), ("stand", ("equipment",)),
                      ("item", ("Item",)), ("cat", ("variant",))):
        cmds += [f"data get entity @e[tag={tag},limit=1] {key}" for key in keys]
    cmds += ["execute if entity @e[type=spruce_boat,tag=boat]", "gamerule keep_inventory", "gamerule mob_griefing",
             "gamerule advance_time", "gamerule random_tick_speed", "gamerule advance_weather", "worldborder get",
             "scoreboard players get steve kills", "difficulty", "team list"]
    return cmds


def normalise(lines):
    """The answer of a command without log prefixes and with SNBT brought to one spelling."""
    out = []
    for line in lines:
        line = line.removeprefix("System chat: ")
        m = re.match(r".*?has the following (?:block|entity) data: (.*)$", line)
        if m:
            try:
                out.append(canon(nbt.parse_snbt(m.group(1))))
            except ValueError:
                out.append(m.group(1))
            continue
        out.append(line)
    return out


def canon(tagged):
    kind, value = tagged
    if kind == 10:
        # this server writes some empty defaults vanilla leaves out
        value = {k: v for k, v in value.items() if not (
            k == "components" and not v[1] or k in ("colors", "flags", "strings") and not v[1][1])}
        # a component that only has text is the same component as the plain string
        if set(value) == {"text"}:
            return canon(value["text"])
        return "{" + ",".join(f"{k}:{canon(v)}" for k, v in sorted(value.items())) + "}"
    if kind == 9:
        return "[" + ",".join(canon(v) for v in value[1]) + "]"
    # countdowns depend on how long the chunk has been loaded
    return f"{kind}:{value}"


def upgraded(root, side, version):
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copytree(WORK / version / "old/world", root / "world")
    server = vanilla(root, CURRENT_JAR) if side == "vanilla" else pumpkin(root)
    try:
        time.sleep(8)  # the forced chunks and their entities load
        answers = {c: normalise(server.ask(c)) for c in check_commands(version)}
        # effect durations count down while the chunk is loaded
        return {c: [re.sub(r"duration:3:\d+", "duration:_", a) for a in v] for c, v in answers.items()}
    finally:
        server.stop()
        (WORK / version / f"{side}.log").write_text("\n".join(server.log))


def main():
    version = sys.argv[1]
    base = WORK / version
    if not (base / "old/world/level.dat").exists():
        shutil.rmtree(base / "old", ignore_errors=True)
        server = vanilla(base / "old", CACHE / f"old/{version}.jar")
        try:
            for command in build_commands(version):
                answer = server.ask(command)
                if any(w in " ".join(answer) for w in ("Unknown", "Incorrect", "Invalid", "Expected")):
                    print("OLD", command[:90], "->", answer)
            time.sleep(3)
            server.ask("save-all flush", 3)
        finally:
            server.stop()
            (base / "build.log").write_text("\n".join(server.log))
    a = upgraded(base / "vanilla", "vanilla", version)
    b = upgraded(base / "pumpkin", "pumpkin", version)
    bad = 0
    for command in a:
        if a[command] != b[command]:
            bad += 1
            x, y = str(a[command]), str(b[command])
            at = max(next((i for i, (c, d) in enumerate(zip(x, y)) if c != d), min(len(x), len(y))) - 150, 0)
            print(f"DIFF {command}\n  vanilla {x[at:at + 700]}\n  pumpkin {y[at:at + 700]}")
    print(f"datafix_world {version}: {len(a)} checks, {bad} differences")
    if "--keep" not in sys.argv:
        for side in ("vanilla", "pumpkin"):
            shutil.rmtree(base / side, ignore_errors=True)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
