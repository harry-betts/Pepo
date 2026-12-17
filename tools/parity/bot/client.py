import os
"""Headless scripted Minecraft Java client for the parity harnesses (ENB-04, method M4).

Logs into a server in offline mode at the repo's protocol version (`assets/packets.json`), answers the protocol
housekeeping (keep-alive, ping, teleport confirm, chunk batches, known packs) and records EVERY clientbound packet:
`Bot.log` is a list of `(mark, name, decoded dict | None, raw payload hex | size for BULK packets)`; `mark` is the value of the last `Bot.mark(...)` call
(the harness marks tick boundaries). Actions: `move`, `look`, `look_at`, `attack`, `use_item`, `use_item_on`,
`interact`, `swap_hands`, `hotbar`, `sneak`, `sprint`, `jump`, `swing`, `drop`, `respawn`.

    bot = Bot("Bot0").connect("127.0.0.1", port)   # returns once the play state has the first position
    bot.look(90, 0); bot.attack(entity_id)
"""
import math
import socket
import threading
import time

import decode as D
from proto import CB_NAME, PROTOCOL, SB, Buf, Framer, W, offline_uuid

POSITION_PACKETS = ("move_player_pos", "move_player_pos_rot")


# packets logged by size only (the rest keep their raw payload, so traces can be decoded again offline)
BULK = {"level_chunk_with_light", "light_update", "chunks_biomes", "update_recipes", "update_tags", "commands",
        "update_advancements", "player_info_update", "registry_data"}


class Bot:
    def __init__(self, name):
        self.name = name
        self.uuid = offline_uuid(name)
        self.log = []
        self.markv = None
        self.ctx = {}
        self.state = "login"
        self.entity_id = None
        self.pos = None                 # (x, y, z) last server-confirmed / sent position
        self.yaw = self.pitch = 0.0
        self.on_ground = True
        self.entities = {}              # entity id -> [x, y, z]
        self.health = None
        self.lock = threading.Lock()
        self.ready = threading.Event()
        self.closed = None
        self.teleports = 0
        self.seq = 0
        self.input = 0
        self.stats_seen = 0
        self.last_ping = None

    # ------------------------------------------------------------------ connection
    def connect(self, host, port, timeout=120, intent=2):
        self.sock = socket.create_connection((host, port), timeout=timeout)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.sock.settimeout(None)
        self.f = Framer(self.sock)
        self.f.write(0, W().varint(PROTOCOL).string(host).u16(port).varint(intent).bytes())
        self.f.write(SB["login"]["hello"], W().string(self.name).uuid(self.uuid).bytes())
        self.thread = threading.Thread(target=self._run, daemon=True)
        self.thread.start()
        if not self.ready.wait(timeout):
            raise TimeoutError(f"bot {self.name}: no play-state position after {timeout}s ({self.closed})")
        if self.closed:
            raise ConnectionError(f"bot {self.name}: {self.closed}")
        return self

    def close(self):
        try:
            self.sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.sock.close()

    def send(self, name, payload=b""):
        with self.lock:
            try:
                # 26.3 kicks (invalid_player_movement) on a second position packet before client_tick_end. The reader thread's
                # teleport echo can interleave with a scripted move of the same harness tick: start a new client tick first,
                # as a real client (packets handled on its own tick thread) never sends both in one tick.
                if name in POSITION_PACKETS:
                    if getattr(self, "_pos_this_tick", False) and self.state == "play":
                        self.f.write(SB[self.state]["client_tick_end"], b"")
                    self._pos_this_tick = True
                elif name == "client_tick_end":
                    self._pos_this_tick = False
                self.f.write(SB[self.state][name], payload)
            except OSError as e:
                if os.environ.get("LIVE_LENIENT") and self.closed:
                    return  # the server dropped this bot (kick); the kick shows in the trace, keep the run going
                time.sleep(0.2)
                raise ConnectionError(f"bot {self.name}: send {name} failed ({e}); connection: {self.closed}") from e

    def suggest(self, text, tid):
        """ServerboundCommandSuggestionPacket: transaction id + command text without the leading slash."""
        w = W()
        w.varint(tid)
        w.string(text)
        self.send("command_suggestion", w.bytes())

    def mark(self, v):
        self.markv = v

    def _run(self):
        try:
            while True:
                pid, payload = self.f.read()
                self._handle(pid, payload)
        except Exception as e:  # noqa: BLE001 - recorded, the harness checks `closed`
            self.closed = repr(e)
            self.ready.set()

    def _handle(self, pid, payload):
        st = self.state
        name = CB_NAME[st].get(pid, f"#{pid}")
        if st == "login":
            if name == "login_compression":
                # 26.4: compression starts after login_acknowledged (the login_finished options byte announces it)
                self._pending_threshold = Buf(payload).varint()
            elif name == "login_finished":
                self.send("login_acknowledged")
                if payload[-1] & 2:
                    self.f.threshold = self._pending_threshold
                self.state = "config"
                self.send("client_information", W().string("en_us").u8(2).varint(0).bool(True).u8(0x7F).varint(1)
                          .bool(False).bool(True).varint(0).bytes())
            elif name == "login_disconnect":
                raise ConnectionError(f"login refused: {payload[:200]!r}")
            return
        if st == "config":
            if name == "select_known_packs":
                b = Buf(payload)
                packs = [(b.string(), b.string(), b.string()) for _ in range(b.varint())]
                w = W().varint(len(packs))
                for p in packs:
                    for s in p:
                        w.string(s)
                self.send("select_known_packs", w.bytes())
            elif name == "keep_alive":
                self.send("keep_alive", payload)
            elif name == "ping":
                self.send("pong", payload)
            elif name == "code_of_conduct":
                self.send("accept_code_of_conduct")
            elif name == "resource_pack_push":
                u = payload[:16]
                self.send("resource_pack", u + W().varint(3).bytes())
                self.send("resource_pack", u + W().varint(0).bytes())
            elif name == "finish_configuration":
                self.send("finish_configuration")
                self.state = "play"
            elif name == "disconnect":
                raise ConnectionError(f"config disconnect: {payload[:200]!r}")
            return
        # play
        if name == "ping":
            # the Pumpkin driver's delivery marker (`PumpkinDriver.settle_bots`): every packet the server sent before it
            # has been read by now; not logged (vanilla sends no play-state ping)
            self.last_ping = int.from_bytes(payload[:4], "big", signed=True)
            self.send("pong", payload)
            return
        d = D.decode(name, payload, self.ctx)
        self.log.append((self.markv, name, d, len(payload) if name in BULK else payload.hex()))
        if name == "keep_alive":
            self.send("keep_alive", payload)
        elif name == "ping":
            self.send("pong", payload)
        elif name == "login":
            self.entity_id = d["entity"]
            self.ctx.setdefault("types", {})[self.entity_id] = "player"
        elif name == "respawn":
            self.need_loaded = True
        elif name == "chunk_batch_finished":
            self.send("chunk_batch_received", W().f32(25.0).bytes())
        elif name == "player_position":
            rel = d["relatives"]
            base = self.pos or (0.0, 0.0, 0.0)
            p = [d["pos"][i] + (base[i] if rel & (1 << i) else 0.0) for i in range(3)]
            self.yaw = d["yaw"] + (self.yaw if rel & 8 else 0.0)
            self.pitch = d["pitch"] + (self.pitch if rel & 16 else 0.0)
            self.pos = tuple(p)
            # 26.3: the client echoes the accepted position and rotation
            self.send("accept_teleportation", W().varint(d["teleport"]).f64(p[0]).f64(p[1]).f64(p[2]).f32(self.yaw).f32(self.pitch).bytes())
            self._send_pos_rot()
            # 26.3 disconnects a client that sends two positions without a client_tick_end in between
            self.send("client_tick_end")
            self.teleports += 1
            if not self.ready.is_set():
                self.send("player_loaded")
                self.ready.set()
            elif getattr(self, "need_loaded", False):
                # a vanilla client reports ServerboundPlayerLoaded again once the level of a respawn / dimension change is
                # loaded (Pumpkin holds the player's actions until it arrives)
                self.need_loaded = False
                self.send("player_loaded")
        elif name == "set_health":
            self.health = d["health"]
        elif name == "award_stats":
            self.stats_seen += 1
        elif name == "add_entity":
            self.entities[d["entity"]] = list(d["pos"])
        elif name in ("entity_position_sync", "teleport_entity") and "pos" in d:
            self.entities[d["entity"]] = list(d["pos"])
        elif name in ("move_entity_pos", "move_entity_pos_rot") and d["entity"] in self.entities:
            e = self.entities[d["entity"]]
            for i in range(3):
                e[i] += d["delta"][i] / 4096.0
        elif name == "remove_entities":
            for e in d["entities"]:
                self.entities.pop(e, None)
        elif name == "start_configuration":
            self.send("configuration_acknowledged")
            self.state = "config"
        elif name == "disconnect":
            raise ConnectionError(f"disconnected: {d}")

    # ------------------------------------------------------------------ sync
    def sync_stats(self, timeout=10):
        """Round trip handled on the vanilla server thread (client command REQUEST_STATS -> award_stats): every packet
        sent before has been processed when this returns. Pumpkin may not answer; returns False on timeout."""
        n = self.stats_seen
        self.send("client_command", W().varint(1).bytes())
        end = time.time() + timeout
        while time.time() < end:
            if self.stats_seen > n:
                return True
            time.sleep(0.002)
        return False

    # ------------------------------------------------------------------ actions
    def _send_pos_rot(self):
        x, y, z = self.pos
        self.send("move_player_pos_rot", W().f64(x).f64(y).f64(z).f32(self.yaw).f32(self.pitch).u8(1 if self.on_ground else 0).bytes())

    def move(self, x=None, y=None, z=None, yaw=None, pitch=None, on_ground=True, dx=0.0, dy=0.0, dz=0.0, collide=False):
        """Set the client position (absolute, or relative via dx/dy/dz) and optionally rotation; sends move_player_pos(_rot)."""
        px, py, pz = self.pos
        self.pos = (x if x is not None else px + dx, y if y is not None else py + dy, z if z is not None else pz + dz)
        self.on_ground = on_ground
        if yaw is None and pitch is None:
            x, y, z = self.pos
            self.send("move_player_pos", W().f64(x).f64(y).f64(z).u8((1 if on_ground else 0) | (2 if collide else 0)).bytes())
        else:
            self.yaw = self.yaw if yaw is None else yaw
            self.pitch = self.pitch if pitch is None else pitch
            self._send_pos_rot()

    def look(self, yaw, pitch):
        self.yaw, self.pitch = yaw, pitch
        self.send("move_player_rot", W().f32(yaw).f32(pitch).u8(1 if self.on_ground else 0).bytes())

    def look_at(self, x, y, z, eye=1.62):
        px, py, pz = self.pos
        dx, dy, dz = x - px, y - (py + eye), z - pz
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.look(yaw, pitch)

    def look_at_entity(self, eid, height=0.9):
        """Look at an entity this bot has seen (no-op for one it has not)."""
        if eid in self.entities:
            x, y, z = self.entities[eid]
            self.look_at(x, y + height, z)

    def swing(self):
        self.send("punch")

    def attack(self, eid, swing=True):
        self.send("attack", W().varint(eid).bytes())
        if swing:
            self.swing()

    def interact(self, eid, hand=0, sneaking=False):
        """Right-click an entity (26.1+ `interact`: entity, hand, hit offset as LpVec3 (zero), sneaking)."""
        self.send("interact", W().varint(eid).varint(hand).u8(0).bool(sneaking).bytes())

    def use_item(self, hand=0):
        self.seq += 1
        self.send("use_item", W().varint(hand).varint(self.seq).f32(self.yaw).f32(self.pitch).bytes())

    def use_item_on(self, x, y, z, face=1, hand=0, cursor=(0.5, 1.0, 0.5), inside=False):
        """Right-click block (x,y,z) on `face` (0 down, 1 up, 2 north, 3 south, 4 west, 5 east)."""
        self.seq += 1
        self.send("use_item_on", W().varint(hand).blockpos(x, y, z).varint(face).f32(cursor[0]).f32(cursor[1]).f32(cursor[2])
                  .bool(inside).bool(False).varint(self.seq).bytes())

    def player_action(self, status, pos=(0, 0, 0), face=0):
        """26.4 statuses: 0 start digging, 1 change direction, 2 cancel, 3 finish, 4 drop stack, 5 drop item,
        6 release use item, 7 cancel use item, 8 swap hands, 9 spear jab."""
        self.seq += 1
        self.send("player_action", W().varint(status).blockpos(*pos).u8(face).varint(self.seq).bytes())

    def swap_hands(self):
        self.player_action(8)

    def release_use(self):
        self.player_action(6)

    def drop(self, stack=False):
        self.player_action(4 if stack else 5)

    def dig(self, x, y, z, face=1, status=0):
        self.player_action(status, (x, y, z), face)

    def hotbar(self, slot):
        self.send("set_carried_item", W().i16(slot).bytes())

    def move_vehicle(self, x, y, z, yaw=0.0, pitch=0.0, on_ground=True):
        """ServerboundMoveVehiclePacket: the bot reports the position of the (client controlled) vehicle it rides, as the vanilla client does every tick."""
        self.send("move_vehicle", W().f64(x).f64(y).f64(z).f32(yaw).f32(pitch).bool(on_ground).bytes())

    def riding_jump(self, start=True, power=100):
        """START/STOP_RIDING_JUMP player commands (the jump bar charge of a horse or camel; `power` 0-100 is sent with the stop)."""
        self.send("player_command", W().varint(self.entity_id).varint(3 if start else 4).varint(0 if start else power).bytes())

    def _input(self, bit, on):
        self.input = (self.input | bit) if on else (self.input & ~bit)
        self.send("player_input", W().u8(self.input).bytes())

    def sneak(self, on=True):
        self._input(32, on)

    def sprint(self, on=True):
        """Sprint key (player_input) plus the START/STOP_SPRINTING player command the vanilla client sends."""
        self._input(64, on)
        self.send("player_command", W().varint(self.entity_id).varint(1 if on else 2).varint(0).bytes())

    def jump_input(self, on=True):
        self._input(16, on)

    def forward_input(self, on=True):
        self._input(1, on)

    # ------------------------------------------------------------------ menus (inventory clicks, creative, pick block)
    def unlocked_display_id(self):
        """Display id of the recipe in the first `recipe_book_add` that added exactly one recipe (None if there is none): the
        scenario's `recipe give`, before items in the inventory unlock more through advancements."""
        for _, name, _d, raw in self.log:
            if name == "recipe_book_add":
                b = Buf(bytes.fromhex(raw))
                if b.varint() == 1:
                    return b.varint()
        return None

    def open_container_id(self):
        """Id of the menu the server last opened for this bot (`open_screen`) unless closed since, else 0 (inventory)."""
        floor = getattr(self, "_menu_closed_at", 0)
        for i in range(len(self.log) - 1, floor - 1, -1):
            if self.log[i][1] == "open_screen":
                raw = self.log[i][3]
                try:
                    return Buf(bytes.fromhex(raw) if isinstance(raw, str) else raw).varint()
                except Exception:
                    return 0
        return 0

    def _menu_state(self, cid):
        for _, name, d, _r in reversed(self.log):
            if name in ("container_set_content", "container_set_slot") and d and d.get("container") == cid:
                return d.get("state", 0)
        return 0

    def container_click(self, slot, button=0, mode=0, container=None):
        """`container_click` with no changed-slot hashes and an empty carried hash (the server resyncs). Modes: 0 pickup
        (button 0 left, 1 right), 1 quick move, 2 swap (button = hotbar 0-8, 40 offhand), 3 clone, 4 throw (button 0 one,
        1 stack), 5 quick craft (header = type << 2 | stage), 6 pickup all. Slot -999 = outside the window.
        `container` None = the open menu (0 = player inventory menu)."""
        cid = self.open_container_id() if container is None else container
        self.send("container_click", W().varint(cid).varint(self._menu_state(cid)).i16(slot).u8(button & 0xFF).varint(mode)
                  .varint(0).bool(False).bytes())

    def close_container(self, container=None):
        cid = self.open_container_id() if container is None else container
        self.send("container_close", W().varint(cid).bytes())
        self._menu_closed_at = len(self.log)

    def set_creative_slot(self, slot, item=None, count=1):
        """Creative inventory slot (menu numbering: 36-44 hotbar, 5-8 armor, 45 offhand; -1 = drop). item None clears."""
        w = W().i16(slot)
        if item is None or count <= 0:
            w.varint(0)
        else:
            ident = {v: k for k, v in D.ITEMS.items()}[item]
            w.varint(count).varint(ident).varint(0).varint(0)
        self.send("set_creative_mode_slot", w.bytes())

    def pick_block(self, x, y, z, include_data=False):
        self.send("pick_item_from_block", W().blockpos(x, y, z).bool(include_data).bytes())

    def jigsaw_generate(self, x, y, z, levels=1, keep_jigsaws=False):
        """The "Generate" button of the jigsaw block screen (ServerboundJigsawGeneratePacket)."""
        self.send("jigsaw_generate", W().blockpos(x, y, z).varint(levels).bool(keep_jigsaws).bytes())

    def rename_item(self, name):
        self.send("rename_item", W().string(name).bytes())

    def respawn(self):
        self.send("client_command", W().varint(0).bytes())

    def tick_end(self):
        """End of a client tick (the harness sends one per server tick, after the bot's actions). Vanilla 26.3 allows one
        position packet per client tick and resets the player's known movement when a tick had none."""
        self.send("client_tick_end")
