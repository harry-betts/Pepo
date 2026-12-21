"""Redstone / block-tick behaviour: the same command script (setblock/fill + server ticks) is run on the real vanilla dedicated
server (frozen ticking, `tick step`) and on an in-process Pumpkin server (`pumpkin-parity redstone`); the saved blocks of every
scenario area are compared per position.

Each scenario instance lives in its own chunk (index i -> chunk (i, 0), y 199..207) so instances do not interfere. Several
instances of one circuit with different tick counts expose timing (repeater delays, observer pulses, piston movement,
delayed lamp-off, ...). Use `--show N` for more differing positions.
"""
import collections
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import anvil  # noqa: E402
import vanilla_world  # noqa: E402

NAME = "redstone_world"
AREA = "block tick / redstone behaviour (pumpkin-core block logic) vs vanilla dedicated server"
SEED = 12345
Y0 = 200


def scenarios():
    """-> list of (name, setup commands (absolute coords), ticks)."""
    out = []

    def add(name, build, ticks):
        out.append((name, build, ticks))

    for delay in (1, 2, 3, 4):
        for t in (1, 2, 3, 4, 6, 9, 14):
            def build(ox, delay=delay):
                y = Y0
                c = [f"setblock {ox + 0} {y} 3 redstone_wire", f"setblock {ox + 1} {y} 3 redstone_wire",
                     f"setblock {ox + 2} {y} 3 repeater[facing=west,delay={delay}]",
                     f"setblock {ox + 3} {y} 3 redstone_wire", f"setblock {ox + 4} {y} 3 redstone_wire",
                     f"setblock {ox + 5} {y} 3 repeater[facing=west,delay=1]", f"setblock {ox + 6} {y} 3 redstone_wire",
                     f"setblock {ox + 7} {y} 3 redstone_lamp",
                     f"setblock {ox - 1} {y} 3 redstone_block"]
                return c
            add(f"repeater_chain_d{delay}", build, t)
    for t in (0, 1, 2, 3, 4, 5, 8, 12):
        def build(ox):
            y = Y0
            c = [f"setblock {ox} {y} 3 redstone_block"]
            for i in range(1, 19):
                c.append(f"setblock {ox + i} {y} 3 redstone_wire")
            return c
        add("wire_decay_line", build, t)
    for t in (1, 2, 3, 4, 5, 6, 8):
        def build(ox):
            y = Y0
            c = [f"setblock {ox + 1} {y} 3 redstone_block", f"setblock {ox + 2} {y} 3 redstone_torch[lit=true]"]
            c += [f"setblock {ox + 3} {y} 3 redstone_wire", f"setblock {ox + 4} {y} 3 redstone_torch[lit=true]",
                  f"setblock {ox + 5} {y} 3 redstone_wire", f"setblock {ox + 6} {y} 3 redstone_lamp"]
            return c
        add("torch_chain_toggle", build, t)
    for t in (0, 1, 2, 3, 4, 5, 6, 8):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 piston[facing=east]", f"setblock {ox + 2} {y} 3 gold_block",
                    f"setblock {ox + 3} {y} 3 gold_block", f"setblock {ox + 1} {y + 1} 3 redstone_block"]
        add("piston_push", build, t)
    for t in (0, 1, 2, 3, 4, 6, 9):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {y} 3 slime_block",
                    f"setblock {ox + 3} {y} 3 gold_block", f"setblock {ox + 1} {y + 1} 3 redstone_block",
                    "tick 6", f"setblock {ox + 1} {y + 1} 3 air"]
        add("sticky_piston_retract", build, t)
    for t in (0, 1, 2, 3, 4, 5, 6):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 redstone_lamp", f"setblock {ox + 1} {y + 1} 3 redstone_block",
                    "tick 3", f"setblock {ox + 1} {y + 1} 3 air"]
        add("lamp_delayed_off", build, t)
    for t in (0, 1, 2, 3, 4, 5):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 observer[facing=east]", f"setblock {ox + 3} {y} 3 redstone_wire",
                    f"setblock {ox + 2} {y} 3 stone"]
        add("observer_pulse", build, t)
    for t in (0, 1, 2, 3, 4, 6):
        def build(ox):
            y = Y0
            c = [f"setblock {ox + 1} {y} 3 comparator[facing=east,mode=compare]",
                 f"setblock {ox + 0} {y} 3 redstone_block", f"setblock {ox + 2} {y} 3 redstone_wire"]
            c += [f"setblock {ox + 1} {y} 2 repeater[facing=south,delay=1]", f"setblock {ox + 1} {y} 1 redstone_block"]
            return c
        add("comparator_modes", build, t)
    for t in (0, 1, 2):
        def build(ox):
            y = Y0
            c = [f"setblock {ox} {y} 3 redstone_block"]
            c += [f"setblock {ox + i} {y} 3 powered_rail" for i in range(1, 12)]
            return c
        add("powered_rail_line", build, t)
    for t in (0, 1, 2, 3):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 oak_door[facing=east,half=lower]", f"setblock {ox + 2} {y} 3 oak_trapdoor[facing=east]",
                    f"setblock {ox + 3} {y} 3 oak_fence_gate[facing=east]", f"setblock {ox} {y + 1} 3 redstone_block",
                    f"setblock {ox + 1} {y + 1} 3 redstone_block", f"setblock {ox + 2} {y + 1} 3 redstone_block",
                    f"setblock {ox + 3} {y + 1} 3 redstone_block"]
        add("door_trapdoor_gate_power", build, t)
    # --- fluids and gravity (block ticks beyond redstone) ---
    def walls(ox):
        # glass ring so a fluid cannot run onto the neighbouring instance's floor
        y = Y0
        return [f"fill {ox - 1} {y} 1 {ox + 12} {y + 1} 1 glass", f"fill {ox - 1} {y} 11 {ox + 12} {y + 1} 11 glass",
                f"fill {ox - 1} {y} 1 {ox - 1} {y + 1} 11 glass", f"fill {ox + 12} {y} 1 {ox + 12} {y + 1} 11 glass"]
    for t in (1, 5, 10, 20, 40):
        def build(ox):
            return walls(ox) + [f"setblock {ox + 6} {Y0} 6 water"]
        add("water_flow_flat", build, t)
    for t in (5, 30, 60, 120):
        def build(ox):
            return walls(ox) + [f"setblock {ox + 6} {Y0} 6 lava"]
        add("lava_flow_flat", build, t)
    for t in (5, 10, 20, 40):
        def build(ox):
            # a source on a 3-high pillar: falling column + spread at the bottom
            return walls(ox) + [f"fill {ox + 6} {Y0} 6 {ox + 6} {Y0 + 2} 6 stone", f"setblock {ox + 6} {Y0 + 3} 6 water"]
        add("water_fall_pillar", build, t)
    for t in (2, 10, 20, 40):
        def build(ox):
            return [f"setblock {ox + 3} {Y0 + 5} 3 sand", f"setblock {ox + 5} {Y0 + 5} 3 gravel",
                    f"setblock {ox + 7} {Y0 + 4} 3 red_sand", f"setblock {ox + 9} {Y0 + 5} 3 white_concrete_powder"]
        add("falling_blocks", build, t)
    for t in (5, 20, 40):
        def build(ox):
            # water meeting lava: cobblestone / obsidian / stone generation
            return walls(ox) + [f"setblock {ox + 3} {Y0} 6 lava", f"setblock {ox + 8} {Y0} 6 water"]
        add("water_meets_lava", build, t)
    for t in (2, 10, 30):
        def build(ox):
            return walls(ox) + [f"setblock {ox + 5} {Y0} 5 white_concrete_powder", f"setblock {ox + 6} {Y0} 5 water"]
        add("concrete_powder_water", build, t)
    # --- more redstone components (block states only) ---
    for t in (0, 1, 2, 4):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 note_block", f"setblock {ox + 3} {y} 3 dropper[facing=up]",
                    f"setblock {ox + 5} {y} 3 dispenser[facing=up]", f"setblock {ox + 7} {y} 3 hopper",
                    f"setblock {ox + 9} {y} 3 copper_bulb", f"setblock {ox + 11} {y} 3 bell[attachment=floor]",
                    f"setblock {ox + 1} {y} 4 redstone_block", f"setblock {ox + 3} {y} 4 redstone_block",
                    f"setblock {ox + 5} {y} 4 redstone_block", f"setblock {ox + 7} {y} 4 redstone_block",
                    f"setblock {ox + 9} {y} 4 redstone_block", f"setblock {ox + 11} {y} 4 redstone_block"]
        add("powered_components", build, t)
    for t in (1, 3, 5, 8):
        def build(ox):
            y = Y0
            # lamp turning off (4 tick delay) and a torch inverter chain after the power source is removed
            return [f"setblock {ox + 1} {y} 3 redstone_block", f"setblock {ox + 2} {y} 3 redstone_lamp",
                    f"setblock {ox + 5} {y} 3 redstone_block", f"setblock {ox + 6} {y} 3 redstone_wire",
                    f"setblock {ox + 7} {y} 3 stone", f"setblock {ox + 8} {y} 3 redstone_wall_torch[facing=east]",
                    "tick 6", f"setblock {ox + 1} {y} 3 air", f"setblock {ox + 5} {y} 3 air"]
        add("power_removed", build, t)
    for t in (1, 2, 3, 5, 8, 12):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {y} 3 slime_block",
                    f"setblock {ox + 2} {y + 1} 3 gold_block", f"setblock {ox + 3} {y} 3 honey_block",
                    f"setblock {ox + 3} {y + 1} 3 iron_block", f"setblock {ox + 1} {y + 1} 3 redstone_block",
                    "tick 6", f"setblock {ox + 1} {y + 1} 3 air"]
        add("sticky_piston_slime_retract", build, t)
    for t in (2, 4, 8, 12, 20):
        def build(ox):
            y = Y0
            # observer clock: two observers facing each other
            return [f"setblock {ox + 3} {y} 3 observer[facing=east]", f"setblock {ox + 4} {y} 3 observer[facing=west]",
                    f"setblock {ox + 2} {y} 3 redstone_lamp", f"setblock {ox + 5} {y} 3 redstone_lamp"]
        add("observer_clock", build, t)
    for t in (1, 2, 4, 8):
        def build(ox):
            y = Y0
            # comparator subtract mode and a repeater lock
            return [f"setblock {ox + 1} {y} 3 redstone_block", f"setblock {ox + 2} {y} 3 redstone_wire",
                    f"setblock {ox + 3} {y} 3 redstone_wire", f"setblock {ox + 4} {y} 3 redstone_wire",
                    f"setblock {ox + 5} {y} 3 comparator[facing=west,mode=subtract]", f"setblock {ox + 6} {y} 3 redstone_wire",
                    f"setblock {ox + 5} {y} 5 redstone_block", f"setblock {ox + 5} {y} 4 redstone_wire",
                    f"setblock {ox + 1} {y} 8 redstone_block", f"setblock {ox + 2} {y} 8 repeater[facing=west]",
                    f"setblock {ox + 3} {y} 8 redstone_lamp", f"setblock {ox + 2} {y} 9 repeater[facing=north]",
                    f"setblock {ox + 2} {y} 10 redstone_block"]
        add("comparator_subtract_repeater_lock", build, t)
    # Only the priming phase: the explosion itself (fuse 80) breaks blocks along randomly weighted rays from a
    # randomly hopped entity position, so its block result is not comparable across two servers.
    for t in (5, 20, 60):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 5} {y} 5 tnt", f"setblock {ox + 5} {y} 6 redstone_block",
                    f"setblock {ox + 7} {y} 5 gold_block", f"setblock {ox + 5} {y} 3 glass"]
        add("tnt_primed_explosion", build, t)
    # --- containers (block entity contents and timers) ---
    for t in (1, 4, 8, 9, 16, 17, 40, 80):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 3} {y} 3 chest", f"setblock {ox + 3} {y + 1} 3 hopper[facing=down]",
                    f"item replace block {ox + 3} {y + 1} 3 container.0 with stone 8",
                    f"item replace block {ox + 3} {y + 1} 3 container.2 with oak_planks 3",
                    # sideways chain into a second chest
                    f"setblock {ox + 8} {y} 6 chest", f"setblock {ox + 7} {y} 6 hopper[facing=east]",
                    f"setblock {ox + 6} {y} 6 hopper[facing=east]",
                    f"item replace block {ox + 6} {y} 6 container.0 with iron_ingot 5"]
        add("hopper_transfer", build, t)
    for t in (1, 10, 100, 199, 200, 201, 210, 400):
        def build(ox):
            y = Y0
            c = []
            for i, kind in enumerate(("furnace", "smoker", "blast_furnace")):
                x = ox + 2 + i * 3
                c += [f"setblock {x} {y} 3 {kind}",
                      f"item replace block {x} {y} 3 container.0 with {'beef' if kind == 'smoker' else 'raw_iron'} 3",
                      f"item replace block {x} {y} 3 container.1 with coal 1"]
            return c
        add("furnace_cooking", build, t)
    for t in (1, 2, 4, 6, 12):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 3} {y} 3 dropper[facing=east]", f"setblock {ox + 4} {y} 3 chest",
                    f"item replace block {ox + 3} {y} 3 container.0 with diamond 4",
                    f"setblock {ox + 3} {y + 1} 3 redstone_block"]
        add("dropper_into_chest", build, t)
    # --- more redstone components (comparators on containers, piston limits, pulses, climbing, strong/weak power) ---
    for slots in (0, 1, 5, 14, 27):
        for t in (1, 3):
            def build(ox, slots=slots):
                y = Y0
                c = [f"setblock {ox + 1} {y} 3 chest", f"setblock {ox + 2} {y} 3 comparator[facing=east,mode=compare]",
                     f"setblock {ox + 3} {y} 3 redstone_wire", f"setblock {ox + 4} {y} 3 redstone_lamp"]
                c += [f"item replace block {ox + 1} {y} 3 container.{i} with stone 64" for i in range(slots)]
                return c
            add(f"comparator_chest_{slots}", build, t)
    for n in (11, 12, 13):
        for t in (1, 3, 6):
            def build(ox, n=n):
                y = Y0
                c = [f"setblock {ox} {y} 3 piston[facing=east]"]
                c += [f"setblock {ox + 1 + i} {y} 3 gold_block" for i in range(n)]
                c += [f"setblock {ox} {y + 1} 3 redstone_block"]
                return c
            add(f"piston_chain_{n}", build, t)
    for t in (0, 1, 2, 3, 5):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 piston[facing=east]", f"setblock {ox + 2} {y} 3 gold_block",
                    f"setblock {ox + 1} {y + 2} 3 redstone_block"]
        add("piston_quasi_connectivity", build, t)
    for delay in (1, 2, 4):
        for t in (1, 2, 3, 4, 5, 7, 9):
            def build(ox, delay=delay):
                y = Y0
                return [f"setblock {ox + 2} {y} 3 repeater[facing=west,delay={delay}]", f"setblock {ox + 3} {y} 3 redstone_wire",
                        f"setblock {ox + 4} {y} 3 redstone_lamp", f"setblock {ox + 1} {y} 3 redstone_wire",
                        f"setblock {ox} {y} 3 redstone_block", "tick 1", f"setblock {ox} {y} 3 air"]
            add(f"short_pulse_repeater_d{delay}", build, t)
    for kind in ("stone", "glass", "stone_slab[type=bottom]", "stone_slab[type=top]", "oak_stairs[facing=east]", "hopper", "sticky_piston[facing=up]"):
        def build(ox, kind=kind):
            y = Y0
            return [f"setblock {ox} {y} 3 redstone_block", f"setblock {ox + 1} {y} 3 redstone_wire",
                    f"setblock {ox + 2} {y} 3 {kind}", f"setblock {ox + 2} {y + 1} 3 redstone_wire",
                    f"setblock {ox + 3} {y + 1} 3 redstone_lamp"]
        add("wire_climb_" + kind.split("[")[0] + ("_top" if "top" in kind else ""), build, 2)
    for t in (0, 1, 2, 4):
        def build(ox):
            y = Y0
            # strong power (repeater) vs weak power (wire) into a solid block, read by lamp/torch/wire neighbours
            c = [f"setblock {ox} {y} 3 redstone_block", f"setblock {ox + 1} {y} 3 repeater[facing=east,delay=1]",
                 f"setblock {ox + 2} {y} 3 stone", f"setblock {ox + 2} {y} 4 redstone_wire", f"setblock {ox + 2} {y} 2 redstone_lamp",
                 f"setblock {ox + 3} {y} 3 redstone_lamp",
                 f"setblock {ox} {y} 7 redstone_block", f"setblock {ox + 1} {y} 7 redstone_wire", f"setblock {ox + 2} {y} 7 stone",
                 f"setblock {ox + 3} {y} 7 redstone_lamp", f"setblock {ox + 2} {y} 8 redstone_lamp", f"setblock {ox + 2} {y} 6 redstone_torch[lit=true]"]
            return c
        add("strong_weak_power", build, t)
    for kind in ("stone_button", "oak_button", "lever", "stone_pressure_plate", "oak_pressure_plate", "heavy_weighted_pressure_plate[power=9]", "light_weighted_pressure_plate[power=1]"):
        for t in (0, 1, 21, 41):
            def build(ox, kind=kind):
                y = Y0
                state = "" if "[" in kind else ("[powered=true]" if ("button" in kind or kind == "lever" or "pressure" in kind) else "")
                return [f"setblock {ox + 1} {y} 3 {kind}{state}", f"setblock {ox + 2} {y} 3 redstone_wire",
                        f"setblock {ox + 3} {y} 3 redstone_lamp"]
            add("powered_input_" + kind.split("[")[0], build, t)
    for t in (1, 5, 21, 41):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 detector_rail[shape=east_west]", f"setblock {ox} {y} 3 rail[shape=east_west]",
                    f"setblock {ox + 2} {y} 3 rail[shape=east_west]", f"setblock {ox + 1} {y} 4 redstone_wire",
                    f"setblock {ox + 3} {y} 3 redstone_lamp", f"setblock {ox + 1} {y - 0} 2 redstone_lamp",
                    f"summon minecart {ox + 1.5} {y + 0.1} 3.5 {{NoGravity:1b,Motion:[0.0,0.0,0.0]}}"]
        add("detector_rail_cart", build, t)
    for t in (1, 5, 21, 41):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 stone_pressure_plate", f"setblock {ox + 2} {y} 3 redstone_wire",
                    f"setblock {ox + 3} {y} 3 redstone_lamp",
                    f"summon armor_stand {ox + 1.5} {y} 3.5 {{NoGravity:1b,Marker:0b}}"]
        add("pressure_plate_entity", build, t)
    for t in (1, 3, 5, 12):
        def build(ox):
            y = Y0
            c = [f"setblock {ox + 1} {y} 3 tripwire_hook[facing=east,attached=false,powered=false]"]
            c += [f"setblock {ox + 2 + i} {y} 3 tripwire" for i in range(3)]
            c += [f"setblock {ox + 5} {y} 3 tripwire_hook[facing=west,attached=false,powered=false]",
                  f"setblock {ox + 1} {y + 1} 3 redstone_wire", f"setblock {ox + 1} {y + 2} 3 redstone_lamp",
                  f"summon armor_stand {ox + 3.5} {y} 3.5 {{NoGravity:1b}}"]
            return c
        add("tripwire_entity", build, t)
    for t in (1, 5, 12, 25):
        def build(ox):
            y = Y0
            c = [f"setblock {ox + 1} {y} 3 tripwire_hook[facing=east,attached=false,powered=false]"]
            c += [f"setblock {ox + 2 + i} {y} 3 tripwire" for i in range(3)]
            c += [f"setblock {ox + 5} {y} 3 tripwire_hook[facing=west,attached=false,powered=false]",
                  f"setblock {ox + 1} {y + 1} 3 redstone_wire", f"setblock {ox + 1} {y + 2} 3 redstone_lamp"]
            return c
        add("tripwire_idle", build, t)
    # --- comparator readings of non-container blocks ---
    readers = {
        "composter": [f"composter[level={n}]" for n in (0, 1, 4, 7, 8)],
        "cauldron": ["cauldron", "water_cauldron[level=1]", "water_cauldron[level=2]", "water_cauldron[level=3]", "lava_cauldron", "powder_snow_cauldron[level=2]"],
        "cake": [f"cake[bites={n}]" for n in (0, 1, 3, 6)],
        "beehive": [f"beehive[honey_level={n}]" for n in (0, 3, 5)],
        "respawn_anchor": [f"respawn_anchor[charges={n}]" for n in (0, 2, 4)],
        "end_portal_frame": ["end_portal_frame[eye=false]", "end_portal_frame[eye=true]"],
        "lectern": ["lectern[has_book=false]", "lectern[has_book=true]"],
        "brewing_stand": ["brewing_stand[has_bottle_0=true,has_bottle_2=true]"],
    }
    for name, states in readers.items():
        for st in states:
            def build(ox, st=st):
                y = Y0
                return [f"setblock {ox + 1} {y} 3 {st}", f"setblock {ox + 2} {y} 3 comparator[facing=east,mode=compare]",
                        f"setblock {ox + 3} {y} 3 redstone_wire", f"setblock {ox + 4} {y} 3 redstone_lamp"]
            add("comparator_reads_" + name, build, 3)
    for kind, items in (("barrel", 14), ("hopper", 3), ("dispenser", 9), ("furnace", 2), ("jukebox", 1)):
        def build(ox, kind=kind, items=items):
            y = Y0
            c = [f"setblock {ox + 1} {y} 3 {kind}", f"setblock {ox + 2} {y} 3 comparator[facing=east,mode=compare]",
                 f"setblock {ox + 3} {y} 3 redstone_wire", f"setblock {ox + 4} {y} 3 redstone_lamp"]
            if kind == "jukebox":
                c.append(f"item replace block {ox + 1} {y} 3 container.0 with music_disc_13")
            else:
                c += [f"item replace block {ox + 1} {y} 3 container.{i} with stone 64" for i in range(min(items, 4 if kind != "barrel" else 27))]
            return c
        add("comparator_reads_" + kind, build, 3)
    # --- daylight detector (time pinned), target block, lightning rod, sculk sensor ---
    # Daylight detectors read the lighting engine (sky light inside the cells of non-full blocks).
    light_dur = (25, 100, 300)
    for inv, cover, dur in [(i, c, d) for i in ("false", "true") for c in ("none", "stone", "glass") for d in light_dur]:
        if True:
            def build(ox, inv=inv, cover=cover):
                y = Y0
                c = [f"setblock {ox + 1} {y} 3 daylight_detector[inverted={inv}]", f"setblock {ox + 2} {y} 3 redstone_wire",
                     f"setblock {ox + 3} {y} 3 redstone_lamp"]
                if cover != "none":
                    c.append(f"setblock {ox + 1} {y + 1} 3 {cover}")
                return c
            add(f"daylight_{inv}_{cover}", build, dur)
    for t in (1, 3, 8, 12):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 target", f"setblock {ox + 2} {y} 3 redstone_wire", f"setblock {ox + 3} {y} 3 redstone_lamp",
                    f"summon arrow {ox + 1.5} {y + 1.5} 3.5 {{Motion:[0.0,-1.5,0.0],NoGravity:1b}}"]
        add("target_arrow", build, t)
    for t in (1, 5, 11):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 lightning_rod", f"setblock {ox + 2} {y} 3 redstone_wire", f"setblock {ox + 3} {y} 3 redstone_lamp",
                    f"summon lightning_bolt {ox + 1.5} {y} 3.5"]
        add("lightning_rod_strike", build, t)
    for t in (1, 5, 12, 45):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 sculk_sensor", f"setblock {ox + 2} {y} 3 comparator[facing=east,mode=compare]",
                    f"setblock {ox + 3} {y} 3 redstone_wire", f"setblock {ox + 4} {y} 3 redstone_lamp",
                    "tick 2", f"setblock {ox + 1} {y} 5 stone", f"setblock {ox + 1} {y} 5 air"]
        add("sculk_sensor_vibration", build, t)
    # --- containers: sided inventories, locking, stack limits, chains, pulling from above ---
    def box(name, ts, build):
        for t in ts:
            add(name, build, t)
    ts = (1, 8, 9, 17, 40)
    for kind in ("furnace", "blast_furnace", "smoker"):
        def build(ox, kind=kind):
            y = Y0
            ing = "beef" if kind == "smoker" else "raw_iron"
            return [f"setblock {ox + 2} {y} 3 {kind}",
                    # top hopper -> input slot, side hopper -> fuel slot, bottom hopper pulls the output
                    f"setblock {ox + 2} {y + 1} 3 hopper[facing=down]", f"item replace block {ox + 2} {y + 1} 3 container.0 with {ing} 8",
                    f"setblock {ox + 1} {y} 3 hopper[facing=east]", f"item replace block {ox + 1} {y} 3 container.0 with coal 8",
                    f"setblock {ox + 2} {y - 0} 4 hopper[facing=north]"]
        box(f"hopper_sided_{kind}", ts, build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y + 1} 3 furnace", f"item replace block {ox + 2} {y + 1} 3 container.2 with iron_ingot 6",
                f"setblock {ox + 2} {y} 3 hopper[facing=down]", f"setblock {ox + 2} {y - 0} 4 chest"]
    box("hopper_pulls_furnace_output", ts, build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y} 3 brewing_stand", f"setblock {ox + 2} {y + 1} 3 hopper[facing=down]",
                f"item replace block {ox + 2} {y + 1} 3 container.0 with nether_wart 4",
                f"setblock {ox + 1} {y} 3 hopper[facing=east]", f"item replace block {ox + 1} {y} 3 container.0 with blaze_powder 4"]
    box("hopper_brewing_stand", ts, build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y} 3 jukebox", f"setblock {ox + 1} {y} 3 hopper[facing=east]",
                f"item replace block {ox + 1} {y} 3 container.0 with music_disc_13 1",
                f"item replace block {ox + 1} {y} 3 container.1 with music_disc_cat 1"]
    box("hopper_into_jukebox", ts, build)
    for kind in ("barrel", "trapped_chest", "dropper", "dispenser", "hopper[facing=east]", "shulker_box", "ender_chest", "crafter", "decorated_pot", "chiseled_bookshelf[facing=south]"):
        def build(ox, kind=kind):
            y = Y0
            return [f"setblock {ox + 2} {y} 3 {kind}", f"setblock {ox + 1} {y} 3 hopper[facing=east]",
                    f"item replace block {ox + 1} {y} 3 container.0 with stone 5", f"item replace block {ox + 1} {y} 3 container.1 with oak_planks 3",
                    f"item replace block {ox + 1} {y} 3 container.2 with book 2"]
        box("hopper_into_" + kind.split("[")[0], (1, 9, 25), build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y} 3 chest[type=left,facing=south]", f"setblock {ox + 3} {y} 3 chest[type=right,facing=south]",
                f"setblock {ox + 2} {y + 1} 3 hopper[facing=down]", f"item replace block {ox + 2} {y + 1} 3 container.0 with stone 20",
                f"setblock {ox + 3} {y + 1} 3 hopper[facing=down]", f"item replace block {ox + 3} {y + 1} 3 container.0 with iron_ingot 20"]
    box("hopper_double_chest", (1, 9, 17, 33, 60), build)
    def build(ox):
        y = Y0
        c = [f"setblock {ox + 2} {y} 3 hopper[facing=east]", f"setblock {ox + 3} {y} 3 chest",
             f"setblock {ox + 2} {y + 1} 3 redstone_block", f"item replace block {ox + 2} {y} 3 container.0 with stone 7"]
        return c
    box("hopper_locked", (1, 9, 17), build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y} 3 hopper[facing=east]", f"setblock {ox + 3} {y} 3 chest",
                f"setblock {ox + 2} {y + 1} 3 chest", f"item replace block {ox + 2} {y + 1} 3 container.0 with stone 9",
                f"item replace block {ox + 2} {y + 1} 3 container.1 with iron_ingot 3"]
    box("hopper_pulls_from_above", (1, 9, 17, 33), build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y} 3 hopper[facing=east]", f"setblock {ox + 3} {y} 3 chest",
                f"summon item {ox + 2.5} {y + 1.2} 3.5 {{Item:{{id:\"minecraft:stone\",count:3}},Motion:[0.0,0.0,0.0]}}"]
    box("hopper_collects_item_entity", (1, 5, 9, 17), build)
    for n in (3, 5):
        def build(ox, n=n):
            y = Y0
            c = [f"setblock {ox + 1 + i} {y} 3 hopper[facing=east]" for i in range(n)]
            c += [f"setblock {ox + 1 + n} {y} 3 chest", f"item replace block {ox + 1} {y} 3 container.0 with stone 40",
                  f"item replace block {ox + 1} {y} 3 container.1 with iron_ingot 24"]
            return c
        box(f"hopper_chain_{n}", (1, 8, 17, 40, 80), build)
    def build(ox):
        y = Y0
        c = [f"setblock {ox + 2} {y} 3 hopper[facing=east]", f"setblock {ox + 3} {y} 3 chest"]
        c += [f"item replace block {ox + 3} {y} 3 container.{i} with dirt 64" for i in range(26)]
        c += [f"item replace block {ox + 3} {y} 3 container.26 with stone 60",
              f"item replace block {ox + 2} {y} 3 container.0 with stone 10", f"item replace block {ox + 2} {y} 3 container.1 with iron_ingot 3"]
        return c
    box("hopper_into_nearly_full_chest", (1, 9, 17, 33), build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y} 3 hopper[facing=east]", f"setblock {ox + 3} {y} 3 chest",
                f"item replace block {ox + 2} {y} 3 container.0 with egg 16", f"item replace block {ox + 2} {y} 3 container.1 with ender_pearl 15",
                f"item replace block {ox + 2} {y} 3 container.2 with diamond_sword 1", f"item replace block {ox + 2} {y} 3 container.3 with shulker_box 1",
                f"item replace block {ox + 3} {y} 3 container.0 with egg 10"]
    box("hopper_stack_limits", (1, 9, 17, 25, 33), build)
    def build(ox):
        y = Y0
        return [f"setblock {ox + 2} {y} 3 shulker_box", f"setblock {ox + 1} {y} 3 hopper[facing=east]",
                f"item replace block {ox + 1} {y} 3 container.0 with shulker_box 1", f"item replace block {ox + 1} {y} 3 container.1 with stone 4"]
    box("hopper_shulker_into_shulker", (1, 9, 17), build)
    for facing in ("east", "north"):
        for kind in ("dropper", "dispenser"):
            def build(ox, facing=facing, kind=kind):
                y = Y0
                c = [f"setblock {ox + 2} {y} 3 {kind}[facing={facing}]", f"setblock {ox + 3} {y} 3 chest",
                     f"setblock {ox + 2} {y} 2 chest", f"setblock {ox + 2} {y} 4 hopper[facing=down]",
                     # one occupied slot only: vanilla picks a random non-empty slot, which cannot be compared bit for bit
                     f"item replace block {ox + 2} {y} 3 container.0 with stone 3",
                     f"setblock {ox + 2} {y + 1} 3 redstone_block", "tick 1", f"setblock {ox + 2} {y + 1} 3 air", "tick 2", f"setblock {ox + 2} {y + 1} 3 redstone_block"]
                return c
            box(f"{kind}_facing_{facing}", (1, 3, 5, 9), build)
    # --- extraction: hopper under a container pulls items out (sided rules, slot order, stack handling) ---
    sources = {
        "barrel": "barrel", "trapped_chest": "trapped_chest", "dropper": "dropper", "dispenser": "dispenser",
        "shulker_box": "shulker_box", "crafter": "crafter", "decorated_pot": "decorated_pot",
        "brewing_stand": "brewing_stand", "furnace": "furnace", "blast_furnace": "blast_furnace", "smoker": "smoker",
        "hopper": "hopper[facing=down]", "chiseled_bookshelf": "chiseled_bookshelf[facing=south]", "jukebox": "jukebox",
        "ender_chest": "ender_chest",
    }
    for name, block in sources.items():
        def build(ox, block=block, name=name):
            y = Y0
            c = [f"setblock {ox + 2} {y + 1} 3 {block}", f"setblock {ox + 2} {y} 3 hopper[facing=down]", f"setblock {ox + 2} {y - 0} 4 chest"]
            if name == "jukebox":
                c.append(f"item replace block {ox + 2} {y + 1} 3 container.0 with music_disc_13")
            elif name == "decorated_pot":
                c.append(f"item replace block {ox + 2} {y + 1} 3 container.0 with stone 5")
            elif name == "chiseled_bookshelf":
                c += [f"item replace block {ox + 2} {y + 1} 3 container.{i} with book" for i in (0, 2, 5)]
            elif name == "brewing_stand":
                c += [f"item replace block {ox + 2} {y + 1} 3 container.0 with glass_bottle", f"item replace block {ox + 2} {y + 1} 3 container.1 with glass_bottle",
                      f"item replace block {ox + 2} {y + 1} 3 container.3 with nether_wart 3", f"item replace block {ox + 2} {y + 1} 3 container.4 with blaze_powder 2"]
            elif name in ("furnace", "blast_furnace", "smoker"):
                c += [f"item replace block {ox + 2} {y + 1} 3 container.0 with raw_iron 3", f"item replace block {ox + 2} {y + 1} 3 container.1 with coal 3",
                      f"item replace block {ox + 2} {y + 1} 3 container.2 with iron_ingot 4"]
            elif name == "ender_chest":
                pass
            else:
                c += [f"item replace block {ox + 2} {y + 1} 3 container.0 with stone 5", f"item replace block {ox + 2} {y + 1} 3 container.2 with iron_ingot 9"]
            return c
        for t in (1, 9, 17, 41):
            add(f"hopper_pulls_{name}", build, t)
    # --- minecart containers ---
    for cart in ("hopper_minecart", "chest_minecart"):
        for t in (1, 9, 17, 41):
            def build(ox, cart=cart):
                y = Y0
                c = [f"setblock {ox + 2} {y} 3 rail[shape=east_west]", f"setblock {ox + 2} {y + 1} 3 hopper[facing=down]",
                     f"item replace block {ox + 2} {y + 1} 3 container.0 with stone 6", f"setblock {ox + 5} {y} 3 hopper[facing=west]",
                     f"item replace block {ox + 5} {y} 3 container.0 with iron_ingot 4",
                     f"summon {cart} {ox + 2.5} {y + 0.0625} 3.5 {{NoGravity:1b,Motion:[0.0,0.0,0.0]}}"]
                return c
            add(f"minecart_{cart}", build, t)
    # --- gravity blocks: every falling kind over every landing surface ---
    # anvils are left out: vanilla damages a landing anvil with a random chance
    fallers = ["sand", "gravel", "red_sand", "white_concrete_powder", "suspicious_sand", "suspicious_gravel",
               "scaffolding[bottom=false]"]
    surfaces = ["air", "stone", "oak_slab[type=bottom]", "oak_slab[type=top]", "oak_stairs[facing=east]", "white_carpet", "torch",
                "oak_trapdoor[open=false,half=bottom]", "oak_trapdoor[open=true,facing=east]", "snow[layers=3]", "ladder[facing=east]",
                "lava", "glass", "sand", "oak_fence", "flower_pot", "oak_pressure_plate",
                "lily_pad", "short_grass", "vine[south=true]", "redstone_wire", "cobweb", "piston[facing=up,extended=false]",
                "sticky_piston[facing=up,extended=true]"]
    # Left out on purpose (open parity gaps, see KNOWN_ISSUES): a lone bed foot (Pumpkin's `placed` hook
    # creates the head even for /setblock, vanilla only does that for player placement).
    surfaces += ["water", "bubble_column"]
    for faller in fallers:
        for surf in surfaces:
            def build(ox, faller=faller, surf=surf):
                y = Y0
                c = [f"setblock {ox + 3} {y} 3 {surf}"] if surf != "air" else []
                if surf == "bubble_column":
                    c = [f"setblock {ox + 3} {y} 3 water", f"setblock {ox + 3} {y - 1} 3 soul_sand"]
                if surf == "sticky_piston[facing=up,extended=true]":
                    c = [f"setblock {ox + 3} {y} 3 piston_head[facing=up,type=sticky]"]
                c.append(f"setblock {ox + 3} {y + 3} 3 {faller}")
                return c
            add(f"fall_{faller.split('[')[0]}_onto_{surf.split('[')[0]}", build, 25)
    # stacked towers and hanging columns
    for t in (1, 3, 6, 12, 30):
        def build(ox):
            y = Y0
            return [f"fill {ox + 3} {y + 3} 3 {ox + 3} {y + 7} 3 sand", f"setblock {ox + 5} {y + 2} 3 gravel", f"setblock {ox + 5} {y + 3} 3 gravel",
                    f"setblock {ox + 5} {y + 4} 3 sand"]
        add("fall_tower", build, t)
    for t in (2, 8, 25):
        def build(ox):
            y = Y0
            # support removed from under a column
            return [f"setblock {ox + 3} {y} 3 stone", f"fill {ox + 3} {y + 1} 3 {ox + 3} {y + 4} 3 sand", "tick 1", f"setblock {ox + 3} {y} 3 air"]
        add("fall_support_removed", build, t)
    for t in (3, 10, 30):
        def build(ox):
            y = Y0
            # sand falling onto a piston that extends under it
            return [f"setblock {ox + 3} {y} 3 sticky_piston[facing=up]", f"setblock {ox + 3} {y + 3} 3 sand", f"setblock {ox + 2} {y} 3 redstone_block"]
        add("fall_onto_extending_piston", build, t)
    # --- fluids: spread, holes, source conversion, recession, waterlogging, interactions ---
    def fl(name, ts, extra):
        for t in ts:
            def build(ox, extra=extra):
                return walls(ox) + extra(ox)
            add(name, build, t)
    Y = Y0
    fl("fluid_hole_search", (5, 10, 20, 40), lambda ox: [f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 9} {Y - 0} 6 stone", f"fill {ox + 8} {Y} 5 {ox + 8} {Y} 7 stone"])
    fl("fluid_waterfall_edge", (5, 10, 20, 40), lambda ox: [f"fill {ox + 2} {Y - 0} 2 {ox + 5} {Y} 10 stone", f"fill {ox + 2} {Y + 1} 2 {ox + 5} {Y + 1} 10 air",
                                                          f"setblock {ox + 3} {Y + 1} 6 water"])
    fl("fluid_source_conversion", (5, 10, 20, 40), lambda ox: [f"setblock {ox + 5} {Y} 6 water", f"setblock {ox + 7} {Y} 6 water",
                                                              f"fill {ox + 5} {Y - 0} 5 {ox + 7} {Y} 5 stone", f"fill {ox + 5} {Y} 7 {ox + 7} {Y} 7 stone"])
    fl("fluid_no_conversion_lava", (10, 40, 90), lambda ox: [f"setblock {ox + 5} {Y} 6 lava", f"setblock {ox + 7} {Y} 6 lava",
                                                             f"fill {ox + 5} {Y} 5 {ox + 7} {Y} 5 stone", f"fill {ox + 5} {Y} 7 {ox + 7} {Y} 7 stone"])
    fl("fluid_recession", (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 20, 40, 60), lambda ox: [f"setblock {ox + 6} {Y} 6 water", "tick 12", f"setblock {ox + 6} {Y} 6 air"])
    fl("fluid_recession_lava", (10, 40, 90, 150), lambda ox: [f"setblock {ox + 6} {Y} 6 lava", "tick 40", f"setblock {ox + 6} {Y} 6 air"])
    fl("fluid_water_over_lava", (5, 20, 40), lambda ox: [f"setblock {ox + 6} {Y} 6 lava", f"setblock {ox + 6} {Y + 1} 6 water"])
    fl("fluid_lava_over_water", (5, 20, 40), lambda ox: [f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 6} {Y + 1} 6 lava"])
    fl("fluid_lava_hits_water_side", (5, 20, 40, 90), lambda ox: [f"setblock {ox + 4} {Y} 6 lava", f"setblock {ox + 8} {Y} 6 water"])
    for blk in ("oak_slab[type=bottom]", "oak_slab[type=top]", "oak_stairs[facing=east]", "oak_fence", "oak_trapdoor[open=false,half=bottom]", "chain[axis=y]", "lantern", "oak_sign", "ladder[facing=east]"):
        fl("fluid_waterlogged_" + blk.split("[")[0], (5, 20), lambda ox, blk=blk: [f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 7} {Y} 6 {blk}"])
    fl("fluid_waterlogged_toggle", (3, 10), lambda ox: [f"setblock {ox + 6} {Y} 6 oak_slab[type=bottom,waterlogged=true]", f"setblock {ox + 5} {Y} 6 stone"])
    fl("fluid_sponge", (3, 10, 25), lambda ox: [f"setblock {ox + 5} {Y} 6 water", f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 7} {Y} 6 water", f"setblock {ox + 6} {Y + 1} 6 water",
                                                f"setblock {ox + 6} {Y} 7 sponge"])
    fl("fluid_plants", (3, 10), lambda ox: [f"setblock {ox + 5} {Y} 6 kelp[age=0]", f"setblock {ox + 7} {Y} 6 seagrass", f"setblock {ox + 8} {Y} 6 tall_seagrass[half=lower]", f"setblock {ox + 8} {Y + 1} 6 tall_seagrass[half=upper]",
                                           f"setblock {ox + 5} {Y - 1} 6 sand", f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 5} {Y + 1} 6 water"])
    fl("fluid_door_trapdoor", (5, 20), lambda ox: [f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 7} {Y} 6 oak_door[half=lower,facing=east]", f"setblock {ox + 7} {Y + 1} 6 oak_door[half=upper,facing=east]",
                                                  f"setblock {ox + 5} {Y} 6 oak_trapdoor[open=true,facing=east]"])
    fl("fluid_piston_push", (3, 10, 25), lambda ox: [f"setblock {ox + 5} {Y} 6 piston[facing=east]", f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 5} {Y + 1} 6 redstone_block"])
    fl("fluid_falling_block_into", (5, 20), lambda ox: [f"setblock {ox + 6} {Y} 6 water", f"setblock {ox + 6} {Y + 3} 6 sand"])
    fl("fluid_pillar_cascade", (5, 10, 20, 40), lambda ox: [f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 5} 6 stone", f"setblock {ox + 6} {Y + 6} 6 lava"])
    fl("fluid_infinite_pool", (5, 20, 60), lambda ox: [f"fill {ox + 3} {Y - 0} 3 {ox + 9} {Y} 9 stone", f"fill {ox + 4} {Y} 4 {ox + 8} {Y} 8 air",
                                                       f"setblock {ox + 5} {Y} 5 water", f"setblock {ox + 7} {Y} 5 water", "tick 3", f"setblock {ox + 6} {Y} 5 air"])
    # --- pistons: every block class pushed and pulled, chains, slime/honey, limits ---
    movers = ["stone", "obsidian", "bedrock", "crying_obsidian", "chest", "furnace", "enchanting_table", "ender_chest", "lectern[facing=north,has_book=false]",
              "jukebox", "anvil[facing=north]", "end_portal_frame[facing=north]", "spawner", "beacon", "torch", "redstone_torch", "lever[face=floor,facing=north]",
              "stone_button[face=floor,facing=north]", "flower_pot", "poppy", "short_grass", "tall_grass[half=lower]", "dirt_path", "farmland", "glass", "ice",
              "slime_block", "honey_block", "tnt", "sand", "cactus", "sugar_cane", "snow[layers=2]", "white_carpet", "oak_door[half=lower,facing=north]",
              "red_bed[part=foot,facing=east]", "repeater[facing=north]", "comparator[facing=north]", "observer[facing=north]", "piston[facing=north,extended=false]",
              "sticky_piston[facing=north,extended=false]", "hopper", "dropper", "oak_sign", "white_banner", "cake", "ladder[facing=north]", "lantern",
              "chain[axis=y]", "bell[facing=north,attachment=floor]", "scaffolding", "vine[north=true]", "lily_pad", "kelp[age=0]", "sea_pickle", "campfire",
              "candle", "cobweb", "reinforced_deepslate", "barrier", "command_block", "structure_block", "respawn_anchor", "sculk", "sculk_sensor",
              "sculk_shrieker", "oak_leaves", "oak_log", "iron_block", "gold_block", "netherrack", "magma_block", "soul_sand", "dragon_egg", "gravel",
              "oak_trapdoor[half=bottom]", "oak_fence_gate[facing=north]", "oak_fence", "cobblestone_wall", "iron_bars", "stonecutter[facing=north]",
              "grindstone[face=floor,facing=north]", "loom[facing=north]", "composter", "cauldron", "water_cauldron[level=3]", "brewing_stand",
              "decorated_pot", "shulker_box", "end_rod[facing=up]", "lightning_rod[facing=up]", "pointed_dripstone",
              "amethyst_cluster[facing=up]", "frogspawn", "turtle_egg", "big_dripleaf", "mangrove_propagule", "oak_sapling", "bamboo", "twisting_vines"]
    for mv in movers:
        nm = mv.split("[")[0]
        def build(ox, mv=mv):
            y = Y0
            head = [f"setblock {ox + 3} {y} 3 red_bed[part=head,facing=east]"] if mv.startswith("red_bed") else []
            return [f"setblock {ox + 1} {y} 3 piston[facing=east]", f"setblock {ox + 2} {y} 3 {mv}", *head, f"setblock {ox + 1} {y + 1} 3 redstone_block"]
        add(f"piston_pushes_{nm}", build, 6)
        def build2(ox, mv=mv):
            y = Y0
            head = [f"setblock {ox + 3} {y} 3 red_bed[part=head,facing=east]"] if mv.startswith("red_bed") else []
            return [f"setblock {ox + 1} {y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {y} 3 {mv}", *head, f"setblock {ox + 1} {y + 1} 3 redstone_block",
                    "tick 5", f"setblock {ox + 1} {y + 1} 3 air"]
        add(f"sticky_pulls_{nm}", build2, 8)
    for n in (11, 12, 13):
        for kind in ("slime_block", "honey_block"):
            def build(ox, n=n, kind=kind):
                y = Y0
                c = [f"setblock {ox} {y} 3 piston[facing=east]", f"setblock {ox + 1} {y} 3 {kind}"]
                c += [f"setblock {ox + 2 + i} {y} 3 gold_block" for i in range(n - 1)]
                c += [f"setblock {ox} {y + 1} 3 redstone_block"]
                return c
            add(f"piston_chain_{kind}_{n}", build, 6)
    for a, b in (("slime_block", "honey_block"), ("slime_block", "stone"), ("honey_block", "stone"), ("slime_block", "slime_block"), ("honey_block", "honey_block")):
        def build(ox, a=a, b=b):
            y = Y0
            # two blocks side by side in front of the piston: sticky pulling/pushing between them
            return [f"setblock {ox + 1} {y} 3 piston[facing=east]", f"setblock {ox + 2} {y} 3 {a}", f"setblock {ox + 2} {y} 4 {b}",
                    f"setblock {ox + 2} {y + 1} 3 gold_block", f"setblock {ox + 1} {y + 1} 3 redstone_block"]
        add(f"piston_attach_{a}_{b}", build, 6)
    for t in (1, 2, 3, 4, 6, 9):
        def build(ox):
            y = Y0
            # piston retracted and re-extended within a short pulse (0.5 / 1 tick pulses)
            return [f"setblock {ox + 1} {y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {y} 3 gold_block", f"setblock {ox + 1} {y + 1} 3 redstone_block",
                    "tick 1", f"setblock {ox + 1} {y + 1} 3 air", "tick 1", f"setblock {ox + 1} {y + 1} 3 redstone_block", "tick 1", f"setblock {ox + 1} {y + 1} 3 air"]
        add("piston_short_pulses", build, t)
    for t in (1, 3, 6, 10):
        def build(ox):
            y = Y0
            # piston pushing into another piston head / two pistons face to face / observer reacting to the move
            return [f"setblock {ox + 1} {y} 3 piston[facing=east]", f"setblock {ox + 4} {y} 3 piston[facing=west]", f"setblock {ox + 2} {y} 3 gold_block",
                    f"setblock {ox + 1} {y + 1} 3 redstone_block", f"setblock {ox + 4} {y + 1} 3 redstone_block"]
        add("piston_face_to_face", build, t)
    for t in (1, 3, 6, 10):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 piston[facing=east]", f"setblock {ox + 2} {y} 3 gold_block", f"setblock {ox + 3} {y} 3 observer[facing=west]",
                    f"setblock {ox + 3} {y + 1} 3 redstone_wire", f"setblock {ox + 3} {y + 2} 3 redstone_lamp", f"setblock {ox + 1} {y + 1} 3 redstone_block"]
        add("piston_observer_reacts", build, t)
    for t in (2, 6, 12):
        def build(ox):
            y = Y0
            # pushing into water / lava / waterlogged / fluid sources, and a gravity block pushed off an edge
            return walls(ox) + [f"setblock {ox + 3} {y} 6 piston[facing=east]", f"setblock {ox + 4} {y} 6 stone", f"setblock {ox + 5} {y} 6 water",
                                f"setblock {ox + 7} {y} 6 lava", f"setblock {ox + 3} {y + 1} 6 redstone_block"]
        add("piston_into_fluids", build, t)
    for t in (2, 6, 12):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 3} {y} 3 piston[facing=up]", f"setblock {ox + 3} {y + 1} 3 sand", f"setblock {ox + 3} {y + 2} 3 sand",
                    f"setblock {ox + 2} {y} 3 redstone_block"]
        add("piston_pushes_up_gravity", build, t)
    # --- seeded random piston machines (ordering stress test) ---
    import random as _random
    _rng = _random.Random(0xB10C)
    _kinds = ["piston", "sticky_piston", "slime_block", "honey_block", "observer", "gold_block", "redstone_block", "air", "redstone_lamp", "stone", "redstone_wire"]
    _dirs = ["north", "south", "east", "west", "up", "down"]
    for _i in range(30):
        _cells = []
        for _x in range(1, 6):
            for _z in range(1, 6):
                for _dy in range(0, 3):
                    if _rng.random() < 0.32:
                        _k = _rng.choice(_kinds)
                        if _k in ("piston", "sticky_piston", "observer"):
                            _k = f"{_k}[facing={_rng.choice(_dirs)}]"
                        _cells.append((_x, _dy, _z, _k))
        def build(ox, _cells=_cells):
            y = Y0
            return [f"setblock {ox + x} {y + dy} {z} {k}" for x, dy, z, k in _cells]
        for t in ((tuple(int(x) for x in os.environ["REDSTONE_MTICKS"].split(",")) if os.environ.get("REDSTONE_MTICKS") else (4, 12, 40))):
            add(f"piston_machine_{_i}", build, t)
    # --- note block instruments by the block below / above, and powered states ---
    nb_below = ["stone", "oak_planks", "sand", "glass", "white_wool", "clay", "gold_block", "packed_ice", "bone_block", "iron_block", "soul_sand",
                "pumpkin", "emerald_block", "hay_block", "glowstone", "copper_block", "air", "water", "oak_trapdoor", "dirt", "netherrack"]
    for b in nb_below:
        def build(ox, b=b):
            y = Y0
            c = [f"setblock {ox + 3} {y} 3 {b}"] if b != "air" else []
            return c + [f"setblock {ox + 3} {y + 1} 3 note_block", f"setblock {ox + 4} {y + 1} 3 redstone_block"]
        add("noteblock_below_" + b, build, 3)
    for sk in ("skeleton_skull", "zombie_head", "creeper_head", "piglin_head", "dragon_head", "player_head", "wither_skeleton_skull"):
        def build(ox, sk=sk):
            y = Y0
            return [f"setblock {ox + 3} {y} 3 note_block", f"setblock {ox + 3} {y + 1} 3 {sk}", f"setblock {ox + 4} {y} 3 redstone_block"]
        add("noteblock_head_" + sk, build, 3)
    # --- torch burnout and fast toggling ---
    for cycles in (4, 8, 12):
        for t in (2, 20, 80):
            def build(ox, cycles=cycles):
                y = Y0
                c = [f"setblock {ox + 3} {y} 3 stone", f"setblock {ox + 3} {y + 1} 3 redstone_torch", f"setblock {ox + 4} {y + 1} 3 redstone_wire",
                     f"setblock {ox + 5} {y + 1} 3 redstone_lamp"]
                for _ in range(cycles):
                    c += [f"setblock {ox + 2} {y} 3 redstone_block", "tick 1", f"setblock {ox + 2} {y} 3 air", "tick 1"]
                return c
            add(f"torch_burnout_{cycles}", build, t)
    # --- crafter crafting (pulse) ---
    for orient in ("east_up", "down_north", "north_up"):
        for t in (1, 3, 6, 12):
            def build(ox, orient=orient):
                y = Y0
                c = [f"setblock {ox + 3} {y} 3 crafter[orientation={orient}]"]
                c += [f"item replace block {ox + 3} {y} 3 container.{i} with oak_planks" for i in (0, 1, 2, 3, 5, 6, 7, 8)]
                tgt = {"east_up": (ox + 4, y, 3), "down_north": (ox + 3, y - 1, 3), "north_up": (ox + 3, y, 2)}[orient]
                c += [f"setblock {tgt[0]} {tgt[1]} {tgt[2]} chest", f"setblock {ox + 3} {y + 1} 3 redstone_block"]
                return c
            add(f"crafter_pulse_{orient}", build, t)
    # --- more rails and slopes ---
    for t in (0, 1, 2, 4):
        def build(ox):
            y = Y0
            c = [f"setblock {ox} {y} 3 redstone_block"]
            c += [f"setblock {ox + 1 + i} {y} 3 activator_rail" for i in range(5)]
            c += [f"setblock {ox + 6} {y} 3 powered_rail[shape=east_west]", f"setblock {ox + 7} {y + 1} 3 powered_rail[shape=ascending_east]",
                  f"setblock {ox + 8} {y + 1} 3 rail[shape=east_west]", f"setblock {ox + 7} {y} 3 stone"]
            return c
        add("rail_chain_slopes", build, t)
    for t in (1, 3, 6, 25, 45):
        def build(ox):
            y = Y0
            return [f"setblock {ox + 1} {y} 3 comparator[facing=east,mode=compare]", f"setblock {ox + 2} {y} 3 redstone_wire", f"setblock {ox + 3} {y} 3 redstone_lamp",
                    f"setblock {ox} {y} 3 item_frame[facing=up]"] if False else [f"setblock {ox + 1} {y} 3 comparator[facing=east,mode=compare]", f"setblock {ox + 2} {y} 3 redstone_wire",
                                                                           f"setblock {ox + 3} {y} 3 redstone_lamp", f"summon item_frame {ox + 0.5} {y + 0.5} 3.5 {{Facing:5b,Item:{{id:\"minecraft:stone\",count:1}},ItemRotation:3b}}"]
        add("comparator_reads_item_frame", build, t)
    for name, cmds in (("rail_lone_supported", ["setblock {a} {y} 3 powered_rail[shape=east_west]"]),
                       ("rail_lone_unsupported", ["setblock {a} {y1} 3 rail[shape=east_west]"]),
                       ("rail_next_to_slope", ["setblock {a} {y} 3 stone", "setblock {a} {y1} 3 powered_rail[shape=ascending_east]", "setblock {b} {y1} 3 rail[shape=east_west]"]),
                       ("rail_slope_with_neighbor", ["setblock {a} {y} 3 stone", "setblock {a} {y1} 3 powered_rail[shape=ascending_east]", "setblock {c} {y} 3 powered_rail[shape=east_west]"])):
        def build(ox, cmds=cmds):
            y = Y0
            return [c.format(a=ox + 3, b=ox + 4, c=ox + 2, y=y, y1=y + 1) for c in cmds]
        add(name, build, 2)
    # scenario plug-ins (tools/parity/scenarios/*.py): one file per area so parallel work does not conflict
    import importlib.util
    import types
    ctx = types.SimpleNamespace(Y0=Y0, walls=walls, os=os, json=json)
    for plug in sorted((Path(__file__).resolve().parent.parent / "scenarios").glob("*.py")):
        spec = importlib.util.spec_from_file_location(f"redstone_scenarios_{plug.stem}", plug)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        mod.register(add, ctx)
    mx = os.environ.get("REDSTONE_MAX")
    if mx:
        out = out[:int(mx)]
    tk = os.environ.get("REDSTONE_TICKS")
    if tk:
        out = [o for o in out if str(o[2]) in tk.split(",")]
    only = os.environ.get("REDSTONE_ONLY")
    if only:
        names = only.split(",")
        out = [o for o in out if any((o[0] == n[:-1]) if n.endswith("$") else o[0].startswith(n) for n in names)]
    pad = int(os.environ.get("REDSTONE_PAD", "0"))
    if pad:
        out = [("pad", (lambda ox: []), 1)] * pad + out
    return out


def box_of(build, ox):
    """-> (last x, last z, top y) of an instance's compared/cleared box. A scenario function may carry the attributes
    `span` (number of consecutive 16-wide instance slots it uses along x), `deep` (chunks along z) and `top` (highest y);
    the harness reserves the following `span - 1` slots with pad entries."""
    span, deep = getattr(build, "span", 1), getattr(build, "deep", 1)
    return ox + 13 + 16 * (span - 1), 12 + 16 * (deep - 1), getattr(build, "top", Y0 + 6)


def instance_events(idx, name, build, ticks):
    """-> (list of (offset, command), total ticks). Offsets are in server ticks from the instance start."""
    ox = idx * 16 + 2
    if getattr(build, "pad", False):
        return [], ticks  # slot reserved by the neighbouring wide scenario (see `box_of`): do not clear it
    x1, z1, top = box_of(build, ox)
    # Only this instance's own box: a radius selector also killed entities of neighbouring instances that had started earlier
    # (vanilla keeps a killed mob for its 20-tick death animation, Pumpkin removes it at once, so mobs on plates diverged).
    ev = [(0, f"kill @e[x={ox - 2},y={Y0 - 1},z=0,dx={x1 - ox + 2},dy={top - Y0 + 2},dz={z1},type=!player]")]
    # `fill` is limited to 32768 blocks: clear in slices of 16 columns
    for xs in range(ox - 2, x1 + 1, 16):
        ev.append((0, f"fill {xs} {Y0 - 1} 0 {min(xs + 15, x1)} {top} {z1} air"))
        ev.append((0, f"fill {xs} {Y0 - 1} 0 {min(xs + 15, x1)} {Y0 - 1} {z1} stone"))
    t = 0
    for c in build(ox):
        if c.startswith("tick "):
            t += int(c.split()[1])
        else:
            ev.append((t, c))
    return ev, t + ticks


def full_script(instances):
    """One merged timeline: every instance is started so that it has run exactly its own number of ticks when the
    whole script ends (instances never see ticks that belong to a later instance)."""
    totals = [instance_events(i, n, b, t)[1] for i, (n, b, t) in enumerate(instances)]
    end = max(totals)
    timeline = []
    for i, (n, b, t) in enumerate(instances):
        ev, total = instance_events(i, n, b, t)
        start = end - total
        # load the chunk right before the instance starts (Pumpkin unloads chunks nobody watches; vanilla force-loads)
        timeline.append((start, i, f"@chunk {i}"))
        for k in range(1, getattr(instances[i][1], "span", 1)):
            timeline.append((start, i, f"@chunk {i + k}"))
        for off, c in ev:
            timeline.append((start + off, i, c))
    timeline.sort(key=lambda e: (e[0], e[1]))
    lines = []
    now = 0
    # warm-up: let the freshly started servers finish their start-up work before the first instance begins
    lines.append(f"tick {os.environ.get('REDSTONE_WARMUP', '40')}")
    lines.append("cmd time set 6000")
    lines.append("cmd weather clear 1000000")
    for time_, _, c in timeline:
        if time_ > now:
            lines.append(f"tick {time_ - now}")
            now = time_
        if c.startswith("@chunk "):
            i = int(c.split()[1])
            lines.append(f"chunk {i} 0")
            if getattr(instances[min(i, len(instances) - 1)][1], "deep", 1) > 1:
                lines.append(f"chunk {i} 1")
            lines.append(f"cmd forceload add {i * 16} 0 {i * 16 + 15} 15")
        else:
            lines.append(f"cmd {c}")
    if end > now:
        lines.append(f"tick {end - now}")
    # Vanilla only rewrites a chunk's block entities when the chunk is marked unsaved, and a furnace's per-tick timers do
    # not mark it, so a plain `save-all flush` writes stale timers (furnace tick-199 "mismatch"). Touching a block far
    # above the compared box in every instance chunk (set then clear, no ticks) forces a fresh save on both sides.
    for i in range(len(instances)):
        lines.append(f"cmd setblock {i * 16 + 1} 300 1 stone")
        lines.append(f"cmd setblock {i * 16 + 1} 300 1 air")
    return lines


_ANSI = re.compile(r"\x1b\[[0-9;]*m|\x1b\]8;;[^\x1b]*\x1b\\")
_FB = re.compile(r"for #fb([be]) to (\d+)")


def extract_feedback(lines, vanilla):
    """Command feedback text between the `say ~FBB<ox>~` / `say ~FBE<ox>~` markers of cmdx instances -> {ox: [line, ...]}."""
    out, cur = {}, None
    for line in lines:
        line = _ANSI.sub("", line.rstrip("\n"))
        if vanilla:
            m = re.match(r"^\[[^\]]*\] \[[^\]]*\]: (.*)$", line)
            if not m:
                continue
            if not m.group(1).startswith("System chat: "):
                continue  # server log noise (serialization errors, ...), not command feedback
            line = m.group(1).removeprefix("System chat: ")
        mk = _FB.search(line)
        if mk:
            if mk.group(1) == "b":
                cur = out.setdefault(int(mk.group(2)), [])
            else:
                cur = None
            continue
        if cur is not None and line.strip():
            cur.append(line.strip())
    return out


CMDX_PACK = Path(__file__).resolve().parent.parent / "scenarios" / "cmdx_pack"


def _install_cmdx_pack(instances, dst_datapacks):
    """cmdx_* instances call functions of the `cmdx_pack` datapack (tools/parity/scenarios/cmdx_pack), same pack on both sides."""
    if any(n.startswith("cmdx_") for n, _, _ in instances):
        shutil.copytree(CMDX_PACK, dst_datapacks / "cmdx_pack", dirs_exist_ok=True)


def vanilla_run(root, seed, instances, fresh):
    marker = root / ".redstone_done"
    if marker.exists() and not fresh:
        return root / "world"
    shutil.rmtree(root, ignore_errors=True)
    _install_cmdx_pack(instances, root / "world" / "datapacks")
    srv = vanilla_world.Server(root, seed, extra_props={"pause-when-empty-seconds": "-1"})
    try:
        srv.wait_for("Done (", 300)
        for idx, (_, _, _) in enumerate(instances):
            srv.cmd(f"forceload add {idx * 16 - 16} -16 {idx * 16 + 31} 31")
            srv.wait_for("force loaded", 120)
        srv.cmd("tick freeze")
        time.sleep(1)
        # Chunk promotion to entity-ticking happens asynchronously in wall-clock time and only progresses on server
        # ticks; stepping one tick at a time with real pauses lets every forced chunk finish before instances start.
        for _ in range(int(os.environ.get("REDSTONE_SETTLE", "0"))):
            srv.cmd("tick step 1")
            srv.cmd("time query gametime")
            srv.wait_for("game time is", 30)
            time.sleep(0.1)
        for line in full_script(instances):
            op, _, rest = line.partition(" ")
            if op == "cmd":
                srv.cmd(rest)
                # Wait for the server to execute each command before sending the next one or a `tick step`. Without
                # this, commands queued right before a step race with it and vanilla runs them a variable number of
                # ticks late (furnace_cooking ticks=199 lost 10-100 block-entity ticks, differing run to run).
                if os.environ.get("REDSTONE_SYNC", "0") == "1":
                    srv.cmd("time query gametime")
                    srv.wait_for("game time is", 30)
            elif op == "tick":
                n = int(rest)
                srv.cmd("time query gametime")
                l1 = srv.wait_for("game time is", 30)
                start = int(l1.split("game time is")[1].split()[0])
                srv.cmd(f"tick step {n}")
                end = time.time() + 120
                while time.time() < end:
                    srv.cmd("time query gametime")
                    l2 = srv.wait_for("game time is", 30)
                    if int(l2.split("game time is")[1].split()[0]) >= start + n:
                        break
                    time.sleep(0.05)
            # `chunk` is Pumpkin-only (vanilla uses forceload)
        srv.cmd("save-all flush")
        srv.wait_for("Saved the game", 300)
    finally:
        srv.stop()
    marker.write_text("ok")
    (root / "feedback.json").write_text(json.dumps(extract_feedback(srv.log, vanilla=True)))
    (root / "console.log").write_text("".join(srv.log))
    return root / "world"


def pumpkin_run(lab, vroot, instances, tag="", probe=None):
    root = lab.LOCAL / "worlds" / f"pumpkin-redstone{tag}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vroot / "level.dat", root / "level.dat")
    shutil.copytree(vroot / "data", root / "data", ignore=shutil.ignore_patterns(*lab.VANILLA_END_STATE_FILES))
    _install_cmdx_pack(instances, root / "datapacks")
    lines = full_script(instances)
    # Opt-in game-time phase alignment (REDSTONE_PHASE_ALIGN=20): the vanilla world is at an arbitrary game time when the script starts
    # (its first `game time is` line, different in every fresh world) while Pumpkin starts from the saved level.dat; timers keyed to
    # absolute game time (daylight detector `% 20`, ...) would otherwise be phase shifted. Pumpkin ticks until its age has the same
    # remainder as vanilla's start age, right before the first `tick` line (the commands before it run at the frozen start age).
    pa = int(os.environ.get("REDSTONE_PHASE_ALIGN", "0"))
    if pa > 0:
        import re as _re
        m = _re.search(r"game time is (\d+) tick", (vroot.parent / "console.log").read_text())
        if m:
            g0 = int(m.group(1))
            ti = next((i for i, l in enumerate(lines) if l.startswith("tick ")), None)
            if ti is not None:
                lines.insert(ti, f"align {pa} {g0 % pa}")
    sp = lab.LOCAL / "corpus" / f"redstone_script{tag}.txt"
    sp.parent.mkdir(parents=True, exist_ok=True)
    sp.write_text("\n".join(lines) + "\n")
    env = dict(os.environ, PARITY_FEEDBACK="1") if os.environ.get("CMDX_FEEDBACK", "1") != "0" and any(n.startswith("cmdx_") for n, _, _ in instances) else None
    r = subprocess.run([str(probe or lab.probe_binary()), "redstone", str(root), str(sp)], capture_output=True, text=True, env=env)
    if r.returncode:
        raise RuntimeError(f"pumpkin redstone failed (shard {tag}):\n{r.stderr[-3000:]}")
    (root / "feedback.json").write_text(json.dumps(extract_feedback(r.stdout.splitlines(), vanilla=False)))
    return root, r.stderr


_CACHE = {}


def _blocks(chunks, cx, cz, sy):
    k = (id(chunks), cx, cz, sy)
    if k not in _CACHE:
        ch = chunks.get((cx, cz))
        sec = {s["Y"]: s for s in ch["sections"]}.get(sy) if ch else None
        _CACHE[k] = anvil.section_blocks(sec) if sec else None
    return _CACHE[k]


def read_box(chunks, ox, build=None):
    """{(x, y, z): state} for the instance area (non-air only)."""
    out = {}
    x1, z1, top = box_of(build, ox)
    for x in range(ox - 2, x1 + 1):
        for z in range(0, z1 + 1):
            for y in range(Y0 - 1, top + 1):
                cx, cz = x >> 4, z >> 4
                ch = chunks.get((cx, cz))
                if ch is None:
                    out[(x, y, z)] = "<no chunk>"
                    continue
                blocks = _blocks(chunks, cx, cz, y >> 4)
                st = blocks[(y & 15) * 256 + (z & 15) * 16 + (x & 15)] if blocks else "minecraft:air"
                if st != "minecraft:air":
                    out[(x, y, z)] = st
    return out


FULL_BE = ("minecraft:brewing_stand", "minecraft:furnace", "minecraft:blast_furnace", "minecraft:smoker", "minecraft:campfire", "minecraft:jukebox")
BE_KEYS = ("TransferCooldown", "lit_time_remaining", "lit_total_time", "cooking_time_spent", "cooking_total_time")


def read_block_entities(chunks, ox, full_all=False):
    """{(x, y, z): canonical string} of the block entities in the instance area: id, items, a few timing fields."""
    out = {}
    for cx in {(ox - 2) >> 4, (ox + 13) >> 4}:
        ch = chunks.get((cx, 0))
        for be in (ch.get("block_entities") or []) if ch else []:
            x, y, z = be.get("x"), be.get("y"), be.get("z")
            if not (ox - 2 <= x < ox + 14 and 0 <= z < 13 and Y0 - 1 <= y < Y0 + 7):
                continue
            if full_all or be.get("id") in FULL_BE:
                # cooking block entities (ITEM-09): the complete saved tag (items with components, timers, RecipesUsed,
                # campfire cooking arrays), only the position and the keep-packed flag dropped
                full = {k: v for k, v in be.items() if k not in ("x", "y", "z", "keepPacked")}
                out[(x, y, z)] = f"BE {be.get('id')} " + anvil.canon(full)
                continue
            items = sorted((int(i.get("Slot", 0)), i.get("id"), int(i.get("count", 1))) for i in (be.get("Items") or []))
            extra = [f"{k}={int(be[k])}" for k in BE_KEYS if k in be and int(be[k]) != 0]
            out[(x, y, z)] = f"BE {be.get('id')} items={items} {' '.join(extra)}".strip()
    return out


# ---------------------------------------------------------------- sharded execution
# The corpus is split into stable shards (membership = hash of the scenario, so adding scenarios only changes the shards
# they land in); every shard is a complete independent run (own vanilla server + own in-process Pumpkin server) and shards
# run in parallel processes. Vanilla results are cached per shard, so a changed shard is the only thing re-run on vanilla.
# REDSTONE_SHARDS (default 6) sets the shard count; 1 gives the old single-run behaviour.
_SHARDS = []
_FRESH = False
_PROBE = None


def _make_shards(lab, instances, count):
    shards = [[] for _ in range(count)]
    for name, build, ticks in instances:
        h = int(lab.sha(name, ticks, build(0))[:8], 16) % count
        shards[h].append((name, build, ticks))
    out = []
    for sh in shards:
        sh.sort(key=lambda i: (i[0], i[2], str(i[1](0))))
        full = []
        for ent in sh:
            full.append(ent)
            for _ in range(getattr(ent[1], "span", 1) - 1):  # slots used by a wide scenario
                def padb(ox):
                    return []
                padb.pad = True
                full.append(("pad", padb, 1))
        if full:
            out.append(full)
    return out


def _shard_key(lab, instances):
    pack = sorted((str(f.relative_to(CMDX_PACK)), f.read_text()) for f in CMDX_PACK.rglob("*") if f.is_file())
    return lab.sha(lab.jar_id(), SEED, "v7", *([pack] if any(n.startswith("cmdx_") for n, _, _ in instances) else []), json.dumps([(n, t, getattr(b, "span", 1), getattr(b, "deep", 1), getattr(b, "top", 0)) for n, b, t in instances]), [b(0) for _, b, _ in instances])[:12]


def _compare(vc, pc, instances, show):
    """-> list of (name, ticks, [(key, vanilla, pumpkin)]) for failing instances."""
    out = []
    for idx, (name, build, ticks) in enumerate(instances):
        ox = idx * 16 + 2
        if getattr(build, "pad", False):
            continue
        v, p = read_box(vc, ox, build), read_box(pc, ox, build)
        # block entities are compared under a separate key space (y offset by 1000)
        full_all = name.startswith("cb_")  # MENU-06 container scenarios compare the complete saved tag
        for src, dst in ((read_block_entities(vc, ox, full_all), v), (read_block_entities(pc, ox, full_all), p)):
            for (x, y, z), val in src.items():
                dst[(x, y + 1000, z)] = val
        if name.startswith(("grav_anvil", "grav_chipped", "grav_fluid_anvil")):
            # EXCLUDED (documented in AREA_CATALOG BLOCK-08): a landing anvil is damaged with a random chance
            # (FallingBlockEntity.causeFallDamage, entity random); the three anvil states compare equal here.
            for d in (v, p):
                for k, val in list(d.items()):
                    if isinstance(val, str) and ("chipped_anvil" in val or "damaged_anvil" in val):
                        d[k] = val.replace("chipped_anvil", "anvil").replace("damaged_anvil", "anvil")
        if name.startswith("grav_") and "_onto_tripwire" in name and ticks >= 20:
            # D182 (owner approved): the dropped item of a falling block that cannot replace a tripwire has an unseeded random
            # spawn motion; whether it is still inside the tripwire cell at tick >= 20 decides `powered`. Compared as unpowered.
            for d in (v, p):
                for k, val in list(d.items()):
                    if isinstance(val, str) and "tripwire" in val and "powered=true" in val:
                        val = val.replace("powered=true", "powered=false")
                        # the saved form lists only non-default properties: `powered=false` is the default and is dropped
                        val = val.replace("[powered=false]", "").replace(",powered=false", "").replace("powered=false,", "")
                        d[k] = val
        if os.environ.get("REDSTONE_DUMP"):
            print(f"  == {name} ticks={ticks}")
            for k in sorted(set(v) | set(p)):
                if k[1] >= Y0:
                    print(f"      {k}: vanilla={v.get(k, 'air')} pumpkin={p.get(k, 'air')}")
        diffs = [(k, v.get(k, "air"), p.get(k, "air")) for k in sorted(set(v) | set(p)) if v.get(k) != p.get(k)]
        if diffs:
            out.append((name, ticks, diffs))
    return out


def _region(vroot):
    return anvil.read_dimension_chunks(vroot / "dimensions" / "minecraft" / "overworld" / "region")


def _vanilla_verified(lab, root, instances, fresh):
    """Vanilla occasionally loses a start-up race, and some entity-timing scenarios are not reproducible at all. A freshly
    generated vanilla shard is generated at least twice; instances whose saved result differs between the runs are
    recorded as vanilla-unstable (root/unstable.json) and are EXCLUDED from the comparison, listed explicitly in the report
    (never silently). If the runs agree on everything the shard is accepted as is. Returns (world path, unstable keys)."""
    import json as _json
    marker = root / ".redstone_done"
    unstable_file = root / "unstable.json"
    if marker.exists() and not fresh:
        unstable = set(map(tuple, _json.loads(unstable_file.read_text()))) if unstable_file.exists() else set()
        return root / "world", unstable
    other = root.with_name(root.name + "-b")
    first = vanilla_run(root, SEED, instances, True)
    unstable = set()
    for attempt in range(3):
        second = vanilla_run(other, SEED, instances, True)
        try:
            diff = _compare(_region(first), _region(second), instances, 1)
        except Exception as e:  # a chunk caught mid-write by the second run's save: treat as a failed attempt, retry
            print(f"  note: verification run of {root.name} unreadable ({e!r}), retrying", flush=True)
            diff = [("<unreadable>", 0, [])]
        shutil.rmtree(other, ignore_errors=True)
        if not diff:
            break
        keys = {(name, ticks) for name, ticks, _ in diff}
        # an instance is unstable only if it keeps differing: intersect over attempts (a one-off start-up race clears)
        unstable = keys if attempt == 0 else unstable & keys
        if not unstable:
            break
    unstable_file.write_text(_json.dumps(sorted(unstable)))
    if unstable:
        print(f"  note: vanilla shard {root.name}: {len(unstable)} instance(s) not reproducible in vanilla (excluded, listed below)", flush=True)
    return first, unstable


def _shard_job(si):
    import importlib
    lab = importlib.import_module("lab")
    instances = _SHARDS[si]
    time.sleep(si * 4)  # stagger server starts so lab.free_port() cannot hand the same port to two servers
    key = _shard_key(lab, instances)
    vroot, unstable = _vanilla_verified(lab, lab.LOCAL / "worlds" / f"vanilla-redstone-{key}", instances, _FRESH)
    proot, perr = pumpkin_run(lab, vroot, instances, tag=f"-s{si}", probe=_PROBE)
    vc = anvil.read_dimension_chunks(vroot / "dimensions" / "minecraft" / "overworld" / "region")
    pc = anvil.read_dimension_chunks(proot / "dimensions" / "minecraft" / "overworld" / "region")
    bad_list = [b for b in _compare(vc, pc, instances, 8) if (b[0], b[1]) not in unstable]
    if os.environ.get("CMDX_FEEDBACK", "1") != "0" and any(n.startswith("cmdx_") for n, _, _ in instances):
        # feedback text of the observed command (cmdx_*): compared in addition to blocks; CMDX_FEEDBACK=1
        try:
            vf = json.loads((vroot.parent / "feedback.json").read_text())
            pf = json.loads((proot / "feedback.json").read_text())
        except Exception as e:
            vf, pf = {}, {}
            print(f"  note: no feedback files ({e!r})", flush=True)
        dump = os.environ.get("CMDX_FEEDBACK_DUMP")
        for idx, (name, build, ticks) in enumerate(instances):
            ox = str(idx * 16 + 2)
            if dump and name.startswith("cmdx_"):
                with open(dump, "a") as fh:
                    fh.write(json.dumps([name, vf.get(ox), pf.get(ox), next((c.split(" run ", 1)[1] for c in build(int(ox)) if c.startswith("execute store success score #s")), "")]) + "\n")
            if name.startswith("cmdx_") and (name, ticks) not in unstable and vf.get(ox, []) != pf.get(ox, []):
                bad_list.append((name, ticks, [(("feedback",), " | ".join(vf.get(ox, [])) or "<none>", " | ".join(pf.get(ox, [])) or "<none>")]))
    return si, len(instances), bad_list, perr, sorted(unstable)


def run(lab, fresh=False, show=8):
    global _SHARDS, _FRESH, _PROBE
    import concurrent.futures as cf
    import multiprocessing as mp
    empty = lab.LOCAL / "empty.txt"
    empty.parent.mkdir(parents=True, exist_ok=True)
    empty.write_text("\n")
    anvil.set_defaults(lab.run_oracle("BlockDefaults", empty).splitlines())
    instances = scenarios()
    # the 26.4 server's force-load of a shard (16.6k scenarios over 6 shards: 2.7k chunks each) runs out of the 1.5 GB default heap (OutOfMemoryError in the IO workers,
    # then `force loaded` never appears); run it with `REDSTONE_SHARDS=12 REDSTONE_WORKERS=4 LIVE_MEM_MAX=0`
    os.environ.setdefault("PARITY_XMX", "4096m")
    count = max(1, int(os.environ.get("REDSTONE_SHARDS", "6")))
    _SHARDS = _make_shards(lab, instances, count)
    _FRESH = fresh
    _PROBE = lab.probe_binary()  # build once up front, workers only run the binary
    # memory guard: each vanilla shard is a JVM (-Xmx 1.5 GB by default) plus an in-process Pumpkin server; do not start the
    # shards while the machine is short of memory (other agents compile pumpkin_core at ~8 GB per rustc)
    need = 2 + 3 * max(1, min(len(_SHARDS), int(os.environ.get("REDSTONE_WORKERS", str(len(_SHARDS))))))
    while int(open("/proc/meminfo").read().split("MemAvailable:")[1].split()[0]) / 1048576 < need:
        print(f"  waiting for {need} GB of free memory...", flush=True)
        time.sleep(15)
    t0 = time.time()
    results = {}
    lockf = None
    if len(instances) > 400 and os.environ.get("REDSTONE_NOLOCK") != "1":
        import fcntl
        lockf = open("/tmp/parity-full.lock", "w")
        print("  waiting for the machine-wide full-corpus lock (/tmp/parity-full.lock)...", flush=True)
        fcntl.flock(lockf, fcntl.LOCK_EX)
        t0 = time.time()
    if len(_SHARDS) == 1:
        si, n, bad_list, perr, unst = _shard_job(0)
        results[si] = (n, bad_list, perr, unst)
    else:
        with cf.ProcessPoolExecutor(max_workers=max(1, min(len(_SHARDS), int(os.environ.get("REDSTONE_WORKERS", str(len(_SHARDS)))))), mp_context=mp.get_context("fork")) as pool:
            for si, n, bad_list, perr, unst in pool.map(_shard_job, range(len(_SHARDS))):
                results[si] = (n, bad_list, perr, unst)
    if lockf:
        lockf.close()
    bad = 0
    by_name = collections.Counter()
    errs = []
    all_unstable = []
    for si in sorted(results):
        n, bad_list, perr, unst = results[si]
        all_unstable += unst
        if perr.strip():
            errs.append(perr.strip())
        for name, ticks, diffs in bad_list:
            bad += 1
            by_name[name] += 1
            if by_name[name] <= 2:
                print(f"  {name} ticks={ticks}: {len(diffs)} block diffs")
                for k, a, b in diffs[:show]:
                    print(f"      {k}: vanilla={a} pumpkin={b}")
    if errs:
        print("  pumpkin stderr (first lines):\n" + "\n".join("    " + l for l in errs[0].splitlines()[:6]))
    print(f"  failing instances by circuit: {dict(by_name)}")
    if all_unstable:
        names = collections.Counter(n for n, _ in all_unstable)
        print(f"  vanilla-unstable instances EXCLUDED from this comparison ({len(all_unstable)}): {dict(names)}")
    print(f"  ({len(instances)} scenarios in {len(_SHARDS)} shards, {time.time() - t0:.0f}s)")
    return {"cases": len(instances), "mismatches": bad}
