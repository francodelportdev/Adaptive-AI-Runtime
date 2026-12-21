# Roadmap

## Done

- [x] Tiered VRAM / RAM / disk placement for mixture-of-experts models, using llama.cpp flags ([placement.md](placement.md)). Not tested on a dedicated GPU yet.

## v0.1 release

- [ ] README with screenshots
- [x] License: MIT
- [ ] Linux builds
- [ ] Donations through `FUNDING.yml`

## Later

- Windows testing (Ryzen 5 4500, GTX 1660 Super 6 GB, 16 GB RAM)
- Audio with whisper.cpp
- Multi-model scheduler with rooms and teams
- Evaluate ik_llama.cpp
- GPU detection through Vulkan

## Known issues

- The Models page forgets the open model when you leave it.
