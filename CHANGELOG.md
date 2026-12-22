# Changelog

Notable changes to this project. Versions follow [Semantic Versioning](https://semver.org).

## 0.1.0

First public release, for Linux.

### Added

- Hardware analysis: CPU, memory, GPU, disks and power mode, with a warning when a power-saving mode slows the CPU down.
- Run plans for GGUF models, with context size, threads, memory use and the reason for each choice.
- Speed estimates from speeds measured on the computer, labeled Interactive, Usable, Slow or Batch only.
- Placement of mixture-of-experts models over VRAM, RAM and disk.
- Discover: search Hugging Face, compare a plan for each quantization before downloading, and download with resume and SHA-256 checks.
- Backend manager for official llama.cpp builds, with checksum verification and speed comparison.
- Speed measurements for thread counts, backends and disks. Backend comparisons are saved and shown on each variant.
- Library with the plan and estimated speed of each model. Downloaded models can be deleted; registered files are only removed from the list.
- Chat with the loaded model.
- Local API compatible with OpenAI clients, with endpoints for hardware, plans and model loading.
- `adaptive-runtime` command line.
- Interface in English and Spanish.
- AppImage, `.deb` and `.rpm` packages.

### Known limitations

- Tested on one Linux laptop without a dedicated GPU. Windows, macOS and dedicated GPUs are not verified on real hardware.
- Estimates for models that run partly from disk are rough.
- See [docs/open-issues.md](docs/open-issues.md).
