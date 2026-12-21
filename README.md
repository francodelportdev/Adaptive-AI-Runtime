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
cargo run -p adaptive-runtime-cli -- bench model.gguf --threads 2,4
cargo run -p adaptive-runtime-cli -- bench-disk model.gguf
cargo run -p adaptive-runtime-cli -- models add model.gguf
cargo run -p adaptive-runtime-cli -- serve
cargo run -p adaptive-runtime-cli -- hf search Qwen3 4B GGUF
cargo run -p adaptive-runtime-cli -- hf plan Qwen/Qwen3-4B-GGUF
cargo run -p adaptive-runtime-cli -- hf pull Qwen/Qwen2.5-0.5B-Instruct-GGUF --quant Q4_K_M
```

Mixture-of-experts models can be split over VRAM, RAM and disk; see [docs/placement.md](docs/placement.md).

The `hf` commands find, plan and download GGUF models from Hugging Face; see [docs/huggingface.md](docs/huggingface.md).

`serve` starts the local HTTP API (OpenAI-compatible chat plus hardware and plan endpoints); see [docs/api.md](docs/api.md).

## Build

```sh
bun run tauri build
```

See [CLAUDE.md](CLAUDE.md) for project conventions and branching strategy.
