# Pepo

Pepo is a Minecraft Java Edition server written in Rust. The goal is simple: play like vanilla, run faster, use less memory.

It started as a fork of [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin), and most of the groundwork is theirs. Pepo adds a lot of work on matching vanilla behaviour, plus a test suite that checks it against the real vanilla server.

## Status

- Works with Minecraft **26.4.1**.
- Clients on 1.21.11, 26.1, 26.2, 26.3 and 26.4 can also join. 26.4 is the same game as 26.4.1; the older ones are less tested.
- It's still young. Back up your worlds before opening them in Pepo, especially worlds from older Minecraft versions.

## Install

**Linux and macOS** – run this in a terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/hdbz1/Pepo/main/install.sh | sh
```

**Windows** – run this in PowerShell:

```powershell
irm https://raw.githubusercontent.com/hdbz1/Pepo/main/install.ps1 | iex
```

This downloads the newest release and puts the `pepo` program in `~/.local/bin` (Windows: `%LOCALAPPDATA%\Pepo`). It doesn't need admin rights and doesn't touch anything else.

There are builds for:

- Linux, x86_64 and arm64 (needs glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36 or later)
- macOS on Apple silicon
- Windows 10 and 11, 64-bit

For anything else, [build it from source](#building-from-source).

To put it somewhere else, or to pick a release:

```bash
curl -fsSL https://raw.githubusercontent.com/hdbz1/Pepo/main/install.sh | sh -s -- --dir /opt/pepo --version v0.2.9
```

On Windows, set `$env:PEPO_INSTALL_DIR` or `$env:PEPO_VERSION` before running the command.

If you'd rather not run a script, download the file for your system from the [releases page](https://github.com/hdbz1/Pepo/releases/latest), unpack it, and use the `pepo` program inside.

## Update

Run the install command again. It checks for a newer release and swaps the program if there is one. If you're already up to date it does nothing.

You can update while a server is running. The running server keeps the old version until you restart it. Your worlds and settings are not touched.

To stay up to date without thinking about it, keep a copy of the install script and let your system run that copy on a schedule. Save it once and read it:

```bash
curl -fsSL https://raw.githubusercontent.com/hdbz1/Pepo/main/install.sh -o /opt/pepo/install.sh
```

Then this line in `crontab -e` checks every night at 4:00:

```bash
0 4 * * * sh /opt/pepo/install.sh --dir /opt/pepo
```

Use the folder you installed to. The script you saved does not change by itself, and it refuses any download that does not match the release's checksum list. The new version takes effect the next time the server starts.

Pepo also tells operators when they join if a newer release is out.

### Security releases

A release that fixes a security problem is marked as one. A running server checks for these when it starts and every six hours. If one is out, it prints a `SECURITY UPDATE` line in the console and tells operators in red when they join. Update and restart soon when you see it. Ordinary releases can wait until it suits you.

## Start a server

Make a folder for your server and start Pepo inside it. Pepo keeps its settings and world in whatever folder you start it from.

```bash
mkdir ~/my-server && cd ~/my-server
pepo
```

If your terminal says `pepo` isn't found, `~/.local/bin` isn't on your `PATH`. Use the full path (`~/.local/bin/pepo`) or add that folder to your `PATH`. On Windows, start it with `& "$env:LOCALAPPDATA\Pepo\pepo.exe"`.

Connect in Minecraft to `localhost` (port 25565). Type `stop` in the console to shut down.

To remove Pepo, delete the `pepo` program and the `.pepo-version` file next to it. Your server folders stay as they are.

## Building from source

You need [Rust](https://rustup.rs) installed.

```bash
git clone https://github.com/hdbz1/Pepo.git
cd Pepo
cargo build --release
```

The program is then at `target/release/pepo`.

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
