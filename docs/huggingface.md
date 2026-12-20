# Hugging Face models

The app's **Models → Discover** tab and the `adaptive-runtime hf` commands find GGUF text models on Hugging Face, plan them for this computer before downloading, and download them safely. All logic lives in `crates/core/src/hf/`.

## Commands

| Command | What it does |
| --- | --- |
| `hf search <query>` | Text-generation GGUF repos, most downloaded first, with license and gated flag (JSON). |
| `hf plan <repo>` | One plan per quantization, plus the recommended one (JSON). |
| `hf pull <repo> [--quant Q]` | Downloads a quantization, the recommended one by default. Ctrl+C pauses; running it again resumes. |

`--token` or the `HF_TOKEN` environment variable overrides the token saved in the app, for that run only.

## Planning without downloading

Each quantization's header is read with HTTP Range requests: 1 MB first, then growing chunks as the parser advances, never more than 96 MB per file. The weights are never fetched. Split models (`name-00001-of-0000N.gguf`) are read from every part and count as one model. Results are cached in `hf-models.json` in the app's data folder, by repo, commit and file, so they never go stale.

Vision projectors (`mmproj`) and incomplete splits are left out.

## Recommendation

Quants are ranked by a quality order per quantization type (`QUALITY_ORDER` in `hf/quants.rs`), not by file size, so a Q3_K_M file that is slightly larger than a Q4_0 one still ranks below it.

Generating text on the CPU is limited by memory bandwidth: every token reads all the weights once, so speed falls in proportion to the file size. A Q8_0 file can be about half as fast as Q4_K_M for a small quality gain.

- **With a speed measurement** (Models → plan → measure) on this machine and backend, the effective bandwidth is the measured model's size × its generation tok/s. Each quant's speed is then estimated as bandwidth ÷ its size, and shown as "estimated from your measured X GB/s". The recommendation is the best quality that runs comfortably and keeps at least `MIN_SPEED_SHARE` (70%) of the speed of the fastest comfortable quant.
- **Without a measurement**, no speed is shown. The recommendation is the best quality that runs comfortably, up to `BALANCED_CEILING` (Q5_K_M), the usual balance.
- When nothing runs comfortably, the same rule applies to the quants that fit tightly.

The plan states which rule picked the recommendation. Speeds are only estimated for CPU plans. For mixture-of-experts models they are pessimistic, because only the active experts are read for each token.

## Quality notes

These follow llama.cpp's own descriptions of its quantization types. They are qualitative on purpose: quality loss depends on the model, so no numbers are given.

| Tier | Types | Note |
| --- | --- | --- |
| Original | F32, F16, BF16 | Unquantized weights; largest file |
| Near original | Q8_*, Q6_* | Very close to the original |
| High | Q5_* | Small loss |
| Balanced | Q4_*, IQ4_*, MXFP4 | The usual size and quality trade-off |
| Low | Q3_*, IQ3_* | Noticeable loss |
| Very low | Q2_*, IQ2_*, IQ1_*, TQ* | Only if nothing larger fits |

## Downloads

- Downloads are pinned to the repo's commit, so all parts come from one version.
- Free disk space, plus a 512 MB reserve, is checked first.
- Unfinished parts live in `models/.partial/<repo>--<quant>/` and resume with Range requests, after the app restarts too. A lock stops two processes downloading the same model.
- Each file is checked against its published SHA-256. A mismatch deletes the file.
- Finished files go to `models/<owner>--<repo>/`. The models list records the repo, commit and quantization, and the model appears in the library.
- One download runs at a time.

## Gated repos and the token

The token is optional. It is kept in the OS keyring (entry `huggingface-token`), never in a file or a log, and is only sent to huggingface.co. The file CDN gets signed URLs and no token. A gated repo without access shows a clear message and a link to accept its license.
