"""Block-level nether portal behaviour (BLOCK-13, deterministic part of DIMN-01). Commands only, no players.

Covers vanilla `PortalShape` (findAnyShape / isValid / isComplete / createPortalBlocks), `BaseFireBlock.onPlace` (portal ignition by
fire and soul fire), `NetherPortalBlock.updateShape` (collapse of a portal when frame or interior changes) and direct
`nether_portal` placement. Entity transfer, destination search and portal-linked mob spawning are NOT covered here.

Geometry: a frame has `w` x `h` interior cells and obsidian on the four sides (corners optional); the bottom bar sits on the
stone floor row Y0. Axis x portals extend along x at z = 5, axis z portals along z at x = ox + 3. Big frames use the harness's
wide/deep/tall instance attributes (see `box_of` in redstone_world.py).
"""


def register(add, ctx):
    Y = ctx.Y0
    ZC = 5      # z of axis-x portals
    XC = 3      # x offset of axis-z portals
    IZ = 1      # first interior z of axis-z portals

    class P:
        """One portal frame: cell(i, j) is interior column i (0 = left/low coordinate), row j (0 = bottom)."""

        def __init__(self, ox, axis, w, h, x0=None, z0=None, y0=None):
            self.axis, self.w, self.h = axis, w, h
            self.y0 = Y + 1 if y0 is None else y0   # y of the lowest interior row
            if axis == "x":
                self.x0 = ox + 1 if x0 is None else x0
                self.z0 = ZC if z0 is None else z0
            else:
                self.x0 = ox + XC if x0 is None else x0
                self.z0 = IZ if z0 is None else z0

        def pos(self, i, j):
            """position of column i (-1 .. w = frame columns) row j (-1 .. h = frame rows)"""
            if self.axis == "x":
                return self.x0 + i, self.y0 + j, self.z0
            return self.x0, self.y0 + j, self.z0 + i

        def fillcmd(self, a, b, block):
            (x1, y1, z1), (x2, y2, z2) = self.pos(*a), self.pos(*b)
            return f"fill {x1} {y1} {z1} {x2} {y2} {z2} {block}"

        def set(self, i, j, block):
            x, y, z = self.pos(i, j)
            return f"setblock {x} {y} {z} {block}"

        def frame(self, block="obsidian", corners=True):
            w, h = self.w, self.h
            out = [self.fillcmd((0, -1), (w - 1, -1), block), self.fillcmd((0, h), (w - 1, h), block),
                   self.fillcmd((-1, 0), (-1, h - 1), block), self.fillcmd((w, 0), (w, h - 1), block)]
            if corners:
                out += [self.set(-1, -1, block), self.set(w, -1, block), self.set(-1, h, block), self.set(w, h, block)]
            return out

        def frame_cells(self, corners=True):
            w, h = self.w, self.h
            cells = [(i, -1) for i in range(w)] + [(i, h) for i in range(w)] + [(-1, j) for j in range(h)] + [(w, j) for j in range(h)]
            if corners:
                cells += [(-1, -1), (w, -1), (-1, h), (w, h)]
            return cells

        def cells(self):
            return [(i, j) for j in range(self.h) for i in range(self.w)]

        def perp(self, i, j, d):
            """position one block off the portal plane (d = -1 / +1)"""
            x, y, z = self.pos(i, j)
            return (x, y, z + d) if self.axis == "x" else (x + d, y, z)

    def setb(pos, block):
        return f"setblock {pos[0]} {pos[1]} {pos[2]} {block}"

    def lit(p, fire="fire", cell=(0, 0)):
        return [p.set(*cell, fire)]

    def reg(name, build, ticks=2, **attrs):
        for k, v in attrs.items():
            setattr(build, k, v)
        add("portal_" + name, build, ticks)

    # ---------------------------------------------------------------- 1. frame size grid, ignition inside the frame
    for axis in "xz":
        wmax = 12 if axis == "x" else 11
        for w in range(1, wmax + 1):
            for h in range(2, 6):
                def build(ox, axis=axis, w=w, h=h):
                    p = P(ox, axis, w, h)
                    return p.frame() + lit(p)
                reg(f"size_{axis}_{w}x{h}", build)
    # tall frames (height up to 22: 21 is the maximum, 22 is too tall)
    for axis in "xz":
        for w in (2, 3, 5):
            for h in range(6, 23):
                def build(ox, axis=axis, w=w, h=h):
                    p = P(ox, axis, w, h)
                    return p.frame() + lit(p)
                reg(f"tall_{axis}_{w}x{h}", build, top=Y + 25)
    # wide frames (width up to 21, 22 is too wide): axis x use two chunk columns, axis z use two chunk rows
    for w in range(13, 24):
        for h in (3, 5):
            def build(ox, w=w, h=h):
                p = P(ox, "x", w, h)
                return p.frame() + lit(p)
            reg(f"wide_x_{w}x{h}", build, span=2)
    for w in range(12, 24):
        def build(ox, w=w):
            p = P(ox, "z", w, 3)
            return p.frame() + lit(p)
        reg(f"wide_z_{w}x3", build, deep=2)
    for axis, kw in (("x", dict(span=2)), ("z", dict(deep=2))):
        for w, h in ((21, 21), (22, 21), (21, 22), (2, 21), (21, 3)):
            def build(ox, axis=axis, w=w, h=h):
                p = P(ox, axis, w, h)
                return p.frame() + lit(p, cell=(w // 2, h // 2))
            reg(f"big_{axis}_{w}x{h}", build, top=Y + 25, **kw)
    # a big portal with an obstruction row high up, a half-built big frame and wide frames with a missing end
    for axis, kw in (("x", dict(span=2)), ("z", dict(deep=2))):
        def build(ox, axis=axis):
            p = P(ox, axis, 21, 4)
            return p.frame() + [p.set(20, -1, "air")] + lit(p)
        reg(f"big_{axis}_missing_end_bottom", build, **kw)
        def build(ox, axis=axis):
            p = P(ox, axis, 21, 4)
            return p.frame() + [p.set(20, 4, "air")] + lit(p)
        reg(f"big_{axis}_missing_end_top", build, **kw)
        def build(ox, axis=axis):
            p = P(ox, axis, 21, 4)
            return p.frame() + lit(p, cell=(20, 3))
        reg(f"big_{axis}_ignite_far_corner", build, **kw)

    # ---------------------------------------------------------------- 2. ignition position and fire kind
    for axis in "xz":
        for fire in ("fire", "soul_fire", "fire[age=7]", "fire[age=15]"):
            for w, h in ((2, 3), (3, 4)):
                for (i, j) in P(0, axis, w, h).cells():
                    if (w, h) == (3, 4) and (i, j) not in ((0, 0), (1, 1), (2, 3), (1, 3), (2, 0)):
                        continue
                    if fire.startswith("fire[") and (w, h) == (3, 4):
                        continue
                    def build(ox, axis=axis, w=w, h=h, i=i, j=j, fire=fire):
                        p = P(ox, axis, w, h)
                        return p.frame() + [p.set(i, j, fire)]
                    reg(f"ignite_{axis}_{w}x{h}_{fire.replace('[', '_').replace(']', '').replace('=', '')}_{i}_{j}", build)
    # fire at every frame position (replaces the frame block), at positions just outside, above, on the floor below
    for axis in "xz":
        p0 = P(0, axis, 2, 3)
        for (i, j) in p0.frame_cells():
            for fire in ("fire", "soul_fire"):
                def build(ox, axis=axis, i=i, j=j, fire=fire):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + [p.set(i, j, fire)]
                reg(f"fire_on_frame_{axis}_{fire}_{i}_{j}", build)
        outside = [(-2, 0), (-2, 1), (2 + 1, 1), (0, 4), (1, 4), (-1, 4), (2, 4), (0, -2), (1, -2)]
        for (i, j) in outside:
            def build(ox, axis=axis, i=i, j=j):
                p = P(ox, axis, 2, 3)
                return p.frame() + [p.set(i, j, "fire")]
            reg(f"fire_outside_{axis}_{i}_{j}", build)
        for d in (-1, 1):
            for j in (0, 1, 2):
                def build(ox, axis=axis, d=d, j=j):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + [setb(p.perp(0, j, d), "fire")]
                reg(f"fire_beside_{axis}_{d}_{j}", build)
    # fire placed on top of the frame / next to it with an existing fire inside, two fires in a row
    for axis in "xz":
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, 0, "fire"), p.set(1, 2, "fire")]
        reg(f"fire_twice_{axis}", build)

        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, 0, "fire"), "tick 3", p.set(0, 0, "fire")]
        reg(f"fire_on_active_same_{axis}", build)

        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, 1, "fire"), "tick 2", p.set(0, 1, "soul_fire")]
        reg(f"soul_fire_over_fire_{axis}", build, 6)

    # ---------------------------------------------------------------- 3. bad frames
    for axis in "xz":
        for (i, j) in P(0, axis, 2, 3).frame_cells():
            for block in ("air", "crying_obsidian", "stone", "glass", "obsidian[]" if False else "netherrack", "gold_block", "bedrock"):
                if axis == "z" and block in ("glass", "gold_block", "bedrock", "netherrack"):
                    continue
                def build(ox, axis=axis, i=i, j=j, block=block):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + [p.set(i, j, block)] + lit(p)
                reg(f"badframe_{axis}_{block}_{i}_{j}", build)
    # each corner of different sizes missing, all corners missing, only corners
    for axis in "xz":
        for w, h in ((2, 3), (3, 3), (4, 5), (2, 5)):
            def build(ox, axis=axis, w=w, h=h):
                p = P(ox, axis, w, h)
                return p.frame(corners=False) + lit(p)
            reg(f"nocorners_{axis}_{w}x{h}", build)
            def build(ox, axis=axis, w=w, h=h):
                p = P(ox, axis, w, h)
                return p.frame(corners=False) + [p.set(-1, -1, "obsidian"), p.set(w, h, "obsidian")] + lit(p)
            reg(f"twocorners_{axis}_{w}x{h}", build)
            def build(ox, axis=axis, w=w, h=h):
                p = P(ox, axis, w, h)
                return [p.set(-1, -1, "obsidian"), p.set(w, h, "obsidian"), p.set(-1, h, "obsidian"), p.set(w, -1, "obsidian")] + lit(p)
            reg(f"onlycorners_{axis}_{w}x{h}", build)
    # frame sides only partly present: only left+right columns / only top+bottom / only three sides
    for axis in "xz":
        for keep in ("lr", "tb", "lrt", "lrb", "ltb", "rtb", "l", "r", "t", "b"):
            def build(ox, axis=axis, keep=keep):
                p = P(ox, axis, 2, 3)
                out = []
                if "b" in keep:
                    out.append(p.fillcmd((0, -1), (1, -1), "obsidian"))
                if "t" in keep:
                    out.append(p.fillcmd((0, 3), (1, 3), "obsidian"))
                if "l" in keep:
                    out.append(p.fillcmd((-1, 0), (-1, 2), "obsidian"))
                if "r" in keep:
                    out.append(p.fillcmd((2, 0), (2, 2), "obsidian"))
                return out + lit(p)
            reg(f"partial_{axis}_{keep}", build)
    # obsidian wall (3 high) bigger than the frame, frame next to a larger obsidian slab, frame embedded in an obsidian wall
    for axis in "xz":
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return [p.fillcmd((-3, -1), (5, 5), "obsidian"), p.fillcmd((0, 0), (1, 2), "air")] + lit(p)
        reg(f"embedded_wall_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return [p.fillcmd((-3, -1), (5, 5), "obsidian"), p.fillcmd((0, 0), (1, 3), "air")] + lit(p)
        reg(f"embedded_wall_tall_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return [p.fillcmd((-1, -1), (4, 3), "obsidian"), p.fillcmd((0, 0), (1, 2), "air")] + lit(p)
        reg(f"embedded_wide_{axis}", build)
        # a frame whose floor is air (frame floating) and a frame standing on obsidian floor
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3, y0=Y + 4)
            return p.frame() + lit(p)
        reg(f"floating_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3, y0=Y + 2)
            return p.frame() + lit(p) + [p.set(0, -2, "air")]
        reg(f"raised_{axis}", build)
        # interior two rows deeper than the frame (frame bottom bar on obsidian pile)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3, y0=Y + 3)
            return p.frame() + [p.fillcmd((-1, -3), (2, -2), "obsidian")] + lit(p, cell=(0, 2))
        reg(f"pile_{axis}", build)

    # ---------------------------------------------------------------- 4. extra blocks inside the frame before lighting
    # `tall_grass[half=lower]` by command leaves a lone lower half on both (`creates_partner_on_placed` in setblock.rs)
    inner = ["tall_grass[half=lower]", "stone", "glass", "torch", "water", "lava", "snow", "fire", "soul_fire", "cobweb", "nether_portal[axis=x]",
             "nether_portal[axis=z]", "short_grass", "stone_button[face=floor,facing=north]", "oak_slab[type=bottom]", "obsidian",
             "crying_obsidian", "redstone_wire", "rail", "oak_sign[rotation=0]", "carpet" if False else "white_carpet", "ladder[facing=north]",
             "vine[south=true]", "light[level=7]", "structure_void", "barrier", "lever[face=floor,facing=north,powered=false]"]
    for axis in "xz":
        for blk in inner:
            cells = P(0, axis, 2, 3).cells() if axis == "x" else [(0, 0), (1, 2), (0, 1)]
            for (i, j) in cells:
                fc = (0, 2) if (i, j) == (0, 0) else (0, 0)
                def build(ox, axis=axis, blk=blk, i=i, j=j, fc=fc):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + [p.set(i, j, blk)] + lit(p, cell=fc)
                reg(f"inner_{axis}_{blk.split('[')[0]}{'_' + blk.split('=')[-1].rstrip(']') if '[' in blk else ''}_{i}_{j}", build)
    # water / lava that flows into the empty frame from the side before the fire is placed. A water source gets a glass block
    # above it (`roof`): the corpus stands at y 200 in a grove, where `tickPrecipitation` turns a water source open to the sky
    # into ice at random on either server (1 / 48 per chunk and tick; a Pumpkin run froze one, its flow fell back and also
    # changed the neighbouring instance)
    def roof(pos, liquid):
        return [setb((pos[0], pos[1] + 1, pos[2]), "glass")] if liquid == "water" else []
    for axis in "xz":
        for liquid in ("water", "lava"):
            for (i, j) in ((0, 2), (1, 0), (0, 0), (1, 1)):
                for d in (-1, 1):
                    def build(ox, axis=axis, liquid=liquid, i=i, j=j, d=d):
                        p = P(ox, axis, 2, 3)
                        return p.frame() + roof(p.perp(i, j, d), liquid) + [setb(p.perp(i, j, d), liquid)]
                    # not lit: shows the fluid flowing into the interior
                    reg(f"flow_unlit_{axis}_{liquid}_{i}_{j}_{d}", build, 40)
                    def build(ox, axis=axis, liquid=liquid, i=i, j=j, d=d):
                        p = P(ox, axis, 2, 3)
                        return p.frame() + roof(p.perp(i, j, d), liquid) + [setb(p.perp(i, j, d), liquid), "tick 30", p.set(1, 2, "fire")]
                    reg(f"flow_then_light_{axis}_{liquid}_{i}_{j}_{d}", build, 6)
                    # liquid next to an active portal: does not flow into portal blocks
                    def build(ox, axis=axis, liquid=liquid, i=i, j=j, d=d):
                        p = P(ox, axis, 2, 3)
                        return p.frame() + lit(p) + roof(p.perp(i, j, d), liquid) + ["tick 1", setb(p.perp(i, j, d), liquid)]
                    reg(f"flow_active_{axis}_{liquid}_{i}_{j}_{d}", build, 40)
        # liquid placed above the frame top, over the interior column
        for liquid in ("water", "lava"):
            def build(ox, axis=axis, liquid=liquid):
                p = P(ox, axis, 2, 3)
                return p.frame() + lit(p) + roof(p.pos(0, 4), liquid) + ["tick 1", p.set(0, 4, liquid)]
            reg(f"flow_above_{axis}_{liquid}", build, 40)

    # ---------------------------------------------------------------- 5. collapse: change something after the portal is active
    mods = ["air", "stone", "water", "lava", "fire", "soul_fire", "glass", "obsidian", "crying_obsidian", "nether_portal[axis=x]",
            "nether_portal[axis=z]", "torch", "snow", "short_grass"]
    for axis in "xz":
        p0 = P(0, axis, 2, 3)
        for (i, j) in p0.cells() + p0.frame_cells():
            for m in mods:
                if axis == "z" and m not in ("air", "stone", "water", "fire", "obsidian", "nether_portal[axis=x]", "nether_portal[axis=z]"):
                    continue
                for tk in ((2, 6) if m in ("air", "stone") else (2,)):
                    def build(ox, axis=axis, i=i, j=j, m=m):
                        p = P(ox, axis, 2, 3)
                        return p.frame() + lit(p) + ["tick 1", p.set(i, j, m)]
                    reg(f"change_{axis}_{m.replace('[', '_').replace(']', '').replace('=', '')}_{i}_{j}", build, tk)
    # destroy via `setblock ... destroy` and `fill ... destroy` and a removed pair
    for axis in "xz":
        for (i, j) in ((0, 0), (1, 2), (-1, 1), (2, 1), (0, -1), (1, 3)):
            def build(ox, axis=axis, i=i, j=j):
                p = P(ox, axis, 2, 3)
                x, y, z = p.pos(i, j)
                return p.frame() + lit(p) + ["tick 1", f"setblock {x} {y} {z} air destroy"]
            reg(f"destroy_{axis}_{i}_{j}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + lit(p) + ["tick 1", p.fillcmd((-1, 0), (-1, 2), "air")]
        reg(f"remove_left_col_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + lit(p) + ["tick 1", p.fillcmd((0, 0), (1, 2), "stone")]
        reg(f"fill_interior_stone_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + lit(p) + ["tick 1", p.fillcmd((0, 0), (1, 2), "air")]
        reg(f"fill_interior_air_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + lit(p) + ["tick 1", p.fillcmd((0, 0), (1, 2), "air replace nether_portal")]
        reg(f"fill_replace_portal_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + lit(p) + ["tick 1", p.fillcmd((-1, -1), (2, 3), "air")]
        reg(f"remove_everything_{axis}", build)
        # clone / structure-like replacement with the same states (`fill ... keep`, `replace`) keeps the portal
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + lit(p) + ["tick 1", p.fillcmd((-1, -1), (2, 3), "obsidian replace obsidian")]
        reg(f"replace_frame_same_{axis}", build)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + lit(p) + ["tick 1", p.fillcmd((0, 0), (1, 2), f"nether_portal[axis={axis}]")]
        reg(f"replace_portal_same_{axis}", build)
    # larger portals: breaking one block of a big portal
    for axis in "xz":
        for (i, j) in ((0, 0), (1, 1), (2, 3), (3, 4), (-1, 2), (4, 2), (2, -1), (2, 5), (0, 4), (-1, -1), (4, 5)):
            for m in ("air", "stone"):
                def build(ox, axis=axis, i=i, j=j, m=m):
                    p = P(ox, axis, 4, 5, y0=Y + 1)
                    return p.frame() + lit(p) + ["tick 1", p.set(i, j, m)]
                reg(f"change_big_{axis}_{m}_{i}_{j}", build, top=Y + 8)

    # ---------------------------------------------------------------- 6. nether_portal placed directly
    for axis in "xz":
        for ax2 in ("x", "z"):
            p0 = P(0, axis, 2, 3)
            for (i, j) in ((0, 0), (1, 0), (0, 1), (1, 2), (0, 2)):
                # inside a complete frame: single block, then neighbours; no fire
                def build(ox, axis=axis, ax2=ax2, i=i, j=j):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + [p.set(i, j, f"nether_portal[axis={ax2}]")]
                reg(f"direct_frame_{axis}_{ax2}_{i}_{j}", build)
            def build(ox, axis=axis, ax2=ax2):
                p = P(ox, axis, 2, 3)
                return p.frame() + [p.fillcmd((0, 0), (1, 2), f"nether_portal[axis={ax2}]")]
            reg(f"direct_frame_fill_{axis}_{ax2}", build)
            def build(ox, axis=axis, ax2=ax2):
                p = P(ox, axis, 2, 3)
                return p.frame() + [p.fillcmd((0, 0), (1, 1), f"nether_portal[axis={ax2}]")]
            reg(f"direct_frame_partial_fill_{axis}_{ax2}", build)
            def build(ox, axis=axis, ax2=ax2):
                p = P(ox, axis, 2, 3)
                return p.frame() + [p.fillcmd((0, 0), (1, 2), f"nether_portal[axis={ax2}]"), "tick 2", p.set(0, 0, "air")]
            reg(f"direct_frame_fill_then_break_{axis}_{ax2}", build)
            # without any frame
            def build(ox, axis=axis, ax2=ax2):
                p = P(ox, axis, 2, 3)
                return [p.set(0, 0, f"nether_portal[axis={ax2}]")]
            reg(f"direct_alone_{axis}_{ax2}", build)
            def build(ox, axis=axis, ax2=ax2):
                p = P(ox, axis, 2, 3)
                return [p.fillcmd((0, 0), (1, 2), f"nether_portal[axis={ax2}]")]
            reg(f"direct_noframe_fill_{axis}_{ax2}", build)
            def build(ox, axis=axis, ax2=ax2):
                p = P(ox, axis, 2, 3)
                return [p.fillcmd((0, 0), (0, 2), f"nether_portal[axis={ax2}]")]
            reg(f"direct_noframe_column_{axis}_{ax2}", build)
            # frame with missing parts + direct portal inside
            for cell in ((-1, 1), (0, 3), (1, -1), (-1, -1)):
                def build(ox, axis=axis, ax2=ax2, cell=cell):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + [p.set(*cell, "air"), p.fillcmd((0, 0), (1, 2), f"nether_portal[axis={ax2}]")]
                reg(f"direct_brokenframe_{axis}_{ax2}_{cell[0]}_{cell[1]}", build)
            # direct portal block then a block next to it
            for m in ("stone", "air", "obsidian", "water"):
                def build(ox, axis=axis, ax2=ax2, m=m):
                    p = P(ox, axis, 2, 3)
                    return [p.set(0, 0, f"nether_portal[axis={ax2}]"), "tick 1", p.set(1, 0, m)]
                reg(f"direct_alone_then_{axis}_{ax2}_{m}", build)
        # portal blocks sitting in a complete lit portal replaced by the other axis in one cell
        def build(ox, axis=axis):
            p = P(ox, axis, 3, 3)
            return p.frame() + lit(p) + ["tick 1", p.set(1, 1, "nether_portal[axis=y]" if False else f"nether_portal[axis={'z' if axis == 'x' else 'x'}]")]
        reg(f"cross_axis_cell_{axis}", build)

    # ---------------------------------------------------------------- 7. shared frames, adjacent and stacked portals
    # two portals side by side sharing the middle column (axis x)
    def two_side(ox, axis):
        a = P(ox, axis, 2, 3)
        # second portal starts at i=3 (shared column i=2)
        if axis == "x":
            b = P(ox, axis, 2, 3, x0=a.x0 + 3)
        else:
            b = P(ox, axis, 2, 3, z0=a.z0 + 3)
        return a, b
    for axis in "xz":
        for order in ("ab", "ba"):
            def build(ox, axis=axis, order=order):
                a, b = two_side(ox, axis)
                out = a.frame() + b.frame()
                for q in order:
                    out += lit(a if q == "a" else b)
                return out
            reg(f"shared_side_{axis}_{order}", build)
        for brk in ("shared_mid", "a_left", "b_right", "a_int", "b_int", "shared_top", "shared_bottom", "shared_corner_top"):
            def build(ox, axis=axis, brk=brk):
                a, b = two_side(ox, axis)
                out = a.frame() + b.frame() + lit(a) + lit(b) + ["tick 1"]
                cell = {"shared_mid": a.set(2, 1, "air"), "a_left": a.set(-1, 1, "air"), "b_right": b.set(2, 1, "air"),
                        "a_int": a.set(0, 1, "air"), "b_int": b.set(1, 2, "air"), "shared_top": a.set(2, 3, "air"),
                        "shared_bottom": a.set(2, -1, "air"), "shared_corner_top": a.set(2, 2, "air")}[brk]
                return out + [cell]
            reg(f"shared_break_{axis}_{brk}", build)
    # sharing only a corner post (diagonal)
    for axis in "xz":
        def build(ox, axis=axis):
            a = P(ox, axis, 2, 3)
            b = P(ox, axis, 2, 3, y0=a.y0 + 4) if False else None
            b = P(ox, axis, 2, 3, x0=a.x0 + 3 if axis == "x" else None, z0=a.z0 + 3 if axis == "z" else None, y0=a.y0 + 4)
            return a.frame() + b.frame() + lit(a) + lit(b)
        reg(f"shared_diagonal_{axis}", build, top=Y + 10)
    # stacked portals sharing the bar between them
    for axis in "xz":
        for brk in (None, "bar", "bar_end", "lower_int", "upper_int"):
            for order in ("ab", "ba"):
                def build(ox, axis=axis, brk=brk, order=order):
                    a = P(ox, axis, 2, 3)
                    b = P(ox, axis, 2, 3, y0=a.y0 + 4)
                    out = a.frame() + b.frame()
                    for q in order:
                        out += lit(a if q == "a" else b)
                    if brk:
                        out += ["tick 1", {"bar": a.set(0, 3, "air"), "bar_end": a.set(-1, 3, "air"),
                                           "lower_int": a.set(1, 1, "air"), "upper_int": b.set(0, 1, "air")}[brk]]
                    return out
                reg(f"stacked_{axis}_{brk}_{order}", build, top=Y + 10)
    # perpendicular portals sharing the corner column / crossing frames
    for first in "xz":
        def build(ox, first=first):
            a = P(ox, "x", 2, 3, x0=ox + 1, z0=3)
            b = P(ox, "z", 2, 3, x0=ox + 4, z0=4)     # shares column (ox+4, 3): a's right column is x = ox+3, so no
            return a.frame() + b.frame() + (lit(a) + lit(b) if first == "x" else lit(b) + lit(a))
        reg(f"perp_near_{first}", build)
        def build(ox, first=first):
            a = P(ox, "x", 2, 3, x0=ox + 1, z0=3)
            b = P(ox, "z", 2, 3, x0=ox + 3, z0=4)     # b's column x = ox+3 is a's right frame column
            return a.frame() + b.frame() + (lit(a) + lit(b) if first == "x" else lit(b) + lit(a))
        reg(f"perp_shared_post_{first}", build)
        def build(ox, first=first):
            a = P(ox, "x", 2, 3, x0=ox + 1, z0=3)
            b = P(ox, "z", 2, 3, x0=ox + 3, z0=3)     # b starts at a's corner post column (ox+3, 3) interior: overlaps frame
            return a.frame() + b.frame() + (lit(a) + lit(b) if first == "x" else lit(b) + lit(a))
        reg(f"perp_overlap_{first}", build)
        def build(ox, first=first):
            a = P(ox, "x", 2, 3, x0=ox + 1, z0=3)
            b = P(ox, "z", 2, 3, x0=ox + 2, z0=4)     # b crosses a's interior plane: interior is shared air
            return a.frame() + b.frame() + (lit(a) + lit(b) if first == "x" else lit(b) + lit(a))
        reg(f"perp_cross_{first}", build)
    # two frames: one directly behind the other (portal planes adjacent)
    for axis in "xz":
        for order in ("ab", "ba"):
            def build(ox, axis=axis, order=order):
                a = P(ox, axis, 2, 3)
                b = P(ox, axis, 2, 3, z0=a.z0 + 1) if axis == "x" else P(ox, axis, 2, 3, x0=a.x0 + 1)
                out = a.frame() + b.frame()
                for q in order:
                    out += lit(a if q == "a" else b)
                return out
            reg(f"adjacent_planes_{axis}_{order}", build)
            def build(ox, axis=axis, order=order):
                a = P(ox, axis, 2, 3)
                b = P(ox, axis, 2, 3, z0=a.z0 + 1) if axis == "x" else P(ox, axis, 2, 3, x0=a.x0 + 1)
                out = a.frame() + b.frame() + lit(a) + lit(b) + ["tick 1", a.set(0, 0, "air")]
                return out
            reg(f"adjacent_planes_break_{axis}_{order}", build)
    # portal inside a bigger lit portal's frame row (overlapping interior): small frame inside a large lit one
    for axis in "xz":
        def build(ox, axis=axis):
            a = P(ox, axis, 5, 4)
            b = P(ox, axis, 2, 3, x0=a.x0 + 1 if axis == "x" else None, z0=a.z0 + 1 if axis == "z" else None)
            return a.frame() + lit(a) + ["tick 1"] + b.frame() + lit(b)
        reg(f"frame_inside_lit_{axis}", build)

    # ---------------------------------------------------------------- 8. fire and soul fire next to / on active portals
    for axis in "xz":
        for fire in ("fire", "soul_fire"):
            for (i, j, d) in ((0, 0, -1), (0, 0, 1), (1, 2, -1), (0, 1, 1)):
                def build(ox, axis=axis, fire=fire, i=i, j=j, d=d):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + lit(p) + ["tick 1", setb(p.perp(i, j, d), fire)]
                reg(f"firenear_{axis}_{fire}_{i}_{j}_{d}", build, 30)
            for (i, j) in ((0, 3), (1, 3), (-1, 3), (0, 4), (1, 4), (-2, 1)):
                def build(ox, axis=axis, fire=fire, i=i, j=j):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + lit(p) + ["tick 1", p.set(i, j + (1 if j == 3 else 0), fire)]
                reg(f"fireabove_{axis}_{fire}_{i}_{j}", build, 30)
            for (i, j) in ((0, 0), (1, 1), (0, 2)):
                def build(ox, axis=axis, fire=fire, i=i, j=j):
                    p = P(ox, axis, 2, 3)
                    return p.frame() + lit(p) + ["tick 1", p.set(i, j, fire)]
                reg(f"fire_in_portal_{axis}_{fire}_{i}_{j}", build, 30)
        # netherrack under fire inside / fire placed in air under the frame
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, -1, "netherrack"), p.set(0, 0, "fire")]
        reg(f"fire_netherrack_frame_{axis}", build, 30)
        def build(ox, axis=axis):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, 0, "fire"), "tick 1", p.set(0, 3, "netherrack"), p.set(0, 4, "fire")]
        reg(f"fire_over_top_{axis}", build, 30)
    # fire with fire already lit adjacent / burning frame with flammable block planks inside
    for axis in "xz":
        for blk in ("oak_planks", "hay_block", "wool" if False else "white_wool", "tnt"):
            def build(ox, axis=axis, blk=blk):
                p = P(ox, axis, 2, 3)
                return p.frame() + [p.set(0, 0, blk), p.set(1, 2, blk), p.set(1, 1, "fire")]
            reg(f"fire_flammable_inside_{axis}_{blk}", build, 20)

    # ---------------------------------------------------------------- 9. other states and frames of other dimensions-like sizes
    for axis in "xz":
        for fire in ("fire[north=true]", "fire[up=true]", "fire[age=3,east=true,west=true]", "fire[age=0]"):
            def build(ox, axis=axis, fire=fire):
                p = P(ox, axis, 3, 3)
                return p.frame() + [p.set(1, 1, fire)]
            reg(f"firestate_{axis}_{fire.replace('[', '_').replace(']', '').replace('=', '').replace(',', '_')}", build)
    # portal blocks with a frame of the other axis (axis x portal placed in a z frame and vice versa) then light
    for axis in "xz":
        other = "z" if axis == "x" else "x"
        def build(ox, axis=axis, other=other):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, 1, f"nether_portal[axis={other}]"), p.set(1, 1, "fire")]
        reg(f"mixed_axis_inside_{axis}", build)
        def build(ox, axis=axis, other=other):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, 1, f"nether_portal[axis={axis}]"), p.set(1, 1, "fire")]
        reg(f"same_axis_inside_{axis}", build)
        def build(ox, axis=axis, other=other):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.set(0, 1, f"nether_portal[axis={axis}]"), "tick 2", p.set(1, 1, "fire")]
        reg(f"same_axis_inside_late_{axis}", build)
        def build(ox, axis=axis, other=other):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.fillcmd((0, 0), (0, 2), f"nether_portal[axis={axis}]"), "tick 2", p.set(1, 1, "fire")]
        reg(f"half_portal_then_fire_{axis}", build)
        def build(ox, axis=axis, other=other):
            p = P(ox, axis, 2, 3)
            return p.frame() + [p.fillcmd((0, 0), (0, 2), f"nether_portal[axis={other}]"), "tick 2", p.set(1, 1, "fire")]
        reg(f"half_portal_other_axis_then_fire_{axis}", build)
