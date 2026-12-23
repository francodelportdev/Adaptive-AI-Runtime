# Hugging Face models

The app's **Models → Discover** tab and the `adaptive-runtime hf` commands find GGUF text models on Hugging Face, plan them for this computer before downloading, and download them safely. All logic lives in `crates/core/src/hf/`.

## Commands

| Command | What it does |
| --- | --- |
| `hf search <query>` | Text-generation GGUF repos, most downloaded first, with license and gated flag (JSON). |
| `hf plan <repo>` | One plan per quantization, plus the recommended one (JSON). |
| `hf pull <repo> [--quant Q]` | Downloads a quantization, the recommended one by default. Ctrl+C pauses; running it again resumes. |

The `HF_TOKEN` environment variable, or `--token-stdin` (the token on the first line of stdin), overrides the token saved in the app, for that run only. `--token <value>` is refused: arguments are visible to every user in the process list.

## Planning without downloading

Each quantization's header is read with HTTP Range requests: 1 MB first, then growing chunks as the parser advances, never more than 96 MB per file. The weights are never fetched. Split models (`name-00001-of-0000N.gguf`) are read from every part and count as one model. Results are cached in `hf-models.json` in the app's data folder, by repo, commit and file, so they never go stale.

Vision projectors (`mmproj`) and incomplete splits are left out.

## Recommendation

Quants are ranked by a quality order per quantization type (`QUALITY_ORDER` in `hf/quants.rs`), not by file size. A Q3_K_M file that is slightly larger than a Q4_0 one still ranks below it.

Speed is estimated for each part of memory the plan uses; [placement.md](placement.md) covers VRAM and disk. Generating text on the CPU is limited by memory bandwidth: every token reads the weights it uses once, so speed falls in proportion to the **bytes read per token**. For a dense model that is all the weights, except the embedding table when the output has its own tensor. For a mixture-of-experts model (GGUF keys `{arch}.expert_count` and `{arch}.expert_used_count`), it is the non-expert weights plus the expert tensors (`*_exps`) × used / total, from the real tensor sizes. The same figure is used for local files and Hugging Face files, and is saved with each speed measurement.

With a speed measurement on this machine and backend, the effective bandwidth is the measured model's bytes per token × its generation tok/s. Each plan then shows an estimated speed: bandwidth ÷ its bytes per token, labeled "estimated from your measured X GB/s". Without a measurement, or for a dense model larger than memory, no speed is shown. Relative speed differences between quants are still estimated from the bytes per token.

The recommendation follows a priority chosen in the Discover view and saved in the settings (`quantPriority`). The CLI takes `--priority`.

| Priority | Picks, among the quants that run comfortably |
| --- | --- |
| Speed | The fastest (fewest bytes per token) that meets the quality floor |
| Balanced (default) | Among those at the quality floor or above that keep the largest comfortable context: the best quality that keeps `MIN_SPEED_SHARE` (70%) of the speed of the fastest 4-bit or better quant when a measurement exists (1- and 2-bit files are never the reference), or else the best quality up to `BALANCED_CEILING` (Q5_K_M) |
| Quality | The best quality at least "Usable" (2 tok/s) at its estimated speed; without an estimate, the best quality. When none is usable, the best quality anyway, stated as slow |
| Context | What Balanced would pick among the quants tied at the largest context |

No priority picks what is fast but useless or best but impractical. The quality floor is 3-bit, or 4-bit (IQ4_XS, Q4_0 and up) for models under 8B parameters (`SMALL_MODEL_PARAMETERS`). Lower files stay in the table with a quality warning but are never recommended; when only they fit, nothing is recommended and the floor is reported. Quants that only fit with less than 4096 tokens of context (`MIN_USEFUL_CONTEXT`) are never recommended either.

When nothing runs comfortably, the same rules apply to the quants that fit tightly. Equal quality types prefer the smaller file. Each recommendation states its rule and its trade-off against the balanced choice (the balanced one against the fastest 4-bit or better quant), for example "Q8_0 against Q5_K_M: higher quality, 33% slower, same context (32K)".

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
- A connection that drops mid-download reconnects by itself and continues from the last byte: up to 5 attempts in a row, waiting 1, 2, 4, 8 and 16 s. Any new byte resets the count. Only then does the download pause, with its progress saved.
- Cancelling stops the transfer and deletes the unfinished parts; pausing keeps them.
- Debug builds read `ADAPTIVE_RUNTIME_HF_URL` to use a local mirror instead of Hugging Face, for example to try downloads over a connection that drops. The saved token is never sent to it, and release builds ignore the variable.

## Gated repos and the token

The token is optional. It is kept in the OS keyring (entry `huggingface-token`), never in a file or a log, and is only sent to huggingface.co. The file CDN gets signed URLs and no token. A gated repo without access shows a clear message and a link to accept its license.
