"""Decoders for the clientbound play packets the parity traces compare (entity, metadata, health, inventory, sound,
particle, explosion). Layouts follow the 26.3 stream codecs; a decoder that runs short or leaves bytes is reported
(`_error` / `_left`) instead of guessing, so a layout difference between the two servers shows up as a diff."""
import json

from proto import ROOT, Buf, Short

_A = ROOT / "assets"
ENTITY_TYPES = {v["id"]: k for k, v in json.loads((_A / "entities.json").read_text()).items()}
SOUNDS = json.loads((_A / "sounds.json").read_text())
PARTICLES = json.loads((_A / "particles.json").read_text())
EFFECTS = {v["id"]: k for k, v in json.loads((_A / "effect.json").read_text()).items()}
ATTRIBUTES = {v["id"]: k for k, v in json.loads((_A / "attributes.json").read_text()).items()}
ITEMS = {v["id"]: k for k, v in json.loads((_A / "items.json").read_text()).items()}
POSES = json.loads((_A / "entity_pose.json").read_text())
META_TYPES = {v: k for k, v in json.loads((_A / "meta_data_type.json").read_text()).items()}
TRACKED = json.loads((_A / "tracked_data.json").read_text())
META_NAMES = {etype: {v["id"]: k for k, v in fields.items()} for etype, fields in TRACKED.items()}


def _sound(b):
    """Holder<SoundEvent>: varint id+1, or 0 + inline (location, optional fixed range)."""
    i = b.varint()
    if i:
        return SOUNDS[i - 1] if i - 1 < len(SOUNDS) else i - 1
    name = b.string()
    if b.bool():
        b.f32()
    return name


def _item(b):
    it = b.item()
    if it is None:
        return None
    it["id"] = ITEMS.get(it["id"], it["id"])
    return it


def _particle(b):
    """Particle type id + type-specific options; options other than none are kept raw (rest of the packet)."""
    pid = b.varint()
    return PARTICLES[pid] if pid < len(PARTICLES) else pid


# particle types whose network options are a single int colour (ColorParticleOption); option-less types need
# nothing; any other type stops the metadata decoder (its options are not modelled here)
_COLOR_PARTICLES = {"entity_effect", "tinted_leaves"}
_PLAIN_PARTICLES = {"angry_villager", "happy_villager", "heart", "smoke", "flame", "witch", "poof", "crit", "note",
                    "portal", "enchant", "cloud", "end_rod", "bubble", "splash", "large_smoke", "explosion",
                    "explosion_emitter", "firework", "fishing", "lava", "mycelium", "rain", "soul", "squid_ink",
                    "glow_squid_ink", "totem_of_undying", "white_ash", "ash", "dripping_water", "falling_water",
                    "freezing", "infested", "item_slime", "item_cobweb", "small_gust", "trial_omen", "raid_omen"}


def _particle_list(b):
    out = []
    for _ in range(b.varint()):
        pid = b.varint()
        name = PARTICLES[pid] if pid < len(PARTICLES) else pid
        if name in _COLOR_PARTICLES:
            out.append((name, b.i32()))
        elif name in _PLAIN_PARTICLES:
            out.append(name)
        else:
            raise ValueError(f"particle {name} options not decoded")
    # vanilla builds the list from a `HashMap<Holder, MobEffectInstance>` (identity hashes): its order is random per run
    return tuple(sorted(out, key=str))


def _meta_value(b, t):
    name = META_TYPES.get(t, t)
    if name == "byte":
        return b.i8()
    if name in ("int", "optional_unsigned_int", "direction", "block_state", "optional_block_state", "humanoid_arm",
                "dye_color", "armadillo_state", "sniffer_state", "copper_golem_state", "weathering_copper_state") or name.endswith("_variant") and name != "painting_variant":
        return b.varint()
    if name == "pose":
        p = b.varint()
        return POSES[p] if p < len(POSES) else p
    if name == "long":
        return b.varlong()
    if name == "float":
        return b.f32()
    if name == "string":
        return b.string()
    if name == "component":
        return b.nbt()
    if name == "optional_component":
        return b.nbt() if b.bool() else None
    if name == "item_stack":
        return _item(b)
    if name == "boolean":
        return b.bool()
    if name == "rotations" or name == "vector3":
        return (b.f32(), b.f32(), b.f32())
    if name == "quaternion":
        return (b.f32(), b.f32(), b.f32(), b.f32())
    if name == "block_pos":
        return b.blockpos()
    if name == "optional_block_pos":
        return b.blockpos() if b.bool() else None
    if name == "optional_living_entity_reference":
        return b.uuid() if b.bool() else None
    if name == "particles":
        return _particle_list(b)
    if name == "villager_data":
        return (b.varint(), b.varint(), b.varint())
    if name == "optional_global_pos":
        return (b.string(), b.blockpos()) if b.bool() else None
    raise ValueError(f"metadata type {name} not decoded")


def entity_data(b, ctx):
    eid = b.varint()
    etype = ctx.get("types", {}).get(eid)
    names = META_NAMES.get(etype, {})
    vals = {}
    while True:
        idx = b.u8()
        if idx == 0xFF:
            break
        t = b.varint()
        key = names.get(idx, f"#{idx}")
        try:
            vals[key] = _meta_value(b, t)
        except (ValueError, Short) as e:
            vals[key] = f"<undecoded {META_TYPES.get(t, t)}: {e}>"
            b.rest()
            break
    return {"entity": eid, "values": vals}


def add_entity(b, ctx):
    d = {"entity": b.varint(), "uuid": b.uuid(), "type": b.varint()}
    d["type"] = ENTITY_TYPES.get(d["type"], d["type"])
    ctx.setdefault("types", {})[d["entity"]] = d["type"]
    ctx.setdefault("uuids", {})[d["entity"]] = d["uuid"]
    d["pos"] = (b.f64(), b.f64(), b.f64())
    d["motion"] = b.lpvec3()
    d["pitch"], d["yaw"], d["head_yaw"] = b.angle(), b.angle(), b.angle()
    d["data"] = b.varint()
    return d


def entity_position_sync(b, ctx):
    eid = b.varint()
    path = b.varint()            # PositionPath: 0 = a single position, 1 = steps of (position, ticks) + startImmediately
    if path == 1:
        for _ in range(b.varint()):
            pos = (b.f64(), b.f64(), b.f64())
            b.varint()
        b.bool()
    elif path == 0:
        pos = (b.f64(), b.f64(), b.f64())
    else:
        return {"entity": eid, "path": path, "raw": b.rest().hex()}
    d = {"entity": eid, "pos": pos, "yaw": b.f32(), "pitch": b.f32()}
    b.f32()                      # 26.4: head yaw
    d["on_ground"] = b.bool()
    return d


def teleport_entity(b, ctx):
    return {"entity": b.varint(), "pos": (b.f64(), b.f64(), b.f64()), "motion": (b.f64(), b.f64(), b.f64()),
            "yaw": b.f32(), "pitch": b.f32(), "relatives": b.i32(), "on_ground": b.bool()}


def _vec_delta(b, d):
    """26.3 VecDelta after the `onGround | stepCount << 1` varint: 0 steps = one linear (dx, dy, dz) in 1/4096 block,
    else `steps` x (varint, dx, dy, dz)."""
    props = b.varint()
    d["on_ground"] = bool(props & 1)
    steps = props >> 1
    if steps == 0:
        d["delta"] = (b.i16(), b.i16(), b.i16())
    else:
        b.bool()                 # 26.4: startImmediately
        d["steps"] = [(b.varint(), b.i16(), b.i16(), b.i16()) for _ in range(steps)]
        d["delta"] = tuple(sum(s[i] for s in d["steps"]) for i in (1, 2, 3))
    return d


def move_entity_pos(b, ctx):
    return _vec_delta(b, {"entity": b.varint()})


def move_entity_pos_rot(b, ctx):
    d = _vec_delta(b, {"entity": b.varint()})
    d["yaw"], d["pitch"] = b.angle(), b.angle()
    return d


def move_entity_rot(b, ctx):
    d = {"entity": b.varint(), "on_ground": b.bool()}
    d["yaw"], d["pitch"] = b.angle(), b.angle()
    return d


def rotate_head(b, ctx):
    return {"entity": b.varint(), "head_yaw": b.angle()}


def set_entity_motion(b, ctx):
    return {"entity": b.varint(), "motion": b.lpvec3()}


def remove_entities(b, ctx):
    return {"entities": [b.varint() for _ in range(b.varint())]}


def set_health(b, ctx):
    return {"health": b.f32(), "food": b.varint(), "saturation": b.f32()}


def set_experience(b, ctx):
    return {"progress": b.f32(), "level": b.varint(), "total": b.varint()}


def update_attributes(b, ctx):
    eid = b.varint()
    props = []
    for _ in range(b.varint()):
        aid = b.varint()
        val = b.f64()
        mods = [(b.string(), b.f64(), b.u8()) for _ in range(b.varint())]
        props.append((ATTRIBUTES.get(aid, aid), val, sorted(mods)))
    props.sort(key=lambda a: str(a[0]))  # order inside a packet is hash-map order on vanilla
    return {"entity": eid, "attributes": props}


def update_mob_effect(b, ctx):
    eid = b.varint()
    e = b.varint()
    return {"entity": eid, "effect": EFFECTS.get(e, e), "amplifier": b.varint(), "duration": b.varint(), "flags": b.u8()}


def remove_mob_effect(b, ctx):
    eid = b.varint()
    e = b.varint()
    return {"entity": eid, "effect": EFFECTS.get(e, e)}


def damage_event(b, ctx):
    d = {"entity": b.varint(), "source_type": b.varint(), "cause": b.varint() - 1, "direct": b.varint() - 1}
    d["source_pos"] = (b.f64(), b.f64(), b.f64()) if b.bool() else None
    return d


def hurt_animation(b, ctx):
    return {"entity": b.varint(), "yaw": b.f32()}


def entity_event(b, ctx):
    return {"entity": b.i32(), "event": b.i8()}


def animate(b, ctx):
    return {"entity": b.varint(), "action": b.u8()}


def swing_animation(b, ctx):
    return {"entity": b.varint(), "rest": b.rest().hex()}


def take_item_entity(b, ctx):
    return {"item": b.varint(), "collector": b.varint(), "amount": b.varint()}


def set_equipment(b, ctx):
    eid = b.varint()
    slots = []
    while True:
        s = b.i8()
        slots.append((s & 0x7F, _item(b)))
        if s >= 0 or b.left() == 0:
            break
    return {"entity": eid, "slots": slots}


def container_set_slot(b, ctx):
    return {"container": b.varint(), "state": b.varint(), "slot": b.i16(), "item": _item(b)}


def container_set_content(b, ctx):
    cid, state = b.varint(), b.varint()
    items = []
    for _ in range(b.varint()):
        items.append(_item(b))
        if items[-1] and "_raw" in items[-1].get("components", {}):
            break
    carried = _item(b) if b.left() else None
    return {"container": cid, "state": state, "items": items, "carried": carried}


def set_player_inventory(b, ctx):
    return {"slot": b.varint(), "item": _item(b)}


def set_held_slot(b, ctx):
    return {"slot": b.varint()}


def sound(b, ctx):
    s = _sound(b)
    return {"sound": s, "category": b.varint(), "pos": (b.i32() / 8, b.i32() / 8, b.i32() / 8), "volume": b.f32(),
            "pitch": b.f32(), "seed": b.i64()}


def sound_entity(b, ctx):
    s = _sound(b)
    return {"sound": s, "category": b.varint(), "entity": b.varint(), "volume": b.f32(), "pitch": b.f32(), "seed": b.i64()}


def level_particles(b, ctx):
    d = {"long_distance": b.bool(), "always_show": b.bool(), "pos": (b.f64(), b.f64(), b.f64()),
         "dist": (b.f32(), b.f32(), b.f32()), "speed": b.f32(), "count": b.i32()}
    d["particle"] = _particle(b)
    d["options"] = b.rest().hex()
    return d


def explode(b, ctx):
    # 26.4: no knockback in the packet (a separate `add_entity_motion` carries it); particle and sound are optional
    d = {"center": (b.f64(), b.f64(), b.f64()), "radius": b.f32(), "blocks": b.i32()}
    d["rest"] = b.rest().hex()
    return d


def add_entity_motion(b, ctx):
    return {"entity": b.varint(), "impulse": b.lpvec3()}


def level_event(b, ctx):
    return {"event": b.i32(), "pos": b.blockpos(), "data": b.i32(), "global": b.bool()}


def block_update(b, ctx):
    return {"pos": b.blockpos(), "state": b.varint()}


def section_blocks_update(b, ctx):
    v = b.i64()
    sx, sy, sz = v >> 42, v & 0xFFFFF, (v >> 20) & 0x3FFFFF
    sy = sy - (1 << 20) if sy & 0x80000 else sy
    sz = sz - (1 << 22) if sz & 0x200000 else sz
    out = []
    for _ in range(b.varint()):
        e = b.varlong()
        p = e & 0xFFF
        out.append((((sx << 4) + (p >> 8), (sy << 4) + (p & 15), (sz << 4) + ((p >> 4) & 15)), e >> 12))
    return {"blocks": out}


def block_event(b, ctx):
    return {"pos": b.blockpos(), "type": b.u8(), "data": b.u8(), "block": b.varint()}


def game_event(b, ctx):
    return {"event": b.u8(), "value": b.f32()}


def player_position(b, ctx):
    return {"teleport": b.varint(), "pos": (b.f64(), b.f64(), b.f64()), "motion": (b.f64(), b.f64(), b.f64()),
            "yaw": b.f32(), "pitch": b.f32(), "relatives": b.i32()}


def login(b, ctx):
    return {"entity": b.i32(), "rest_len": len(b.rest())}


def _plain_arg(x):
    if isinstance(x, bool):
        return x
    if isinstance(x, (int, float)):
        return str(x)
    if isinstance(x, dict) and set(x) == {""} and not isinstance(x[""], (dict, list)):
        return _plain_arg(x[""])
    return _text_args(x)


def _text_args(c):
    """Translation arguments that are numbers (vanilla `Component.translatable(key, 3, 8)`) and the same value as text
    (Pumpkin has no numeric component argument) compare equal: numbers become their decimal text."""
    if isinstance(c, dict):
        out = {}
        for k, v in c.items():
            if k == "with" and isinstance(v, list):
                v = [_plain_arg(x) for x in v]
            else:
                v = _text_args(v)
            out[k] = v
        return out
    if isinstance(c, list):
        return [_text_args(x) for x in c]
    return c


def system_chat(b, ctx):
    return {"content": _text_args(b.nbt()), "overlay": b.bool()}


def player_combat_kill(b, ctx):
    return {"player": b.varint(), "message": b.nbt()}


def disconnect(b, ctx):
    return {"reason": b.nbt()}


def projectile_power(b, ctx):
    return {"entity": b.varint(), "power": b.f64()}


def set_passengers(b, ctx):
    return {"vehicle": b.varint(), "passengers": [b.varint() for _ in range(b.varint())]}


def cooldown(b, ctx):
    return {"group": b.string(), "ticks": b.varint()}


def player_info_update(b, ctx):
    """Tab list updates (PROG-06). Entries of ADD_PLAYER/INITIALIZE_CHAT (join) are not modelled; latency is a measured
    value and is not kept."""
    mask = b.u8()
    n = b.varint()
    if mask & 3:
        return {"actions": mask, "n": n}
    ents = []
    for _ in range(n):
        e = {"uuid": b.uuid()}
        if mask & 4:
            e["gamemode"] = b.varint()
        if mask & 8:
            e["listed"] = b.bool()
        if mask & 16:
            b.varint()
        if mask & 32:
            e["display"] = b.nbt() if b.bool() else None
        if mask & 64:
            e["order"] = b.varint()
        if mask & 128:
            e["hat"] = b.bool()
        ents.append(e)
    return {"actions": mask & ~16, "entries": ents}


def waypoint(b, ctx):
    op = b.varint()
    d = {"op": op}
    d["id"] = b.uuid() if b.bool() else b.string()
    d["style"] = b.string()
    d["color"] = b.i32() if b.bool() else None
    d["rest"] = b.rest().hex()
    return d


def boss_event(b, ctx):
    b.uuid()                      # random per entity: not compared
    action = b.varint()
    d = {"action": action}
    if action == 0:
        d["style"] = b.rest().hex()[-14:]      # progress, color, overlay, flags (the name component is cosmetic)
    elif action == 2:                          # update progress
        d["progress"] = b.f32()
    elif action == 4:                          # update style
        d["color"], d["overlay"] = b.varint(), b.varint()
    elif action == 5:                          # update flags
        d["flags"] = b.u8()
    elif action == 3:
        b.rest()                               # title component: cosmetic
    return d


def command_suggestions(b, ctx):
    """id, start, length, n = suggestion count, first = the 8 alphabetically first texts (lists can be huge)."""
    d = {"id": b.varint(), "start": b.varint(), "length": b.varint()}
    n = b.varint()
    texts, tips = [], 0
    for _ in range(n):
        texts.append(b.string())
        if b.bool():
            b.nbt()
            tips += 1
    d["n"] = n
    d["first"] = sorted(texts)[:8]
    d["tooltips"] = tips
    return d


DECODERS = {f.__name__: f for f in (
    command_suggestions, entity_data, add_entity, entity_position_sync, teleport_entity, move_entity_pos, move_entity_pos_rot, move_entity_rot,
    rotate_head, set_entity_motion, remove_entities, set_health, set_experience, update_attributes, update_mob_effect,
    remove_mob_effect, damage_event, hurt_animation, entity_event, animate, swing_animation, take_item_entity, set_equipment,
    container_set_slot, container_set_content, set_player_inventory, set_held_slot, sound, sound_entity, level_particles,
    explode, add_entity_motion, level_event, block_event, block_update, section_blocks_update, game_event, player_position, login, system_chat, player_combat_kill,
    projectile_power, boss_event, waypoint, set_passengers, cooldown, disconnect, player_info_update)}
DECODERS["set_entity_data"] = DECODERS.pop("entity_data")


def block_entity_data(b, ctx):
    """BLOCK-09: the update tag of a block entity (position, type id, network NBT)."""
    return {"pos": list(b.blockpos()), "type": b.varint(), "nbt": b.nbt()}


DECODERS["block_entity_data"] = block_entity_data


import os  # noqa: E402


def map_item_data(b, ctx):
    """GAME-09: map id, scale, lock flag, decoration count and a digest of the colour patch (the patch is large)."""
    import hashlib
    d = {"map": b.varint(), "scale": b.i8(), "locked": b.bool()}
    if b.bool():
        decos = []
        for _ in range(b.varint()):
            t = b.varint()
            x, y, r = b.i8(), b.i8(), b.i8()
            decos.append((t, x, y, r, b.nbt() if b.bool() else None))
        d["decorations"] = decos
    cols = b.u8()
    if cols:
        rows, x, z = b.u8(), b.u8(), b.u8()
        n = b.varint()
        data = b.take(n)
        runs, prev, count = [], None, 0
        for v in data:  # run-length view (colour id * 4 + brightness) of the first runs: a mismatch shows where
            if v == prev:
                count += 1
            else:
                if prev is not None:
                    runs.append(f"{prev}x{count}")
                prev, count = v, 1
        if prev is not None:
            runs.append(f"{prev}x{count}")
        if os.environ.get("MAP_FULL"):       # debugging: the whole colour patch (LIVE_DUMP_EVENTS=map_item_data)
            d["data"] = bytes(data).hex()
        d["patch"] = (cols, rows, x, z, n, hashlib.md5(data).hexdigest(), " ".join(runs[:24]) + (f" ..{len(runs)} runs" if len(runs) > 24 else ""))
    return d


def _raw(b, ctx):
    """Packets compared byte for byte (their content is fixed by the command or action that causes them, no entity ids,
    no clocks): titles, action bar, tab list, scoreboard/team sync, dialogs, stop_sound, spawn position, abilities."""
    return {"hex": b.rest().hex()}


RAW_PACKETS = ("set_title_text", "set_subtitle_text", "set_titles_animation", "clear_titles", "set_action_bar_text", "stop_sound",
               "tab_list", "set_default_spawn_position", "set_player_team", "set_objective", "set_score", "set_display_objective",
               "reset_score", "show_dialog", "clear_dialog", "game_rule_values", "player_abilities", "change_difficulty",
               "disguised_chat", "set_border_center", "set_border_size", "set_border_lerp_size", "set_border_warning_delay",
               "set_border_warning_distance", "initialize_border", "delete_chat", "player_info_remove", "block_destruction",
               "player_rotation", "player_look_at", "container_set_data", "open_screen", "container_close", "recipe_book_remove",
               "recipe_book_settings", "set_cursor_item", "set_simulation_distance", "set_chunk_cache_radius", "server_links",
               "set_camera", "player_combat_enter", "player_combat_end", "block_changed_ack")
DECODERS["map_item_data"] = map_item_data
for _n in RAW_PACKETS:
    DECODERS.setdefault(_n, _raw)


def _raw(b, ctx):
    """Whole payload as hex: packets whose exact bytes are the evidence (respawn, spawn position, border, difficulty)."""
    return {"raw": b.rest().hex()}


def set_time(b, ctx):
    """Absolute game time is a per-server counter (the two servers do not tick the same number of times before a
    scenario starts): kept as `game_time` so scenarios drop it with `event_ignore=("game_time",)`; the clock states stay."""
    return {"game_time": b.i64(), "clocks": b.rest().hex()}


for _name in ("respawn", "set_default_spawn_position", "change_difficulty", "initialize_border", "set_border_center",
              "set_border_lerp_size", "set_border_size", "set_border_warning_delay", "set_border_warning_distance"):
    DECODERS[_name] = _raw
DECODERS["set_time"] = set_time


def light_update(b, ctx):
    """Only the chunk is compared (masks and nibble arrays depend on what each side already sent)."""
    d = {"chunk": (b.varint(), b.varint())}
    b.rest()
    return d


DECODERS.setdefault("light_update", light_update)


def decode(name, payload, ctx):
    f = DECODERS.get(name)
    if f is None:
        return None
    b = Buf(payload)
    try:
        d = f(b, ctx)
    except (Short, ValueError, IndexError, UnicodeDecodeError) as e:
        return {"_error": str(e), "_raw": payload.hex()[:400]}
    if b.left():
        d["_left"] = payload[b.i:].hex()[:200]
    return d
