# Pepo

Pepo is a Minecraft Java Edition server written in Rust. The goal is simple: play like vanilla, run faster, use less memory.

It started as a fork of [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin), and most of the groundwork is theirs. Pepo adds a lot of work on matching vanilla behaviour, plus a test suite that checks it against the real vanilla server.

## Status

- Works with Minecraft **26.4**.
- Clients on 1.21.11, 26.1, 26.2 and 26.3 can also join, but those are less tested than 26.4.
- It's still young. Back up your worlds before opening them in Pepo, especially worlds from older Minecraft versions.

## Running it

The easiest way is to get a ready-made build from the [releases page](https://github.com/hdbz1/Pepo/releases/latest). There are builds for Linux (x86_64 and arm64), Windows (x86_64) and macOS (Apple silicon). Unpack it and run `pepo` (`pepo.exe` on Windows) from your server folder. macOS may block it the first time because it isn't signed; allow it under System Settings, Privacy & Security.

To build it yourself instead, you need [Rust](https://rustup.rs) installed.

```bash
git clone https://github.com/hdbz1/Pepo.git
cd Pepo
cargo build --release
```

Make a folder for your server and start it from there. Pepo puts its settings and world in whatever folder you run it from.

```bash
mkdir ~/my-server && cd ~/my-server
/path/to/Pepo/target/release/pepo
```

Connect in Minecraft to `localhost` (port 25565). Type `stop` in the console to shut down.

## Settings

On first start Pepo writes `pumpkin.toml` next to the world. Edit it and restart. Most of what people change is in the `[networking.java]` section:

- `address` – the port to listen on (default `0.0.0.0:25565`)
- `motd` – the text in the server list
- `max_players`, `view_distance`, `simulation_distance`
- `online_mode` – set to `false` for offline/LAN play

The world seed and default game mode are at the top of the file.

Ops, the whitelist and bans live in the `data/` folder.

## How it differs from vanilla

Most things behave the same. The main differences:

- Players move on their own side (the server trusts the client), like most fast servers.
- Same seed gives the same terrain and biomes, but small details like trees and ores can land in slightly different spots.
- Worlds saved by Minecraft 1.18 or newer are upgraded when you open them. Older worlds are refused with a clear message.
- RCON is there but off by default. Turn it on under `[networking.rcon]` in `pumpkin.toml` and set a password.

The full list, with the settings you can change, is in [docs/DIFFERENCES.md](docs/DIFFERENCES.md).

## Tests

`tools/parity/` runs the same scenarios on a real vanilla server and on Pepo and compares the results. See [tools/parity/README.md](tools/parity/README.md).

## License

GPL-3.0, same as Pumpkin. See [LICENSE](LICENSE).

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
