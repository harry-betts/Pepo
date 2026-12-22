# Contributing

Bug reports, ideas and pull requests are all welcome.

## Reporting a bug

Open an issue and say:

- what you did
- what you expected (what vanilla does)
- what happened instead
- your Minecraft version and your Pepo version (`pepo --version`, or `/pumpkin` in game)

Logs or a small world that shows the problem help a lot.

## Making a change

1. Fork the repo and make a branch.
2. Make your change.
3. Check it:
   ```bash
   cargo fmt --all
   cargo clippy --workspace --all-targets --all-features
   cargo test --workspace
   ```
   These are the same checks that run on every pull request. Lint warnings count as errors there.
4. Start the server, join with a real client and try the thing you changed.
5. Open a pull request. Say what you changed and how you tested it. For anything you can see in game, add a screenshot or short clip.

## How things should behave

Vanilla is the reference. If Pepo does something different from the official server, that's a bug unless there's a good reason (usually speed or memory).

The best way to check vanilla's behaviour is to read the vanilla server code. Download the server jar for the version from Mojang and decompile it with a tool like [Vineflower](https://github.com/Vineflower/vineflower). Don't commit any of it.

Game data like blocks, items and recipes comes from `assets/` and is turned into Rust code by `tools/pumpkin-codegen`. Don't edit files in `crates/pumpkin-data/src/generated/` by hand. Run this instead:

```bash
cargo run -p pumpkin-codegen
```

## Code style

- Keep changes small and focused. One fix or feature per pull request.
- Match the code around you.
- No `unwrap()` or `panic!` in server code. Handle the error, or log it with `tracing`.
- Game logic runs inside the tick. Don't block it with disk or network work.
- Commit messages: a short summary line, like `fix(entity): zombies burn in daylight again`.

## Where things live

- `crates/pumpkin` – the program you run
- `crates/pumpkin-core` – the server: blocks, items, entities, commands, networking
- `crates/pumpkin-world` – chunks, world generation, lighting, saving
- `crates/pumpkin-protocol` – packets
- `crates/pumpkin-data` – generated game data
- `tools/parity` – tests against vanilla
- `install.sh`, `install.ps1` – the installers; `.github/workflows/install-test.yml` runs them on every system

## Making a release

Set the version in `Cargo.toml`, then push a tag with the same number, like `v0.2.3`. GitHub builds the downloads, publishes the release and runs the installers against it. The tag and the `Cargo.toml` version have to match, because the server compares them to tell operators about updates.
