# Adaptive AI Runtime

**Local AI that adapts to the hardware most people actually have, and tells you the truth about it.**

A free, open-source desktop app that runs AI models on your own computer. It looks at your hardware, plans how each model would run on it, and estimates how fast it will be before you download anything.

## Does it tell the truth?

On a 2015 laptop (Intel i5-6300U, 2 cores, 16 GB of RAM, no dedicated GPU):

| | Estimated | Measured |
| --- | --- | --- |
| **gpt-oss-20b** (12.1 GB) | **6.1 tok/s** | **6.09 tok/s** |

The estimate needs only the model's file header, not the 12 GB download, plus one speed measurement of another model on the same computer.

Two more things we learned by measuring instead of assuming:

- **The build matters.** The llama.cpp package from Fedora generated text about **5x slower** than the official build on this laptop (1.0 against 5.6 tok/s).
- **Bigger is not always usable.** Qwen3-30B-A3B (18.6 GB) does run on this laptop, partly from disk, but at about 0.6 tok/s. The app labels it "Slow" before you download it.

Methods and every result: [docs/benchmarks.md](docs/benchmarks.md).

## What it does

- **Hardware analysis**: CPU, memory, GPU, disks and power mode, and what they mean for running models.
- **Discover**: search Hugging Face and see a plan for every quantization of a model before downloading it. Downloads resume and are checked against their SHA-256.
- **Honest speed estimates**: based on speeds measured on your computer, with a plain label: Interactive, Usable, Slow or Batch only. Without a measurement, no number is shown.
- **Plans that explain themselves**: context size, threads and memory use, with the reason for each choice.
- **Backend manager**: installs official llama.cpp builds, verifies them, compares their speed and remembers the results.
- **Tiered placement**: splits mixture-of-experts models over VRAM, RAM and disk.
- **Chat** with the model you loaded.
- **Local API**, compatible with OpenAI clients.
- **Command line** for everything that does not need a window.

The interface is in English and Spanish.

## Screenshots

![Plan for a model, with its estimated speed and the reasons behind it](docs/screenshots/plan.png)

![Discover, with a plan for each quantization of a model](docs/screenshots/discover.png)

![Hardware overview](docs/screenshots/hardware.png)

![Chat with a running model](docs/screenshots/chat.png)

## Install

Download the file for your system from [Releases](https://github.com/francodelportdev/Adaptive-AI-Runtime/releases). Builds are for 64-bit Intel and AMD Linux.

| System | File | Install |
| --- | --- | --- |
| Debian, Ubuntu | `.deb` | `sudo apt install ./<file>.deb` |
| Fedora | `.rpm` | `sudo dnf install ./<file>.rpm` |
| Other distributions | `.AppImage` | `chmod +x <file>.AppImage`, then open it |

The `.deb` and `.rpm` packages also install the `adaptive-runtime` command. The AppImage only has the desktop app.

## Quick start

1. Open **Settings → Backends** and install the recommended backend.
2. Open **Models → Discover**, search for a model and pick a quantization. The recommended one is marked.
3. When the download ends, open the model in your library and press **Measure**. From then on, plans include speed estimates based on your computer.
4. Press **Run with this plan** and start chatting.

## Command line

```sh
adaptive-runtime hardware                     # what was detected
adaptive-runtime hf search Qwen3 4B GGUF      # find models
adaptive-runtime hf plan Qwen/Qwen3-4B-GGUF   # plan every quantization, without downloading
adaptive-runtime hf pull Qwen/Qwen3-4B-GGUF   # download the recommended one
adaptive-runtime plan model.gguf              # plan a local file
adaptive-runtime bench model.gguf             # measure its speed
adaptive-runtime bench-disk model.gguf        # measure the disk it is on
```

Results are printed as JSON, with your home folder shown as `~` and disk encryption ids hidden so you can share them; add `--show-paths` for the full values. `adaptive-runtime --help` lists every command.

## Local API

Turn it on in **Settings → Local API**, or run it without the app:

```sh
adaptive-runtime models add model.gguf
adaptive-runtime serve
```

Then point any OpenAI client to `http://127.0.0.1:8765/v1`:

```sh
curl http://127.0.0.1:8765/v1/models

curl http://127.0.0.1:8765/v1/chat/completions -H 'Content-Type: application/json' -d '{
  "model": "<id from the list above>",
  "messages": [{"role": "user", "content": "Hello!"}]
}'
```

It only listens on your computer by default. Endpoints, API keys and a Python example: [docs/api.md](docs/api.md).

## Limitations

This is a first release, and it has been tested on **one Linux laptop**.

- **Windows and macOS** are not verified, and there are no builds for them yet.
- **Dedicated GPUs** are not verified on real hardware. GPU plans, flags and estimates only have automated tests.
- **Integrated GPUs** are not used. On the test laptop, the CPU was faster.
- **Estimates are estimates.** They have been compared with real runs for a few models. Those for models that run partly from disk are rough.
- Known problems: [docs/open-issues.md](docs/open-issues.md).

If you try it on other hardware, a report of how it went, good or bad, is very useful.

## How it works

1. It reads the model's header (GGUF), locally or over the network, to get the exact size of every tensor.
2. It works out what fits in your free memory, and where: [docs/placement.md](docs/placement.md).
3. It estimates speed from the bytes each token must read and the speeds measured on your computer.
4. It runs the model with [llama.cpp](https://github.com/ggml-org/llama.cpp), using the flags from the plan.

How models are found, compared and downloaded: [docs/huggingface.md](docs/huggingface.md).

## Contributing

Bug reports, measurements on other hardware and pull requests are welcome.

You need [Rust](https://rustup.rs), [Bun](https://bun.sh) and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
bun install
bun run tauri dev                             # run the app
cargo run -p adaptive-runtime-cli -- hardware # run the command line
bun run tauri build                           # build the packages
```

Branch from `develop`. Conventions and the checks to run are in [CLAUDE.md](CLAUDE.md), and planned work in [docs/roadmap.md](docs/roadmap.md).

Found a security problem? Report it privately as described in [SECURITY.md](SECURITY.md). What the app stores and sends: [PRIVACY.md](PRIVACY.md).

## Support the project

The app is free and has no paid version. If it is useful to you:

- Star the repository, so other people can find it.
- Share your results, especially on modest hardware.
- Donate through the **Sponsor** button, when it is available on the repository page.

## License

[MIT](LICENSE)
