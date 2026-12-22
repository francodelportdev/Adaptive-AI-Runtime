# Roadmap

## Done

- [x] Tiered VRAM / RAM / disk placement for mixture-of-experts models, using llama.cpp flags ([placement.md](placement.md)). Not tested on a dedicated GPU yet.

## v0.1 release

- [ ] README with screenshots (text done; see [screenshots/README.md](screenshots/README.md) for the images to capture)
- [x] License: MIT
- [ ] Linux and Windows installers (workflow ready; runs on a `v*` tag)
- [ ] Windows installer tested on real hardware (until then it is marked experimental in the README and release notes)
- [ ] Code signing: none yet. Windows shows a SmartScreen warning for the unsigned installers, explained in the README. Options to evaluate: a certificate from a CA, Azure Trusted Signing, or SignPath's free plan for open-source projects
- [ ] Donations through `FUNDING.yml` (placeholders to fill in)

## Later

- Windows testing (Ryzen 5 4500, GTX 1660 Super 6 GB, 16 GB RAM)
- Audio with whisper.cpp
- Multi-model scheduler with rooms and teams
- Evaluate ik_llama.cpp
- GPU detection through Vulkan

## Known issues

See [open-issues.md](open-issues.md).
