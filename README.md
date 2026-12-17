# Adaptive AI Runtime

Open-source desktop app that runs AI models locally and adapts them to your hardware.

Built with Tauri 2 (Rust), React, TypeScript and Tailwind CSS.

## Development

```sh
bun install
bun run tauri dev
```

## Command line

The runtime core also works without the desktop app:

```sh
cargo run -p adaptive-runtime-cli -- hardware
cargo run -p adaptive-runtime-cli -- plan model.gguf --context 8192
```

## Build

```sh
bun run tauri build
```

See [CLAUDE.md](CLAUDE.md) for project conventions and branching strategy.
