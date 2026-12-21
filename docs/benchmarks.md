# Benchmarks

Measurements from real machines. Every number here was measured; nothing is estimated unless it says so.

Each section gives its measurement date where it is known. Add the date, llama.cpp build, threads and context to every new entry.

## Hardware

| Machine | CPU | RAM | GPU | System | Status |
| --- | --- | --- | --- | --- | --- |
| Dev laptop | Intel i5-6300U (2 cores / 4 threads, AVX2, FMA, no AVX-512) | 16 GB DDR4-2133, dual channel (8 GB single channel before the upgrade) | Intel HD 520 (integrated) | Fedora Linux, SSD with LUKS + btrfs, tuned profile `throughput-performance` | Measured |
| Windows PC | Ryzen 5 4500 | 16 GB | GTX 1660 Super, 6 GB | Windows | Not tested yet |

All results below are from the dev laptop with Qwen3-4B-Instruct-2507 Q4_K_M (2.5 GB), on the CPU unless noted.
`pp64` is processing a 64-token prompt; `tg32` is generating 32 tokens.

## Backend build

Measured on 2026-12-06.

| Backend | pp64 (tok/s) | tg32 (tok/s) |
| --- | --- | --- |
| Fedora's packaged llama-cpp (ROCm build, unknown version) | 1.2 | 1.0 |
| Official llama.cpp CPU build | 16.5 | 5.6 |

The packaged build generated text about 5x slower.

## Memory

Measured on 2026-12-16.

| RAM | Generation (tok/s) |
| --- | --- |
| 8 GB, single channel | ~5.6 |
| 16 GB, dual channel | ~6.4-6.7 |

Effective bandwidth with 16 GB: ~15.7 GB/s, derived from the measured speed and the model size.

## Threads

Saved by the app's measured tuning on 2026-12-16 (16 GB, official CPU build b13368):

| Threads | Prompt (tok/s) | Generation (tok/s) |
| --- | --- | --- |
| 2 (picked) | 14.1 | 6.27 |
| 4 | 13.9 | 5.99 |

Results vary with load and the CPU's 15 W power limit, so the difference between 2 and 4 threads is not stable.

## Integrated GPU

Measured on 2026-12-16.

| Device | Generation (tok/s) |
| --- | --- |
| CPU | 6.7 |
| Intel HD 520 through Vulkan | 3.6 |

The integrated GPU is not worth using on this machine.

## Power mode

Measured on 2026-12-16.

| CPU energy preference | Effect |
| --- | --- |
| Power saving | CPU capped at ~2 GHz, ~35% slower |

Nothing reported this when it was found. The app now warns about it on Linux.

## In the app

Date not recorded.

| Context | Generation (tok/s) |
| --- | --- |
| 32K | 5.1 |
