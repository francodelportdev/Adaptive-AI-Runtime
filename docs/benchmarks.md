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

## Mixture-of-experts models under a 12 GB limit

Measured on 2026-12-21 with the official CPU build b13368, 2 threads and `llama-bench` inside `systemd-run --user --scope -p MemoryMax=12G -p MemorySwapMax=0`. The models were evicted from the page cache before each run. The flags are the ones the planner generates.

| Model | Size | Where the weights are | Estimated (tok/s) | Measured generation (tok/s) |
| --- | --- | --- | --- | --- |
| gpt-oss-20b MXFP4 | 12.1 GB | RAM | 6.1 | 6.09 (5.96-6.30, 3 runs of 32 tokens) |
| Qwen3-30B-A3B Q4_K_M | 18.6 GB | RAM and disk | 0.69 | 0.39 (0.27-0.54, first 3 runs of 32 tokens), 0.61 (0.37-1.02, 6 runs of 64 tokens) |

The estimate for Qwen3-30B-A3B is worked out for the 12 GB limit; the app plans with the free RAM instead (0.57-0.78 tok/s that day).

- **Running Qwen3-30B-A3B from this disk is too slow for chat.** At 0.6 tok/s, a 200-token reply takes over 5 minutes. Prompts ran at about 1 tok/s.
- The disk estimate is a rough guide. In the long run, about 0.28 GB were read per token instead of the 0.39 GB assumed, but at about 150 MB/s instead of the 287 MB/s of the disk benchmark. The two errors partly cancel out.
- `llama-bench` uses random tokens. Real text may use the experts differently: one short reply through the local API, without the 12 GB limit, ran at 1.1 tok/s.
- With weight repacking left on, Qwen3-30B-A3B ran out of memory and was killed. Plans that run from disk turn it off.

## Disk

Measured on 2026-12-21 with `bench-disk` (SSD, LUKS + btrfs), twice:

| Reads | Speed (MB/s) |
| --- | --- |
| Sequential | 271, 284 |
| Random, 4 MB blocks | 238, 287 |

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
