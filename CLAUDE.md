# Adaptive AI Runtime — Project Conventions

Open-source desktop app that runs AI models locally and adapts them to the user's hardware.
Stack: Tauri 2 (Rust), React + TypeScript, Tailwind CSS v4, i18next. Package manager: `bun`.

## Language
- All code, identifiers, commit messages and docs in English.

## Comments
- Single-line only, short, and only where the code is not self-explanatory.
- No doc blocks on obvious code. No commented-out code.

## TypeScript / React
- Strict mode. Never use `any`.
- Functional components with hooks only.
- Never hardcode user-facing text: every string goes through i18n (`src/i18n/locales/*.json`).
  Add keys to `en.json` first (it defines the key types), then to `es.json`.
- Call Rust commands through the typed wrapper in `src/lib/tauri.ts`, never `invoke` directly.

## Frontend structure
- `src/components/` reusable UI
- `src/features/<feature>/` feature-specific code
- `src/i18n/` i18n setup and locales
- `src/lib/` helpers and the Tauri `invoke` wrapper
- `src/pages/` top-level pages

## Workspace structure
- `crates/core/` (`adaptive-runtime-core`): hardware, model (GGUF), recommender, backends, the model library, Hugging Face (`hf/`) and the llama-server process. No Tauri dependency.
  Frontends use it through `Engine`, which reports progress, logs and state through an `EventHandler` callback.
- `crates/server/` (`adaptive-runtime-server`): local HTTP API (axum) over `Engine`, shared by the CLI and the app. Documented in `docs/api.md`.
- `crates/cli/` (`adaptive-runtime` binary): headless frontend that prints JSON.
- `src-tauri/`: desktop app. Commands in `src/commands.rs` are thin wrappers over `Engine`; logic belongs in `crates/core`.
- App directories are resolved only in `crates/core/src/paths.rs`, so every frontend shares settings and installed backends.

## Rust
- Idiomatic Rust. Return `Result` for fallible operations.
- No `unwrap()` / `expect()` outside tests, except for the Tauri app bootstrap in `run()`.

## Git
- `main`: stable releases. `develop`: integration.
- Branch `feature/*`, `fix/*`, `chore/*` from `develop`.
- Conventional Commits: `feat:`, `fix:`, `chore:`, `refactor:`, `docs:`. Small, logical commits.

## Verify before finishing
- `bun run build` passes.
- `cargo clippy --workspace --all-targets` and `cargo test --workspace` pass with no new warnings.

## Project context
- Measured results and test machines: `docs/benchmarks.md`. Planned work and known issues: `docs/roadmap.md`.
- Principles: explain every decision, measure instead of assume, never invent numbers, focus on modest hardware.
- File access: do not read or search files outside this repository, except the app's own config/data directories
  (`com.francodelport.adaptive-ai-runtime`) and model files (`*.gguf`) in `~/Descargas` and the app's models directory.
  Never print secrets.
