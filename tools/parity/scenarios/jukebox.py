"""BLOCK-14: jukebox records, song timing, `has_record`, comparator output, hopper / `/item` / NBT insertion.

Songs come from the real jar (`data/minecraft/jukebox_song/*.json`: length and comparator output); each disc is run to the
ticks around the end of its song (length, length + 20 grace ticks). The comparator -> wire chain turns the comparator
signal into the block state `power` of the wire, which the harness compares.
"""
import json
import os
import zipfile
from pathlib import Path


def songs():
    z = zipfile.ZipFile(Path(os.environ.get("PUMPKIN_MC_JAR", os.path.expanduser("~/.cache/pumpkin-mc/versions/26.4.1/26.4.1.jar"))))
    out = []
    for n in sorted(z.namelist()):
        if n.startswith("data/minecraft/jukebox_song/") and n.endswith(".json"):
            j = json.loads(z.read(n))
            out.append((Path(n).stem, int(j["length_in_seconds"] * 20), j["comparator_output"]))
    return out


def register(add, ctx):
    Y = ctx.Y0
    sg = songs()

    def fx(ox, i):
        return ox + 1 + 3 * i

    def comp(x):
        return [f"setblock {x + 1} {Y} 3 comparator[facing=east,mode=compare]", f"setblock {x + 2} {Y} 3 redstone_wire"]

    for name, length, out in sg:
        item = f"music_disc_{name}"
        for t in sorted({1, 2, 21, length - 1, length, length + 1, length + 19, length + 20, length + 21, length + 25}):
            def build(ox, item=item):
                x = fx(ox, 0)
                return [f"setblock {x} {Y} 3 jukebox", f"item replace block {x} {Y} 3 container.0 with {item} 1"] + comp(x)
            add(f"jb_item_{name}", build, t)
        # loaded from NBT with progress already near the end
        for t in (1, 2, 3, 4, 25):
            def build(ox, item=item, length=length):
                x = fx(ox, 0)
                c = [f"setblock {x} {Y} 3 jukebox[has_record=true]{{RecordItem:{{id:\"minecraft:{item}\",count:1}},ticks_since_song_started:{length - 2}L}}"]
                c += [f"setblock {x + 3} {Y} 3 jukebox{{RecordItem:{{id:\"minecraft:{item}\",count:1}},ticks_since_song_started:{length + 18}L}}"]
                return c + comp(x)
            add(f"jb_nbt_{name}", build, t)
    # not a record / odd stacks / replacing and removing while playing
    first = sg[0]
    for item, n in (("stick", 1), ("dirt", 3), ("disc_fragment_5", 1), ("music_disc_13", 2), ("music_disc_13[custom_name='\"q\"']", 1), ("apple", 1)):
        def build(ox, item=item, n=n):
            x = fx(ox, 0)
            return [f"setblock {x} {Y} 3 jukebox", f"item replace block {x} {Y} 3 container.0 with {item} {n}"] + comp(x)
        for t in (1, 5, 30):
            add(f"jb_odd_{item.split('[')[0]}_{n}", build, t)
    for what, cmds in (("remove", ["item replace block {x} {Y} 3 container.0 with air"]),
                       ("replace", ["item replace block {x} {Y} 3 container.0 with music_disc_cat 1"]),
                       ("same", ["item replace block {x} {Y} 3 container.0 with music_disc_13 1"]),
                       ("setblock_air", ["setblock {x} {Y} 3 air"]), ("setblock_destroy", ["setblock {x} {Y} 3 air destroy"]),
                       ("state_false", ["setblock {x} {Y} 3 jukebox[has_record=false]"])):
        def build(ox, cmds=cmds):
            x = fx(ox, 0)
            c = [f"setblock {x} {Y} 3 jukebox", f"item replace block {x} {Y} 3 container.0 with music_disc_13 1"] + comp(x) + ["tick 30"]
            return c + [s.format(x=x, Y=Y) for s in cmds]
        for t in (1, 3, 25):
            add(f"jb_edit_{what}", build, t)
    # hopper in (top and side), hopper out (below), dropper in
    for t in (1, 5, 9, 20, 41):
        def build(ox):
            x = fx(ox, 0)
            return [f"setblock {x} {Y} 3 jukebox", f"setblock {x} {Y + 1} 3 hopper[facing=down]",
                    f"item replace block {x} {Y + 1} 3 container.0 with music_disc_13 1", f"item replace block {x} {Y + 1} 3 container.1 with music_disc_cat 1",
                    f"item replace block {x} {Y + 1} 3 container.2 with stick 1"] + comp(x)
        add("jb_hopper_in", build, t)
        def build(ox):
            x = fx(ox, 0)
            return [f"setblock {x} {Y + 1} 3 jukebox", f"item replace block {x} {Y + 1} 3 container.0 with music_disc_13 1",
                    f"setblock {x} {Y} 3 hopper[facing=down]", f"setblock {x} {Y - 0} 4 chest"] if False else \
                   [f"setblock {x} {Y + 1} 3 jukebox", f"item replace block {x} {Y + 1} 3 container.0 with music_disc_13 1",
                    f"setblock {x} {Y} 3 hopper[facing=east]", f"setblock {x + 1} {Y} 3 chest"]
        add("jb_hopper_out", build, t)
        def build(ox):
            x = fx(ox, 0)
            return [f"setblock {x} {Y} 3 jukebox", f"setblock {x - 1} {Y} 3 dropper[facing=east]",
                    f"item replace block {x - 1} {Y} 3 container.0 with music_disc_13 3", f"setblock {x - 1} {Y} 4 redstone_block"] + comp(x)
        add("jb_dropper_in", build, t)
