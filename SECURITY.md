# Security policy

## Reporting a vulnerability

Please report security problems privately, not in a public issue.

Use GitHub's private reporting: open the repository's **Security** tab and choose
**Report a vulnerability**. Only the maintainers can see the report.

Include what you can:

- what the problem is and what an attacker could do with it
- the steps or a file that reproduces it
- the app version (`adaptive-runtime --version` or the About page) and your OS

Do not include API keys, Hugging Face tokens or personal files. If a model file triggers the
problem, describe where to get it or attach the smallest piece that still reproduces it.

## What to expect

- An answer within 7 days saying whether the report is confirmed.
- A fix in a release as soon as it is ready, and a security advisory crediting you unless you
  prefer otherwise.
- Please give us 90 days, or until a fix is released, before disclosing the problem publicly.

## Supported versions

Only the latest release gets security fixes.

## Scope

In scope: the desktop app, the `adaptive-runtime` CLI, the local HTTP API, and how they download,
verify and run llama.cpp builds and model files.

Out of scope: bugs in llama.cpp itself (report them to
[ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp/security)), and what a model writes in
its answers.

The design decisions behind the app's security are in [docs/security-audit.md](docs/security-audit.md).
