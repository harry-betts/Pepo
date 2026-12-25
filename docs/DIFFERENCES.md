# How Pepo differs from vanilla Minecraft

This page is for people who run a Pepo server or play on one. It lists what you can notice. Pepo targets Minecraft Java Edition 26.4.1 and also lets some older clients, back to 1.21.11, join.

## What matches vanilla

Game rules, crafting, mob stats, damage, hunger, redstone, fluids, commands, advancements, data packs, structures, terrain shape and biomes follow vanilla 26.4.1. They are checked against a real vanilla server, block by block and packet by packet. The differences below are the exceptions.

## Where Pepo is deliberately different

* **Player movement is trusted from the client.** The server does not re-run player physics. The "moved too quickly" check is off, so a modified client can move faster than vanilla would allow. Use an anti-cheat plugin if that matters to you.
* **Random behaviour is not the same dice.** Where a mob wanders, when it jumps, which loot drops, crop growth and similar draws follow vanilla's rules and odds, but a given moment will not match a vanilla server. Over time the results are the same.
* **World generation is repeatable but not identical in small details.** The same seed always gives the same world, on any machine, in any order you explore it. Terrain, biomes, caves and where structures stand match vanilla. The exact spot of some trees, ore veins and nether fungi, and a block or two of a few structures, can differ, because vanilla itself varies from run to run here.
* **Old worlds.** Worlds from Minecraft 1.18 and later are upgraded when the server first opens them, and the old level data is kept as a backup. Worlds from before 1.18 are refused, and so are worlds from a newer version. Open an older world once in vanilla with `--forceUpgrade` first.
* **Chunks around force-loaded areas.** Like vanilla, `/forceload` also keeps the two rings of chunks around the area. In the first ring Pepo runs hoppers, furnaces and other machines, as vanilla does, but crops and other random growth only advance in the chunks you forced. You can turn the extra chunks off (see below).
* **Chunks unload a little late.** A chunk can stay in memory for up to about 5 seconds after the last player leaves it.
* **Timing can differ by one tick.** Some effects land one tick (a twentieth of a second) earlier or later than in vanilla, for example item pickup delay, a chest lid opening, a toast after `/give`, or two things changing in the same tick. Results and totals are the same.
* **Light can lag by a tick.** After a block change, light updates at the start of the next tick, not the same instant.
* **Large explosions.** A big block of TNT going off at once can destroy a slightly different set of blocks than vanilla. Vanilla is chaotic here too.
* **The `/test` GameTest sub-commands, `/jfr` and `/perf` do not exist.** `/test run` and `/test stop` do. Pepo also adds `/tps`, `/plugins` and a few others.
* **Chat is unsigned by default.** Players do not see the "Not Secure" marker and chat cannot be reported. Turn on signed chat if you want vanilla's behaviour (it needs online mode).
* **Telemetry is off.** Nothing is sent unless you switch it on. Pepo does check GitHub once when it starts to see if there is a newer release, and tells operators who join. Set `enabled = false` under `[update_checker]` to stop that.
* **Log lines use their own wording**, and IP addresses in the log are hidden by default.
* **Spam protection is stricter.** A player who sends more than about 500 packets a second is kicked, and a player who is not an operator is kicked for sending about ten commands within a few ticks.
* **Mounts are simulated by the server.** Pigs, striders and happy ghasts ridden by a player move by server physics. A normal client sees no difference.
* **Some details of rare mobs and items are simplified.** A pig, goat or warden may start moving a tick or a few ticks earlier or later than in vanilla, a dying mob loses its potion effects a little earlier than in vanilla, and an instant effect given with a long duration is applied once.
* **Some `server.properties` options have no setting.** For example `region-file-compression`, `sync-chunk-writes`, `rate-limit` and `max-world-size`. Pepo uses vanilla's default values for them.
* **Offline-mode UUIDs follow vanilla's rule** since November 2026. Offline players in a world that was last run on Pepo get new UUIDs, so their player data and op or whitelist entries need to be moved.
* **Extra features:** BungeeCord, Velocity and HAProxy forwarding, a plugin system, and Bedrock support (still in development).

## Settings you might want

Everything is in `pepo.toml`, which Pepo writes into the server folder the first time it starts.

* **RCON:** section `[networking.rcon]`, off by default. Set `enabled = true`.
* **`world.decoration_passes`:** `1` by default. `2` makes trees, ores and fungi land closer to vanilla's layout, at the cost of about 50% more world generation CPU and 55% more RAM.
* **`world.forceload_ring`:** `true` by default. `false` loads only the chunks you forced, which saves memory.
* **`allow_flight`:** `false` by default, as in vanilla. Flying players are kicked after about four seconds in the air.
* **`networking.java.max_players`:** `20` by default. `0` removes the limit.
* **`networking.java.hide_online_players`:** hides the player count and names in the server list.
* **`allow_chat_reports`:** `false` by default. Set `true` for signed chat (needs `online_mode = true`).
* **`pause_when_empty_seconds`:** the server stops ticking after this many seconds with nobody online. `0` or less never pauses.
* **`scrub_ips`:** `true` by default. Set `false` to show full addresses in the log.
* **`[telemetry]` `enabled`:** `false` by default.

## Upgrading from 0.2.9

The project is now named Pepo throughout, not only in the program.

* **Config:** new servers write `pepo.toml`. An existing `pumpkin.toml` is still read and left as it is.
* **Command:** `/pumpkin` is now `/pepo`, and its permission is `pumpkin:command.pepo`.
* **Plugins:** WebAssembly plugins and the plugin API keep their `pumpkin` names and work unchanged. A native plugin that depends on server crates needs `package = "pepo-..."` for those in its `Cargo.toml`.

## Upgrading from 0.2.8 or earlier

Some things are stricter than before. If your server stops at start or a player cannot join after updating, look here.

* **Config:** a `pepo.toml` that cannot be read, or has a value of the wrong type, stops the start instead of falling back to defaults.
* **BungeeCord:** needs a `secret` (BungeeGuard) or a `trusted_proxies` list. The HAProxy protocol is only accepted from `trusted_proxies` (the local machine by default).
* **Linked folders:** a world that contains symbolic links is refused unless the link targets are listed in `allowed_symlinks.txt` in the server folder.
* **Damaged data:** chunks that cannot be read are moved to a `corrupted` folder. A player whose data cannot be read, with no backup, cannot join until the file is fixed or removed.
* **Names:** Java player names must be plain ASCII.
* **Plugins:** native plugins are off unless you set `allow_native = true` under `[plugins]`. Each plugin call is limited to `max_call_time_ms` (10 seconds), and plugins ask for `server.*` permissions for server-wide actions. Native plugins must be rebuilt for plugin API 7.
* **Bedrock:** LAN discovery is off. Turn on `lan_discovery` under `[networking.bedrock.nethernet]` if you want your server listed on the local network.
* **Connection limits:** new limits on unfinished logins and connection rate per address, under `[networking.java.connection_limiter]`.
* **Management server:** starts only with a 40-character secret of letters and digits.

## Reporting a difference

If you find something that behaves differently from vanilla and is not on this page, please tell us: [Pepo issue tracker](https://github.com/hdbz1/Pepo/issues). Say what you did, what vanilla does, and what Pepo did. A world seed and a version number help.
