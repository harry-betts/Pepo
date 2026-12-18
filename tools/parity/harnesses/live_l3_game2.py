"""Live L3 traces, game family 2 (vanilla 26.3 server vs Pumpkin, bot): GAME-13 dialog click-action handling.

The bot answers a dialog the way the vanilla client does: `custom_click_action` packets (identifier + optional network NBT) for
`dynamic/custom` buttons, and `chat_command` for `run_command` buttons. Vanilla only logs a custom click action (no player-visible
effect); a malformed identifier is a decode error that drops the connection. Liveness after every packet is observed through
`system_chat` of a command run afterwards."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import give  # noqa: E402

import decode as _D  # noqa: E402


def _show_dialog(b, ctx):
    """`show_dialog`: Holder<Dialog> (varint + inline NBT) decoded to values: vanilla writes compound keys in Java HashMap order (D60), which no client can see."""
    d = {"holder": b.varint(), "dialog": b.nbt()}
    left = b.rest()
    if left:
        d["_left"] = left.hex()
    return d


_D.DECODERS["show_dialog"] = _show_dialog

NAME = "live_l3_game2"
AREA = "L3 dialog click actions and types, map decorations and exploration maps (live, bot)"
SERVER_PROPS = {"broadcast-console-to-ops": "false"}
RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)


def _nbt_compound_int(key, v):
    return b"\x0a" + b"\x03" + len(key).to_bytes(2, "big") + key.encode() + v.to_bytes(4, "big", signed=True) + b"\x00"


def _nbt_string(s):
    return b"\x08" + len(s).to_bytes(2, "big") + s.encode()


def _click(ident, payload=None):
    # id + length prefixed optional network tag (a lone TAG_End = no payload)
    tag = b"\x00" if payload is None else payload
    return C.W().string(ident).varint(len(tag)).raw(tag).bytes()


def game13_click_actions(S):
    """GAME-13: a `dynamic/custom` dialog is shown to an operator bot; the bot sends `custom_click_action` with no payload, a compound
    payload, a string payload, an int payload, an empty compound, a 3000 byte string payload, ids in other namespaces, and the
    `run_command` equivalent as `chat_command` (an allowed `say`, a denied-by-syntax command, `/dialog clear`). After each phase a
    `say` shows the connection still works. Packets compared per tick: `show_dialog`, `clear_dialog`, `system_chat`."""
    S.rules(**RULES)
    S.extent = (-16, -16, 16, 16)
    bot = S.bot("Gd", 0.5, 0, 0.5)
    S.cmd("op {bot:Gd}", tick=1)
    S.cmd('dialog show {bot:Gd} {type:"minecraft:notice",title:"Hello",body:{type:"minecraft:plain_message",contents:"Body"},'
          'action:{label:"Go",action:{type:"minecraft:dynamic/custom",id:"pump:go"}}}', tick=3)
    sends = [
        ("custom_click_action", _click("pump:go")),
        ("custom_click_action", _click("pump:go", _nbt_compound_int("a", 7))),
        ("custom_click_action", _click("pump:go", _nbt_string("text"))),
        ("custom_click_action", _click("pump:go", b"\x03" + (5).to_bytes(4, "big"))),
        ("custom_click_action", _click("pump:go", b"\x0a\x00")),
        ("custom_click_action", _click("pump:go", _nbt_string("x" * 3000))),
        ("custom_click_action", _click("other:thing")),
        ("custom_click_action", _click("nonamespace")),
        ("chat_command", C.W().string("say after custom").bytes()),
        ("chat_command", C.W().string("say run_command via dialog").bytes()),
        ("chat_command", C.W().string("no_such_command_here").bytes()),
        ("chat_command", C.W().string("dialog clear @s").bytes()),
        ("custom_click_action", _click("pump:go")),   # after the dialog was cleared
        ("chat_command", C.W().string("say still alive").bytes()),
    ]
    for i, (name, data) in enumerate(sends):
        S.at(5 + i, lambda T, n=name, d=data: T.bot(bot).send(n, d))
    S.watch(bot, None, events=("system_chat", "show_dialog", "clear_dialog"),
            event_known=("chat.type.admin", "D113: Pumpkin always relays console feedback (the `/op` of the bot and every other console command of the scenario) to operators; the vanilla server runs with broadcast-console-to-ops=false"))
    S.ticks_override = 5 + len(sends) + 4


def game13_dialog_types(S):
    """GAME-13: the remaining dialog forms: an inline `dialog_list` (inline entries), an inline `server_links` dialog, the three
    built-in registry dialogs (`server_links`, `custom_options`, `quick_actions` by id), every action type of a button
    (`run_command`, `suggest_command`, `change_page`, `copy_to_clipboard`, `open_url`, `show_dialog`, `custom` with payload,
    `dynamic/run_command`) and a `show_dialog` click event inside `tellraw`. `show_dialog` bytes and `system_chat` per tick."""
    S.rules(**RULES)
    a = S.bot("Gt", 0.5, 0, 0.5)
    notice = '{type:"minecraft:notice",title:"Inner"}'
    actions = ",".join('{label:"%s",action:%s}' % (n, v) for n, v in (
        ("a", '{type:"run_command",command:"say hi"}'), ("b", '{type:"suggest_command",command:"/say "}'),
        ("c", '{type:"change_page",page:2}'), ("d", '{type:"copy_to_clipboard",value:"x"}'),
        ("e", '{type:"open_url",url:"https://example.invalid/"}'), ("f", '{type:"show_dialog",dialog:%s}' % notice),
        ("g", '{type:"custom",id:"pump:g",payload:{k:1}}'), ("h", '{type:"dynamic/run_command",template:"say $(t)"}')))
    shows = (
        '{type:"minecraft:dialog_list",title:"List",dialogs:[%s,{type:"minecraft:confirmation",title:"C",yes:{label:"Y"},no:{label:"N"}}],'
        'exit_action:{label:"Exit"},columns:1,button_width:100}' % notice,
        '{type:"minecraft:server_links",title:"Links",columns:2,button_width:90}',
        "minecraft:server_links",
        "minecraft:custom_options",
        "minecraft:quick_actions",
        '{type:"minecraft:multi_action",title:"Actions",actions:[%s]}' % actions,
    )
    for i, d in enumerate(shows):
        S.cmd("dialog show {bot:Gt} " + d, tick=3 + 3 * i)
    S.cmd('tellraw {bot:Gt} {text:"open",click_event:{action:"show_dialog",dialog:%s}}' % notice, tick=24)
    S.cmd('tellraw {bot:Gt} {text:"custom",click_event:{action:"custom",id:"pump:t",payload:"p"}}', tick=26)
    S.cmd("dialog clear {bot:Gt}", tick=28)
    S.watch(a, None, events=("show_dialog", "clear_dialog", "system_chat"))
    S.ticks_override = 32


def game09_map_decorations(S):
    """GAME-09: map decorations: a `filled_map` created by use, a named banner right-clicked with it (marker added), a second
    banner, the first clicked again (marker removed), the second banner broken (marker dropped), a map given with the
    `map_decorations` component (target_x / target_point), and the map in an item frame (frame marker). The decoration list,
    map id, scale and lock flag of every `map_item_data` packet per tick (the colour patch is compared by `game09_map_item_updates`)."""
    S.rules(**RULES)
    S.extent = (-64, -64, 64, 64)
    a = S.bot("Md", 0.5, 0, 0.5, yaw=0)
    give(S, a, "hotbar.0", "map", tick=1)
    S.at(3, lambda T: T.bot(a).use_item())
    S.cmd("setblock %d %d %d red_banner[rotation=0]{CustomName:\'Home\'}" % S.abs(2, 0, 2), tick=5)
    S.cmd("setblock %d %d %d blue_banner[rotation=8]" % S.abs(-2, 0, 2), tick=6)

    def click(T, x, z):
        T.bot(a).use_item_on(*S.abs(x, 0, z), face=1)
    S.at(10, lambda T: click(T, 2, 2))
    S.at(16, lambda T: click(T, -2, 2))
    S.at(22, lambda T: click(T, 2, 2))
    S.at(28, lambda T: click(T, 2, 2))
    S.cmd("setblock %d %d %d air" % S.abs(-2, 0, 2), tick=34)
    X, _, Z = S.abs(0, 0, 0)
    S.cmd('item replace entity {bot:Md} hotbar.1 with filled_map[map_id=0,map_decorations={a:{type:"target_x",x:%d.0,z:%d.0,rotation:0.0f},'
          'b:{type:"target_point",x:%d.0,z:%d.0,rotation:90.0f}}]' % (X + 10, Z + 10, X - 500, Z), tick=40)
    S.at(44, lambda T: T.bot(a).hotbar(1))
    S.summon("item_frame", 3.5, 0, -3.5, 'Facing:1b,Item:{id:"minecraft:filled_map",count:1,components:{"minecraft:map_id":0}},Invulnerable:1b', tick=52)
    # a packet with only a colour patch (no decorations) can come from the natural terrain the map also covers: on vanilla's
    # own world a water pixel 9 blocks east of the bot changes at tick 34 (patch x=81 z=75, 1x1), a fluid of its terrain
    # (D3: the worlds differ outside the arena); the colours themselves are compared by `game09_map_item_updates`
    # event_shift=1: on vanilla the summoned frame's first map update lands in the summon tick or the next one (two vanilla
    # runs of this scenario differ by that tick), which moves the 2-tick decoration cadence after it by one tick
    S.watch(a, None, events=("map_item_data",), event_ignore=("patch",), event_shift=1,
            event_known=('{"locked"', "D3: colour-only map packets of natural terrain changes (fluids) outside the arena"))
    S.record(a, "Inventory", mode="final")
    S.ticks_override = 66


def game09_exploration_map(S):
    """GAME-09: exploration search: `/loot give` of an inline table with `exploration_map` (buried treasure, zoom 1) finds the
    same structure on both servers: the given item's components (map decorations with the target position, map id) and the
    `map_item_data` decorations while the map is held."""
    S.rules(**RULES)
    a = S.bot("Me", 0.5, 0, 0.5, yaw=0)
    table = ('{pools:[{rolls:1,entries:[{type:"minecraft:item",name:"minecraft:map",functions:[{function:"minecraft:exploration_map",'
             'destination:"minecraft:on_treasure_maps",decoration:"minecraft:red_x",zoom:1,search_radius:50,skip_existing_chunks:false}]}]}]}')
    S.cmd("loot give {bot:Me} loot " + table, tick=3)
    S.watch(a, None, events=("map_item_data",), event_ignore=("patch",), event_shift=1)
    S.record(a, "Inventory", mode="final")
    S.ticks_override = 16


def game09_exploration_map_skip(S):
    """GAME-09 / D45: `skip_existing_chunks` (the default): each map consumes the structure start it points at (vanilla
    `StructureStart.addReference`, `references` 0 -> 1), so three maps from the same table point at three different buried
    treasures, nearest first. Compared: the map decorations of the three items."""
    S.rules(**RULES)
    a = S.bot("Me", 0.5, 0, 0.5, yaw=0)
    table = ('{pools:[{rolls:1,entries:[{type:"minecraft:item",name:"minecraft:map",functions:[{function:"minecraft:exploration_map",'
             'destination:"minecraft:on_treasure_maps",decoration:"minecraft:red_x",zoom:1,search_radius:50}]}]}]}')
    for t in (3, 6, 9):
        S.cmd("loot give {bot:Me} loot " + table, tick=t)
    S.record(a, "Inventory", mode="final")
    S.ticks_override = 20


SCENARIOS = [
    ("game09_exploration_map_skip", game09_exploration_map_skip, 22),
    ("game13_click_actions", game13_click_actions, 30),
    ("game13_dialog_types", game13_dialog_types, 34),
    ("game09_map_decorations", game09_map_decorations, 68),
    ("game09_exploration_map", game09_exploration_map, 18),
]


def run(lab, fresh=False, show=8):
    return C.L.run_corpus(lab, sys.modules[__name__], fresh, show)
