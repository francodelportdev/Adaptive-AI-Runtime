# Security and privacy audit

Audit before the first public release, on branch `chore/security-audit` from `develop` (5d72764),
2026-12-22. Findings are grouped by severity, with where they are, what they allow and the fix.
Critical and high findings are fixed on this branch with tests; medium and low findings that are
still open are written as issue drafts at the end.

Severity is judged for the app's actual use: one person on their own computer, the local API off
by default, and models and backends downloaded from Hugging Face and GitHub.

## Summary

| Severity | Found | Fixed here | Documented, no change | Open (issue drafts) |
| --- | --- | --- | --- | --- |
| Critical | 0 | 0 | 0 | 0 |
| High | 3 | 3 | 0 | 0 |
| Medium | 8 | 5 | 0 | 3 |
| Low | 8 | 2 | 2 | 4 |

## What was checked and how

| Area | Method | Result |
| --- | --- | --- |
| Secrets in git history | gitleaks 8.30.1 over all 97 commits, and over the working tree | No leaks |
| `.gitignore` | Read | Added `.env*`, keys, `*.gguf`, fuzz outputs |
| Rust advisories | `cargo audit` | 4 "unmaintained" warnings, no vulnerability (L6) |
| Licenses, bans, sources | `cargo deny check licenses bans sources` | OK |
| npm advisories | `bun audit` (104 packages) | No vulnerabilities |
| GGUF parser | cargo-fuzz, `gguf_local` and `gguf_remote`, 10 minutes each (3.49M and 1.82M runs) on the earlier run's corpus, 1 GB memory and 5 s time limits | One stack overflow (H3), fixed; no crash, leak, OOM or timeout after the fix |
| Local API, IPC, downloads, processes | Code review, plus tests for each fix | See findings |

## Critical

None.

## High

### H1. Web pages could drive the local API (DNS rebinding and simple requests) — fixed

- **Location:** `crates/server/src/lib.rs` (router), new `crates/server/src/guard.rs`.
- **Impact:** with the API on 127.0.0.1 and no key (the default), any web page the user visits
  could send a "simple" cross-site request (`text/plain` POST, form, no body), which browsers send
  without a CORS preflight, to load or unload models and start chats, using the user's hardware.
  With DNS rebinding (the page's own domain resolved to 127.0.0.1) it could also read responses:
  the model list, hardware details and paths.
- **Fix:** a guard before the key check: the `Host` header must be `localhost`, `127.0.0.1`,
  `[::1]` or the address the API listens on (403 `invalid_host`); requests with an `Origin` not
  allowed by `--cors-origin` get 403 `origin_not_allowed`; every POST must be
  `application/json` (415 `json_required`); bodies are limited to 2 MB (413). `/v1/runtime/unload`
  now takes `{}`; documented in `docs/api.md`.
- **Tests:** `guard::tests::*`, `api::refuses_rebinding_and_cross_site_requests`.

### H2. llama-server answered any web page on its own port — fixed

- **Location:** `crates/core/src/runtime/manager.rs`, `chat.rs`.
- **Impact:** llama-server listens on 127.0.0.1 on a random port and allows every CORS origin. A
  web page could find the port and chat with the loaded model, bypassing every check of the local
  API.
- **Fix:** each launch gets a random 256-bit key, passed in the `LLAMA_API_KEY` environment
  variable (not an argument, which other users could see in the process list). The app and the
  API send it as a Bearer token through the new `Endpoint` type.
- **Tests:** the fake llama-server used by `crates/server/tests/api.rs` now refuses requests
  without the key, so every chat test goes through it.

### H3. A crafted GGUF header could crash the app (stack overflow) — fixed

- **Location:** `crates/core/src/model/gguf.rs`, `GgufReader::array`.
- **Impact:** nested arrays were parsed recursively without a limit. A file of about 2.4 MB of
  one-item arrays nested 200,000 deep overflows the stack and aborts the whole process, which
  Rust cannot catch. Remote analysis reads up to 96 MB of a file's header, so simply checking a
  malicious Hugging Face repository in Discover would crash the app.
- **Fix:** arrays may nest at most 4 deep (llama.cpp writes flat arrays); deeper ones are
  `Corrupt`.
- **Tests:** `deep_nesting_does_not_overflow_the_stack`, which parses on a 2 MB stack like the
  blocking pool. Fuzz targets in `fuzz/` (see below).

## Medium

### M1. Home folder and disk ids in API and CLI output — fixed

- **Location:** `crates/server/src/routes.rs`, `error.rs`, `crates/cli/src/main.rs`.
- **Impact:** model paths, backend paths and disk names (`/dev/mapper/luks-<uuid>`) carry the user
  name and a stable device id; users paste this output in bug reports.
- **Fix:** new `crates/core/src/privacy.rs` `Redactor`: the home folder becomes `~` (whole path
  components only) and `luks-` ids are hidden in API responses, CLI JSON and CLI errors.
  `--show-paths` on the CLI and `show_paths` in `ServerConfig` opt out. API error messages always
  hide the home folder (see L4). The bug report template now says so.
  The `hardware` output has no hostname, user name or serial numbers (checked on a test machine).
- **Tests:** `privacy::tests`, `api::hides_the_home_folder_unless_asked`.

### M2. App folders readable by every local user — fixed

- **Location:** `crates/core/src/paths.rs`, `Engine::new`.
- **Impact:** settings, the model list and the webview storage were created with the default
  umask (usually 0755), so other accounts on the machine could read them.
- **Fix:** `AppPaths::create_private` creates the config, data and local data folders and sets
  them to 0700 on every start.
- **Tests:** `paths::tests::app_folders_are_private`.

### M3. No content security policy in the app — fixed

- **Location:** `src-tauri/tauri.conf.json` (`"csp": null`).
- **Impact:** defense in depth. The window loads only bundled files and shows model output as
  plain text, so no injection was found; but without a CSP, any injected script could load
  remote code and call every IPC command.
- **Fix:** strict CSP (`'self'` only, `connect-src` limited to IPC, no objects, frames or forms),
  a separate dev CSP for Vite, and `freezePrototype`. Capabilities were already minimal
  (`core:default`, window controls, `opener:default`, `dialog:allow-open`; no fs, shell or http),
  and devtools are off in release builds (the `devtools` feature is not enabled).

### M4. Discarding a download with a crafted id deleted other downloads — fixed

- **Location:** `crates/core/src/hf/download.rs`, `discard`.
- **Impact:** `safe_name("..")` is empty, so `hf_discard_download("..")` removed the folder of every
  paused download.
- **Fix:** ids must already be in their safe form and non-empty; anything else is `NotFound`.
- **Tests:** `discard_removes_only_the_named_download`.

### M5. Backend archives could contain links that point outside them — fixed

- **Location:** `crates/core/src/backends/install.rs`, `unpack`.
- **Impact:** the `tar` and `zip` crates reject `..` and absolute entry paths, but still write
  symlinks with any target. Installing then follows links when it marks `llama-server`
  executable and moves libraries, so a malicious archive could make the app `chmod 755` or move a
  file outside the backend folder. It needs a tampered release that still matches GitHub's digest,
  or a release without a digest (M6).
- **Fix:** after unpacking, every symlink must resolve inside the archive folder; dangling or
  escaping links fail the install. Relative links between versioned libraries still work.
- **Tests:** `refuses_links_that_leave_the_archive` (fails without the fix).

### M6. Backends without a published digest are installed unverified — open

- **Location:** `crates/core/src/backends/install.rs`, `check_download`.
- **Impact:** the SHA-256 is checked before extraction when GitHub publishes a digest. Without
  one, the archive is trusted on HTTPS alone and only marked `checksum_verified: false`.
- **Fix:** see issue draft.

### M7. Secrets accepted as command-line arguments — open

- **Location:** `crates/cli/src/main.rs`, `--api-key` and `hf --token`.
- **Impact:** both also read `ADAPTIVE_RUNTIME_API_KEY` and `HF_TOKEN` (values hidden in
  `--help`), but a value given as an argument is visible to every local user in the process list
  and stays in shell history.
- **Fix:** see issue draft.

### M8. IPC commands take any path, including the backend to run — open

- **Location:** `src-tauri/src/commands.rs`: `set_backend_path`, `analyze_model`,
  `benchmark_disk`, `start_runtime`.
- **Impact:** by design these take files the user picked in a dialog, but nothing ties the path to
  that choice. If script were ever injected into the window, `set_backend_path` would run any
  executable. M3 makes injection much harder; this would close the rest.
- **Fix:** see issue draft.

## Low

### L1. The HF token could be attached to non-Hugging Face URLs — fixed

- **Location:** `crates/core/src/hf/client.rs`, `HfClient::get`.
- **Impact:** every request built by the client carried the token. All current URLs are built
  from the Hugging Face base, and reqwest drops `Authorization` when a redirect changes host or
  port, so no leak happened; but any future caller passing another URL would send it.
- **Fix:** the token is attached only when the URL is under the client's own base
  (`https://huggingface.co/...`; `huggingface.co.evil.example` does not match).
- **Tests:** `the_token_never_follows_a_redirect_to_another_host` covers both the redirect to the
  CDN (another port and another host name) and direct requests to other hosts.

### L2. No request timeouts on the local API — open

Slow clients can keep connections open. Local only, and chat streams are long by nature. See
issue draft.

### L3. `opener:default` allows more than the app needs — open

The app opens only `https://` links. See issue draft.

### L4. API error messages ignore `--show-paths` — documented

Error messages always hide the home folder; responses honour the setting. Kept on purpose: errors
are the output most often pasted, and the full path is never needed to understand them.
Documented in `docs/api.md`.

### L5. Folder permissions on Windows are not set explicitly — open

`create_private` relies on the user profile's inherited ACL on Windows. Not verified on a Windows
test machine. See issue draft.

### L6. Unmaintained dependencies — documented

`cargo audit` flags `chrono` (via `tauri-utils` → `serde_with`) and `zvariant`, `zvariant_derive`,
`zbus_names` (via `keyring`'s Secret Service backend) as unmaintained, with no known
vulnerability. Ignored with reasons in `deny.toml`; CI runs `cargo audit` weekly, so a real
advisory will fail the build.

### L7. App logs and pages show full paths — open

The Hardware page and llama-server logs in the app show full paths. Expected for a local app,
but they are what users copy into reports. The bug template warns about it. See issue draft.

### L8. `ServerConfig` printed the API key in `Debug` output — fixed

- **Location:** `crates/server/src/lib.rs`.
- **Impact:** nothing logs it today, but a `{config:?}` in a log line or panic would print the key.
- **Fix:** a manual `Debug` that shows `<hidden>`.
- **Tests:** `tests::debug_output_hides_the_key`.

## Fuzzing

`fuzz/` holds two cargo-fuzz targets (nightly): `gguf_local` parses a whole file and builds its
memory profile; `gguf_remote` splits the input into two parts, each limited to
`MAX_HEADER_BYTES` like remote analysis. Run with:

```sh
cd fuzz && cargo +nightly fuzz run gguf_remote -- -max_total_time=600 -rss_limit_mb=1024
```

The earlier run found the stack overflow in H3. Its only artifacts were four `slow-unit` reports;
replayed, they ran in 0–3 ms both with and without the fix, so they were slowness of the
fuzzing machine, not bugs, and are not kept. The H3 input is generated in its regression test
instead of stored. The raw corpus and artifacts are ignored by git.

## Process and file handling (no finding)

- llama-server is started with `std::process::Command` and an argument list, never a shell, so
  paths with spaces or quotes are passed as is; stdin is closed.
- Model downloads are hashed while written and checked against Hugging Face's SHA-256 before the
  `.part` file is renamed into place; partial files live in the private data folder.
- The local API's Bearer key is compared in constant time; binding to a non-loopback address
  without a key is refused; CORS is off unless origins are given.
- No endpoint takes a file path; models are named by id.
- The local API key and the HF token live only in the OS keyring; neither is logged, printed,
  serialized in `Debug` output, or put in process arguments by the app.

## CI

The new `security` job in `.github/workflows/ci.yml` runs on every push, pull request and
weekly: gitleaks over the whole history (checksum-verified download), `cargo audit`,
`cargo deny check` (advisories, licenses, bans, sources; `deny.toml`) and `bun audit`.

## Issue drafts

### [M6] Refuse or warn on backends without a published digest
Backend archives without a GitHub digest install unverified. Either refuse them, or require an
explicit confirmation in the app and `--allow-unverified` in the CLI, and show the state in the
backends list. Location: `backends/install.rs` `check_download`.

### [M7] Stop taking secrets as CLI arguments
`--api-key` and `hf --token` take the secret as an argument. Read them only from
`ADAPTIVE_RUNTIME_API_KEY` / `HF_TOKEN`, stdin (`--api-key-stdin`) or the keyring, and print an
error that points to those when a value is given on the command line.

### [M8] Tie path-taking IPC commands to user-chosen files
Have the dialog selection go through a Rust command that remembers the chosen paths, and accept
only those (or files in the app folders) in `set_backend_path`, `analyze_model`,
`benchmark_disk`, `start_runtime`.

### [L2] Add request timeouts to the local API
Add a header-read timeout and an idle timeout for non-streaming routes (e.g. `tower-http`
`TimeoutLayer`), leaving chat streams open while they produce tokens.

### [L3] Narrow the opener permission
Replace `opener:default` with `opener:allow-open-url` scoped to `https://*`.

### [L5] Verify app folder permissions on Windows
Check on a Windows test machine that the app folders are not readable by other accounts; set an
explicit ACL if they are.

### [L7] Optional path redaction in the app
Add a "hide my home folder" toggle used when copying hardware info or logs from the app.
