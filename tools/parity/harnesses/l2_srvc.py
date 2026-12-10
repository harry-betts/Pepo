"""L2 evidence for the server-operation rows SRVC-01..SRVC-10.

L1 (`server_ops`) compared ~157 console/MSMP/status/query/restart checks without a player. L2 needs the common path of every
row to match exactly, with every remaining difference documented. This harness is `server_ops` plus the following, run on
real vanilla 26.3 and the real `pumpkin` binary (offline mode, same seed):

PHASE A (no player, the `server_ops` script itself with extra checks spliced in; names start with `x_`):
  SRVC-06  `tick rate` get/set/invalid, `tick freeze`, `tick step 5` measured as an exact game-time delta of 5 through a
           scoreboard (tick-count based, no wall clock), `tick unfreeze`, `tick sprint stop`, tick query line shape (numbers masked)
  SRVC-10  `worldborder` set/add/center/damage/warning error paths (out of range, nothing changed), growing/shrinking over 1 s
           and the exact final size after the lerp
  SRVC-07  `forceload` out-of-range / too-many-chunks / out-of-world errors, multi-area add then query then remove
  SRVC-01/02/03/05  gamerule defaults and set/get, `difficulty` and `defaultgamemode` valid/invalid arguments, more MSMP
           server settings (read-only getters; spawn protection and idle timeout set then read), operator add with every level
  SRVC-08/09  `publish`, `debug stop`, bad-argument feedback of op/pardon/whitelist, time presets (day/noon/night/midnight)
PHASE B (a headless protocol bot, server configured with max-players 2, spawn-protection 16, default gamemode creative,
force-gamemode true, pvp false, whitelist toggled at runtime):
  SRVC-03  login refusal payloads (full server, not white-listed, banned with reason), whitelist add then join works, `/ban` of an
           online player kicks it with the exact disconnect text, `/pardon` lets it back in
  SRVC-01  default gamemode on first join, force-gamemode on relog, pvp=false hit does no damage, spawn protection denies a
           non-op block placement and allows the op (and the same block 20 blocks away is allowed)
  SRVC-05  command tree packet size for a non-op versus an op (`info_` check: printed, not compared) and op effects
  SRVC-08  "joined the game" / "left the game" / kick feedback / "lost connection" log lines, kick disconnect reason text

Row membership of every check is printed (see ROWS below); a row passes when none of its checks is an undocumented DIFF.
DOCUMENTED = server_ops.DOCUMENTED (already recorded) plus the L2-specific entries below; every entry needs a KNOWN_ISSUES.md or
DEVIATIONS.md reference. `info_*` checks are printed but never counted.

PASS MARK: 0 undocumented differences among the checks of the rows being raised; the 3 open server_ops checks (entities of
force-loaded chunks after restart, KNOWN_ISSUES 31f) keep SRVC-07 at L1 until fixed.

Run: python3 tools/parity/parity.py l2_srvc      (about 10-12 minutes; vanilla results cached by jar + harness source, --fresh reruns)
Env: PUMPKIN_BIN (default target/parity/pumpkin), L2SRVC_ONLY=<prefix,..> limits the printed checks, L2SRVC_SHOW_ALL=1 prints all,
L2SRVC_SKIP_B=1 skips the bot phase. Result: .local/parity/l2_srvc/{vanilla-*.json,pumpkin-last.json}
"""
import json
import os
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
import e2e_modes as em  # noqa: E402
from client import Bot  # noqa: E402

NAME = "l2_srvc"
AREA = "SRVC-01..10 L2: server_ops plus tick/worldborder/forceload/gamerule/MSMP depth and bot-driven login, whitelist, ban, kick, spawn protection, pvp"

SEED = so.SEED

# ----------------------------------------------------------------------------------------------- additions to the server_ops script
EXTRA_CONSOLE = [
    # SRVC-01 / SRVC-02 / SRVC-03 / SRVC-09: argument handling and gamerules (a rule name unknown to both servers answers the same error)
    ("x_gr_spawn_mobs", "gamerule spawn_mobs"), ("x_gr_max_entity_cramming", "gamerule max_entity_cramming"),
    ("x_gr_keep_inventory", "gamerule keep_inventory"), ("x_gr_random_tick_speed", "gamerule random_tick_speed"),
    ("x_gr_send_command_feedback", "gamerule send_command_feedback"), ("x_gr_pvp", "gamerule pvp"),
    ("x_gr_fall_damage", "gamerule fall_damage"), ("x_gr_show_death_messages", "gamerule show_death_messages"),
    ("x_gr_set_rts", "gamerule random_tick_speed 7"), ("x_gr_get_rts", "gamerule random_tick_speed"),
    ("x_gr_set_rts_bad", "gamerule random_tick_speed -1"), ("x_gr_unknown", "gamerule not_a_rule"),
    ("x_gr_reset_rts", "gamerule random_tick_speed 3"),
    ("x_diff_peaceful", "difficulty peaceful"), ("x_diff_bad", "difficulty nonsense"), ("x_diff_get", "difficulty"),
    ("x_diff_restore", "difficulty hard"),
    ("x_dgm_survival", "defaultgamemode survival"), ("x_dgm_spectator", "defaultgamemode spectator"),
    ("x_dgm_bad", "defaultgamemode nonsense"), ("x_dgm_restore", "defaultgamemode creative"),
    ("x_setworldspawn_high", "setworldspawn 0 1000 0"), ("x_spawnpoint_console", "spawnpoint"),
    ("x_list_again", "list"), ("x_op_noarg", "op"), ("x_pardon_noarg", "pardon"), ("x_whitelist_bad", "whitelist foo"),
    ("x_publish", "publish"), ("x_debug_stop", "debug stop"),
    ("x_time_day", "time set day"), ("x_time_day_q", "time query daytime"), ("x_time_noon", "time set noon"),
    ("x_time_noon_q", "time query daytime"), ("x_time_night", "time set night"), ("x_time_night_q", "time query daytime"),
    ("x_time_midnight", "time set midnight"), ("x_time_midnight_q", "time query daytime"), ("x_time_bad", "time set -5"),
    ("x_time_restore", "time set 1234"),
    # SRVC-06: tick command family. Game time is compared as a delta of tick counts (frozen server, `tick step`), never wall clock.
    ("x_tick_rate_get", "tick rate"), ("x_tick_rate_40", "tick rate 40"), ("x_tick_rate_get2", "tick rate"),
    ("x_tick_rate_zero", "tick rate 0"), ("x_tick_rate_huge", "tick rate 100000"), ("x_tick_rate_20", "tick rate 20"),
    ("x_tick_unfreeze_idle", "tick unfreeze"), ("x_tick_freeze", "tick freeze"), ("x_tick_freeze_again", "tick freeze"),
    ("x_tick_query_frozen", "tick query"),
    ("x_tick_sb_obj", "scoreboard objectives add x_g dummy"),
    ("x_tick_t0", "execute store result score #t0 x_g run time query gametime"),
    ("x_tick_step_zero", "tick step 0"), ("x_tick_step_5", "tick step 5"), ("sleep:1.5", "sleep:1.5"),
    ("x_tick_t1", "execute store result score #t1 x_g run time query gametime"),
    ("x_tick_sb_diff", "scoreboard players operation #t1 x_g -= #t0 x_g"), ("x_tick_delta", "scoreboard players get #t1 x_g"),
    ("x_tick_step_stop", "tick step stop"), ("x_tick_sprint_stop", "tick sprint stop"),
    ("x_tick_unfreeze", "tick unfreeze"), ("x_tick_query_running", "tick query"),
    ("x_tick_sprint_20", "tick sprint 20"), ("sleep:2.5", "sleep:2.5"),
    # SRVC-10: world border depth (the base script leaves it at size 2000, center 10 20)
    ("x_wb_same_size", "worldborder set 2000"), ("x_wb_zero", "worldborder set 0"), ("x_wb_huge", "worldborder set 60000001"),
    ("x_wb_center_bad", "worldborder center 30000001 0"), ("x_wb_add", "worldborder add 10 0"), ("x_wb_get_add", "worldborder get"),
    ("x_wb_add_neg", "worldborder add -10 0"), ("x_wb_get_add_neg", "worldborder get"),
    ("x_wb_grow", "worldborder set 2100 1"), ("sleep:2.5", "sleep:2.5"), ("x_wb_grow_get", "worldborder get"),
    ("x_wb_shrink", "worldborder set 2000 1"), ("sleep:2.5", "sleep:2.5"), ("x_wb_shrink_get", "worldborder get"),
    ("x_wb_damage_neg", "worldborder damage amount -1"), ("x_wb_damage_same", "worldborder damage amount 0.5"),
    ("x_wb_buffer_neg", "worldborder damage buffer -1"), ("x_wb_warn_neg", "worldborder warning time -1"),
    ("x_wb_warn_dist_same", "worldborder warning distance 9"),
    # SRVC-07: forceload depth
    ("x_fl_too_many", "forceload add 0 0 20000 20000"), ("x_fl_out_of_world", "forceload add 30000000 30000000"),
    ("x_fl_add_multi", "forceload add 64 64 79 79"), ("x_fl_query_multi", "forceload query"),
    ("x_fl_remove_multi", "forceload remove 64 64 79 79"), ("x_fl_query_after", "forceload query"),
]
EXTRA_MSMP = [
    ("x_msmp_operators_add_l1", "minecraft:operators/add", [[{"player": {"name": "Dave"}, "permissionLevel": 1, "bypassesPlayerLimit": False}]]),
    ("x_msmp_operators_add_l4", "minecraft:operators/add", [[{"player": {"name": "Erin"}, "permissionLevel": 4, "bypassesPlayerLimit": True}]]),
    ("x_msmp_operators_list", "minecraft:operators", None),
    ("x_msmp_operators_clear", "minecraft:operators/clear", None),
    ("x_msmp_gamerules", "minecraft:gamerules", None),
    ("x_msmp_autosave", "minecraft:serversettings/autosave", None),
    ("x_msmp_enforce_allowlist", "minecraft:serversettings/enforce_allowlist", None),
    ("x_msmp_pause_when_empty", "minecraft:serversettings/pause_when_empty_seconds", None),
    ("x_msmp_idle_timeout", "minecraft:serversettings/player_idle_timeout", None),
    ("x_msmp_idle_timeout_set", "minecraft:serversettings/player_idle_timeout/set", [7]),
    ("x_msmp_idle_timeout_get", "minecraft:serversettings/player_idle_timeout", None),
    ("x_msmp_idle_timeout_reset", "minecraft:serversettings/player_idle_timeout/set", [0]),
    ("x_msmp_allow_flight", "minecraft:serversettings/allow_flight", None),
    ("x_msmp_force_game_mode", "minecraft:serversettings/force_game_mode", None),
    ("x_msmp_simulation_distance", "minecraft:serversettings/simulation_distance", None),
    ("x_msmp_accept_transfers", "minecraft:serversettings/accept_transfers", None),
    ("x_msmp_spawn_protection_set", "minecraft:serversettings/spawn_protection_radius/set", [5]),
    ("x_msmp_spawn_protection_get", "minecraft:serversettings/spawn_protection_radius", None),
    ("x_msmp_spawn_protection_reset", "minecraft:serversettings/spawn_protection_radius/set", [0]),
    ("x_msmp_hide_online_players", "minecraft:serversettings/hide_online_players", None),
    ("x_msmp_entity_broadcast_range", "minecraft:serversettings/entity_broadcast_range", None),
    ("x_msmp_operator_user_permission_level", "minecraft:serversettings/operator_user_permission_level", None),
]

# Row membership of a check name (a check can belong to several rows). First element: prefix list.
ROWS = {
    "SRVC-01": ("cmd_difficulty", "cmd_defaultgamemode", "re_difficulty", "re_defaultgamemode", "msmp_difficulty", "msmp_game_mode",
                "msmp_spawn_protection", "x_gr_", "x_diff_", "x_dgm_", "x_msmp_spawn", "x_msmp_force", "x_msmp_allow_flight",
                "x_msmp_idle", "b_gamemode", "b_force", "b_pvp", "b_spawn"),
    "SRVC-02": ("cmd_seed", "re_seed", "msmp_view_distance", "x_msmp_simulation", "x_msmp_entity", "level_dat_keys"),
    "SRVC-03": ("cmd_whitelist", "re_whitelist", "msmp_allowlist", "msmp_max_players", "msmp_use_allowlist", "status_players", "cmd_list",
                "x_list", "x_whitelist", "x_msmp_enforce", "x_msmp_accept", "file_whitelist", "b_login", "b_full", "b_whitelist", "b_ban"),
    "SRVC-04": ("status_", "query_", "legacy_ping", "msmp_motd", "msmp_server_status", "msmp_handshake", "msmp_bad_secret", "boot_done",
                "stop_exit_code", "restart_done", "x_msmp_pause", "x_msmp_autosave", "x_msmp_hide"),
    "SRVC-05": ("cmd_op", "cmd_deop", "cmd_ban", "cmd_pardon", "file_", "msmp_operators", "msmp_bans", "msmp_ip_bans", "re_banlist",
                "x_msmp_operator", "x_op_", "x_pardon", "b_op", "b_ban", "b_commands"),
    "SRVC-06": ("x_tick_", "cmd_ticks_", "re_ticks_", "cmd_time", "cmd_gamerule_advance", "re_time", "re_gamerule_advance", "x_time_"),
    "SRVC-07": ("cmd_forceload", "re_forceload", "re_entity", "x_fl_"),
    "SRVC-08": ("cmd_kick", "cmd_whitelist_on", "cmd_whitelist_off", "x_publish", "msmp_system_message", "status_description", "b_join",
                "b_leave", "b_kick", "b_lost"),
    "SRVC-09": ("cmd_", "x_debug", "x_publish", "x_gr_", "x_diff_", "x_dgm_", "x_setworldspawn", "x_spawnpoint", "re_"),
    "SRVC-10": ("cmd_worldborder", "re_worldborder", "x_wb_"),
}

LOG_TEXT = ("D31: console log wording of connection events differs (vanilla `X lost connection: <reason>` / `System chat: ` prefix on "
            "broadcast system messages / `handleDisconnection() called twice` noise; Pumpkin `Closing connection for <id>: <reason>`); "
            "the player-visible disconnect and chat texts are compared separately and identical (DEVIATIONS.md `Console log wording`)")
L2_DOCUMENTED = {
    "x_setworldspawn_high": "D133: same as cmd_setworldspawn: console text of keys renamed by lang/deprecated.json (KNOWN_ISSUES #31 a)",
    "x_msmp_accept_transfers": "D29: Pumpkin defaults `accepts_transfers` to true, vanilla `accept-transfers=false` (DEVIATIONS.md `accept-transfers default`)",
    "x_msmp_pause_when_empty": "D30: the vanilla harness server runs with `pause-when-empty-seconds=-1` (test config so it keeps ticking); "
                               "vanilla's own default is 60, the value Pumpkin reports (DEVIATIONS.md `pause-when-empty`)",
    **{k: so.NAME_CASE for k in ("x_msmp_operators_add_l1", "x_msmp_operators_add_l4", "x_msmp_operators_list")},
    **{k: LOG_TEXT for k in ("b_join_line_zed", "b_leave_line_zed", "b_kick_feedback", "b_ban_feedback", "b_pardon_feedback")},
}
MASKED = ("x_tick_query", "x_tick_sprint", "x_tick_t0", "x_tick_t1")  # absolute game time depends on boot time; the delta is compared (x_tick_delta)


def rows_of(name):
    return [r for r, pre in ROWS.items() if any(name.startswith(p) for p in pre)]


# ----------------------------------------------------------------------------------------------- patching server_ops
_orig_console_script = so.console_script
_orig_msmp_script = so.msmp_script
_orig_console = so.console
_orig_normalise = so.normalise


def console_script():
    base = _orig_console_script()
    i = next(k for k, (n, _) in enumerate(base) if n == "cmd_ticks_freeze")
    return base[:i] + EXTRA_CONSOLE + base[i:]


def msmp_script():
    return _orig_msmp_script() + EXTRA_MSMP


def console(srv, cmd, settle=0.6):
    if cmd.startswith("sleep:"):
        time.sleep(float(cmd[6:]))
        return []
    return _orig_console(srv, cmd, settle)


def normalise(name, v):
    v = _orig_normalise(name, v)
    if isinstance(v, list) and v and all(isinstance(x, str) for x in v):
        # vanilla logs an authlib `Failed to connect` stack trace after some commands (no Mojang API in the harness): noise
        v = [x for x in v if not re.match(r"Failed to connect|com\.mojang\.|Caused by|\s*at |\.\.\. \d+ more|java\.", x)]
    if name == "x_msmp_gamerules" and isinstance(v, list):
        return sorted(v, key=lambda r: r["key"])  # vanilla order is its registry hash order
    if name.startswith(MASKED) and isinstance(v, list):
        return [re.sub(r"\d+(?:[.,]\d+)?", "#", x) for x in v]
    return v


class _PumpkinOps:
    """`server_ops._PumpkinOps` with the settings passed through `perf.Server(extra_cfg=...)` (its own `_patch_config` wrapper predates that argument)."""

    def __new__(cls, workdir, game_port, query_port, msmp_port):
        import perf
        want = {("networking.java", "motd"): json.dumps(so.MOTD), ("networking.java", "max_players"): str(so.MAX_PLAYERS),
                ("networking.query", "enabled"): "true", ("networking.query", "address"): f'"127.0.0.1:{query_port}"',
                ("networking.management", "enabled"): "true", ("networking.management", "address"): f'"127.0.0.1:{msmp_port}"',
                ("networking.management", "secret"): f'"{so.SECRET}"', ("", "use_favicon"): "false", ("", "default_difficulty"): '"Normal"'}
        return perf.Server("pumpkin", workdir, seed=SEED, port=game_port, extra_cfg=want)


def install():
    so._PumpkinOps = _PumpkinOps
    so.console_script, so.msmp_script, so.console, so.normalise = console_script, msmp_script, console, normalise


# ----------------------------------------------------------------------------------------------- phase B: bot-driven checks
def _edit_toml(path, want, optional=()):
    out, sec, seen = [], "", set()
    for line in path.read_text().splitlines():
        m = re.match(r"\[(.+)\]", line)
        if m:
            sec = m.group(1)
        k = re.match(r"(\w+)\s*=", line)
        if k and (sec, k.group(1)) in want:
            line = f"{k.group(1)} = {want[(sec, k.group(1))]}"
            seen.add((sec, k.group(1)))
        out.append(line)
    missing = set(want) - seen - set(optional)
    if missing:
        raise SystemExit(f"pumpkin.toml keys not found: {missing}")
    path.write_text("\n".join(out) + "\n")
    return set(want) - seen


def start_b(perf, lab, kind, workdir):
    jvm = ["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API]
    props = {"max-players": "2", "spawn-protection": "16", "force-gamemode": "true", "pvp": "false", "difficulty": "normal",
             "online-mode": "false", "white-list": "false", "enforce-whitelist": "false", "enforce-secure-profile": "false"}
    if kind == "vanilla":
        s = perf.Server("vanilla", workdir, seed=SEED, jvm=jvm, vd=4, sd=3, props=props, gamemode="creative")
    else:
        want = {("", "spawn_protection"): "16", ("networking.java", "max_players"): "2", ("", "force_gamemode"): "true",
                ("", "default_difficulty"): '"Normal"', ("pvp", "enabled"): "false"}
        s = perf.Server("pumpkin", workdir, seed=SEED, gamemode="creative", vd=4, sd=3, extra_cfg=want)
    s.ready(300)
    return s


def refused(s, name):
    """Try to join as `name`; returns the refusal text (raw login disconnect payload) or 'joined'."""
    try:
        b = Bot(name).connect("127.0.0.1", s.port, timeout=30)
    except ConnectionError as e:
        return re.sub(r"\s+", " ", str(e))
    except Exception as e:  # noqa: BLE001
        return f"<{type(e).__name__}: {e}>"
    return b


def run_phase_b(lab, kind, workdir):
    import perf
    res = {}
    s = start_b(perf, lab, kind, workdir)

    def cons(cmd, settle=0.5):
        return " | ".join(so.console(s, cmd, settle))

    def get(who, path):
        return cons(f"data get entity {who} {path}")

    def grab(wait=1.0):
        out, end = [], time.time() + wait
        while time.time() < end:
            try:
                line = s.q.get(timeout=0.15)
            except Exception:  # noqa: BLE001
                continue
            t = so.clean(line).rstrip()
            if t and not so.IGNORE.search(t):
                out.append(t)
        return out

    bots = []
    try:
        for c in ("gamerule spawn_mobs false", "gamerule send_command_feedback false", "time set 6000", "gamerule advance_time false"):
            s.cmd(c)
        time.sleep(0.5)
        s.drain()
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.5)
        lines = grab(1.0)
        res["b_join_line_zed"] = [re.sub(r"\[.*", "", l) for l in lines if "joined the game" in l]
        res["b_gamemode_default_first_join"] = get("Zed", "playerGameType")
        res["info_commands_packet_len_non_op"] = next((e[3] for e in zed.log if e[1] == "commands"), None)
        yan = Bot("Yan").connect("127.0.0.1", s.port, timeout=60)
        bots.append(yan)
        time.sleep(1.0)
        r = refused(s, "Xan")
        if isinstance(r, str):
            res["b_full_server_refusal"] = r
        else:
            res["b_full_server_refusal"] = "joined"
            r.close()
        # platform and spawn protection
        s.cmd("forceload add -32 -32 32 32")
        time.sleep(2)
        s.cmd("fill -30 100 -30 30 106 30 air")
        s.cmd("fill -30 99 -30 30 99 30 stone")
        s.cmd("setworldspawn 0 100 0")
        s.cmd("gamemode survival Zed")
        s.cmd("gamemode survival Yan")
        s.cmd("tp Zed 0.5 100 0.5")
        s.cmd("tp Yan 2.5 100 0.5")
        s.cmd("give Zed minecraft:oak_planks 16")
        time.sleep(1.5)
        zed.hotbar(0)
        zed.look_at(3.5, 99.5, 0.5)
        zed.use_item_on(3, 99, 0, face=1)
        time.sleep(0.8)
        res["b_spawn_protection_non_op_denied"] = em.test(s, "if block 3 100 0 minecraft:oak_planks") is False
        s.cmd("op Zed")
        time.sleep(1.0)
        res["info_commands_packet_len_op"] = [e[3] for e in zed.log if e[1] == "commands"][-1] if any(e[1] == "commands" for e in zed.log) else None
        res["b_op_commands_packets_after_op"] = sum(1 for e in zed.log if e[1] == "commands")
        zed.use_item_on(3, 99, 0, face=1)
        time.sleep(0.8)
        res["b_spawn_protection_op_allowed"] = em.test(s, "if block 3 100 0 minecraft:oak_planks")
        s.cmd("deop Zed")
        time.sleep(0.8)
        s.cmd("tp Zed 25.5 100 0.5")
        time.sleep(0.8)
        zed.use_item_on(25, 99, 3, face=1)
        time.sleep(0.8)
        res["b_spawn_protection_outside_radius_placed"] = em.test(s, "if block 25 100 3 minecraft:oak_planks")
        # pvp=false: a full-cooldown fist hit does nothing
        s.cmd("tp Zed 0.5 100 10.5")
        s.cmd("tp Yan 2.5 100 10.5")
        time.sleep(3.0)
        eid = next((e for e, p in zed.entities.items() if abs(p[0] - 2.5) < 1.5 and abs(p[2] - 10.5) < 1.5), None)
        res["b_pvp_target_visible"] = eid is not None
        if eid is not None:
            zed.look_at_entity(eid)
            zed.attack(eid)
            time.sleep(1.0)
        res["b_pvp_off_health_after_hit"] = get("Yan", "Health")
        # kick: exact feedback, disconnect text, log lines
        s.drain()
        res["b_kick_feedback"] = cons("kick Yan Bye_now")
        time.sleep(1.5)
        res["b_kick_disconnect_text"] = re.sub(r"\s+", " ", str(yan.closed))
        res["b_kick_log"] = sorted(re.sub(r"\[/?[0-9.:]+\]", "", l) for l in grab(0.8) if "lost connection" in l or "left the game" in l)
        bots.remove(yan)
        # whitelist enforcement
        s.cmd("whitelist on")
        time.sleep(0.5)
        res["b_whitelist_refusal_text"] = refused(s, "Yan")
        s.cmd("whitelist add Yan")
        time.sleep(0.8)
        r = refused(s, "Yan")
        res["b_whitelist_listed_joins"] = not isinstance(r, str)
        if not isinstance(r, str):
            bots.append(r)
            yan = r
            time.sleep(1.0)
            # ban of an online player: kicked with the ban text, refused on rejoin, allowed after pardon
            res["b_ban_feedback"] = cons("ban Yan Cheating")
            time.sleep(1.5)
            res["b_ban_kick_text"] = re.sub(r"\s+", " ", str(yan.closed))
            bots.remove(yan)
            res["b_ban_login_refusal"] = refused(s, "Yan")
            res["b_pardon_feedback"] = cons("pardon Yan")
        s.cmd("whitelist off")
        time.sleep(0.6)
        r = refused(s, "Yan")
        res["b_after_pardon_joins"] = not isinstance(r, str)
        if not isinstance(r, str):
            bots.append(r)
        # force-gamemode on relog
        s.cmd("gamemode survival Zed")
        time.sleep(0.5)
        res["b_gamemode_before_relog"] = get("Zed", "playerGameType")
        s.drain()
        try:
            zed.close()
        except Exception:  # noqa: BLE001
            pass
        bots.remove(zed)
        time.sleep(1.5)
        res["b_leave_line_zed"] = [re.sub(r"\[.*", "", l) for l in grab(0.8) if "left the game" in l]
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.5)
        res["b_force_gamemode_after_relog"] = get("Zed", "playerGameType")
    finally:
        for b in bots:
            try:
                b.close()
            except Exception:  # noqa: BLE001
                pass
        try:
            s.stop()
        except Exception:  # noqa: BLE001
            pass
    return res


# ----------------------------------------------------------------------------------------------- driver
def run(lab, fresh, show):
    import perf
    install()
    out = lab.LOCAL / "l2_srvc"
    out.mkdir(parents=True, exist_ok=True)
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    skip_b = bool(os.environ.get("L2SRVC_SKIP_B"))
    key = lab.sha(lab.jar_id(), Path(so.__file__).read_text(), Path(perf.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        c = json.loads(cache.read_text())
        v, protocol = c["a"], c["protocol"]
        vb = c.get("b", {})
    else:
        v, protocol = so.run_side(lab, "vanilla", out / "vanilla-a", None)
        vb = {} if skip_b else run_phase_b(lab, "vanilla", out / "vanilla-b")
        cache.write_text(json.dumps({"a": v, "protocol": protocol, "b": vb}, indent=1, sort_keys=True, default=str))
    p, _ = so.run_side(lab, "pumpkin", out / "pumpkin-a", protocol)
    pb = {}
    if not skip_b:
        try:
            pb = run_phase_b(lab, "pumpkin", out / "pumpkin-b")
        except BaseException as e:  # noqa: BLE001
            pb = {"b_failure": f"{type(e).__name__}: {e}"}
    (out / "pumpkin-last.json").write_text(json.dumps({"a": p, "b": pb}, indent=1, sort_keys=True, default=str))
    v = {**{k: x for k, x in v.items() if not k.startswith("_")}, **vb}
    p = {**{k: x for k, x in p.items() if not k.startswith("_")}, **pb}
    keys = sorted(k for k in set(v) | set(p) if not k.startswith("sleep:"))
    only = [x for x in os.environ.get("L2SRVC_ONLY", "").split(",") if x]
    documented_map = {**so.DOCUMENTED, **L2_DOCUMENTED}
    per_row = {r: {"same": 0, "doc": 0, "diff": 0} for r in ROWS}
    bad, documented, info = [], [], []
    for k in keys:
        a, b = normalise(k, v.get(k, "<absent>")), normalise(k, p.get(k, "<absent>"))
        if k.startswith("info_"):
            info.append((k, a, b))
            continue
        kind = "same" if a == b else ("doc" if k in documented_map else "diff")
        (documented if kind == "doc" else bad if kind == "diff" else []).append(k)
        for r in rows_of(k):
            per_row[r][kind] += 1
        show_it = os.environ.get("L2SRVC_SHOW_ALL") or (a != b and (not only or any(k.startswith(o) for o in only)))
        if show_it:
            mark = "==" if a == b else ("~=" if kind == "doc" else "!=")
            print(f"  {mark} {k}\n      vanilla: {json.dumps(a, default=str)[:400]}\n      pumpkin: {json.dumps(p.get(k, '<absent>') if a == b else b, default=str)[:400]}")
    for k, a, b in info:
        print(f"  info {k}: vanilla={a} pumpkin={b}")
    for r, s in per_row.items():
        print(f"[l2_srvc] {r}: {s['same']} same, {s['doc']} documented, {s['diff']} DIFF")
    same = len([k for k in keys if not k.startswith("info_")]) - len(bad) - len(documented)
    print(f"[l2_srvc] {same}/{len(keys) - len(info)} checks identical, {len(documented)} documented ({', '.join(documented)}), "
          f"{len(bad)} undocumented: {', '.join(bad)}")
    if "b_failure" in p:
        print(f"  FAILURE phase B on Pumpkin: {p['b_failure']}")
    return {"cases": len(keys) - len(info), "mismatches": len(bad)}
