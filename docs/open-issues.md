# Open issues

Drafts to create on GitHub. Each one has a title, a suggested label and a description.

- **The Models page forgets the open model when you leave it** (`bug`)
  Open a model in Models, go to another page and come back: the selection, the chosen context and the Discover search are gone. The state lives in the page, which unmounts. It should live above the pages, like downloads and benchmarks do.
- **The Dashboard is a placeholder** (`enhancement`)
  It is the page the app opens on, and it only says "Coming soon". Either give it content or open on Models until it has some.
- **Verify plans on a dedicated GPU** (`help wanted`)
  VRAM placement, `--n-cpu-moe`, the extra layer in `-ngl` for full offload and the VRAM speed estimates only have unit tests. Compare a dense model and a mixture-of-experts one with their estimates on real hardware.
- **Verify the app on Windows** (`help wanted`)
  It has never been run there. Check backend installs, the disk benchmark (`FILE_FLAG_NO_BUFFERING`), the keyring and that llama-server stops with the app.
- **Detect more on Windows** (`enhancement`)
  Only NVIDIA GPUs are detected, and power-saving modes are not reported.
- **llama-server can outlive the app on macOS** (`bug`)
  Linux and Windows stop it even if the app crashes. macOS only has explicit stops, so a crash leaves it running.
- **Disk estimates assume faster reads than real runs get** (`accuracy`)
  The disk benchmark reads 4 MB blocks. While running Qwen3-30B-A3B, the disk delivered about half that speed, and less was read per token than assumed. The two errors partly cancel out, which cannot be relied on. See [benchmarks.md](benchmarks.md).
- **Memory limits of containers are ignored** (`enhancement`)
  Plans use the free RAM of the whole system, even inside a cgroup with a lower limit.
- **Set a content security policy** (`security`)
  `csp` is `null` in `tauri.conf.json`. The app only loads its own files, so a strict policy should be possible.
