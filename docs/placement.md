# Where the weights go

The planner (`crates/core/src/recommender/`) splits a model over VRAM, RAM and disk. llama.cpp does the work; this project only decides the split and passes the flags.

## Tensor classes

Sizes come from the GGUF header, per layer:

- **Shared**: attention, norms, router, shared experts (`*_shexp`), embeddings and output. Every token reads them.
- **Routed experts** (`*_exps`): each token reads `expert_used_count` of `expert_count`.

A model without routing metadata, or with unknown tensor types, is planned as a dense one.

## Tiers

1. **VRAM**: the shared weights and KV cache of as many layers as fit, from the last one. Then the experts of as many of those layers as fit.
2. **RAM**: everything else that fits in the RAM budget.
3. **Disk**: the experts left over stay memory-mapped. The plan's status is `runsFromDisk`.

The disk tier is only for experts. The shared weights, KV cache and buffers must fit in memory. A dense model larger than memory stays `exceedsRam`, because every token would read all of the missing part again.

llama.cpp has no flag to choose which experts stay in RAM. The operating system's page cache decides, so the RAM and disk sizes are totals, not a list of layers.

## Flags

The active backend's `--help` is read once per version, and only flags it lists are used.

| Need | Flags, in order of preference |
| --- | --- |
| Experts of the first N layers on the CPU | `--n-cpu-moe N`, `--cpu-moe` (when it is all of them), `--override-tensor` |
| Weights that stay memory-mapped | `--no-repack`, `--load-mode mmap`, `--no-warmup` |

- Repacking copies weights into RAM that cannot be reclaimed, so it is off for disk plans.
- `mlock` is never used.
- A backend that cannot place experts separately gets whole layers on the GPU, and the plan says so.
- When every layer is offloaded, `-ngl` is one more than the layer count, because llama.cpp counts the output projection as a layer.

## Speed estimate

```
seconds per token = Σ (bytes read from the tier per token ÷ measured speed of the tier)
```

| Tier | Speed used |
| --- | --- |
| VRAM | Derived from a benchmark that used the GPU, minus the time spent in RAM |
| RAM | Derived from a CPU-only benchmark |
| Disk | Random reads of 4 MB blocks, from `bench-disk` |

Without a measurement for a tier in use there is no estimate. Benchmarks of models that did not fit in free memory are never used to derive a bandwidth.

Assumptions:

- Tokens use all experts equally, so each tier serves active experts in proportion to the expert bytes it holds.
- An active expert that is not in RAM is read from disk for every token.
- The embedding table is not counted when the output has its own tensor: only one row is read.
- Reads from different tiers do not overlap in time, and computing takes no extra time.

### Usability

Every plan with an estimate has a `usability` label. The thresholds are constants in `recommender/usability.rs`, compared with the speed as the app shows it: two decimals under 1 tok/s, one above.

| Level | Estimated speed | Meaning |
| --- | --- | --- |
| Interactive | 5 tok/s or more | About as fast as most people read |
| Usable | 2 to 5 tok/s | Slower than reading, but a chat is still possible |
| Slow | 0.5 to 2 tok/s | Replies take minutes |
| Batch only | Under 0.5 tok/s | Only for work left running unattended |

`replySeconds` is the time to generate 200 tokens, without reading the prompt.

## Disk benchmark

`adaptive-runtime bench-disk <file>`, or **Measure disk** in the plan. It reads parts of an existing file and writes nothing to it: up to 2 GB in order, then up to 256 blocks of 4 MB in random order, one at a time, for at most 10 seconds each. The result is kept per device in `disk-speeds.json`.

Direct reads (`O_DIRECT` on Linux, `FILE_FLAG_NO_BUFFERING` on Windows) keep the page cache out of the result. Where they are not available, only a file larger than the free RAM is accepted.
