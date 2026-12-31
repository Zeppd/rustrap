<p align="center">
  <img src="corestrap-rs/crates/rustrap-app/assets/RustrapLogo.png" alt="Rustrap Logo" width="96" height="96" />
</p>

<h1 align="center">Rustrap</h1>

<p align="center">
  A <strong>100% Pure Rust</strong> fork of <a href="https://github.com/selvoxel/corestrap">Corestrap</a> (formerly <strong>Bloxstrap</strong>) — an open-source third-party Roblox bootstrapper &amp; setup installer for Windows.
</p>

<div align="center">

[![License][shield-repo-license]][repo-license]
[![GitHub Release][shield-repo-release]][repo-releases]
[![GitHub Workflow Status][shield-repo-workflow]][repo-actions]
![Rust][shield-rust]
![egui / eframe][shield-egui]

</div>

---

> [!NOTE]
> **Rustrap** is an independent community fork of **[Corestrap](https://github.com/selvoxel/corestrap)** (formerly known as **Bloxstrap**, originally created by **pizzaboxer**). It is **not** affiliated with Roblox Corporation or the official Corestrap/Bloxstrap team (`corestrap.app`).

---

## About Rustrap

Starting with **v2.0+**, Rustrap is a **100% native Rust** single-binary application (`Rustrap.exe`) with **zero .NET or WPF dependencies**. The entire Setup Installer, GUI, Roblox bootstrapper, downloader, FastFlags manager, mod sync engine, activity watcher, Discord Rich Presence client, and self-updater live inside a unified Cargo workspace (`corestrap-rs/`).

Existing `Settings.json`, `State.json`, `ClientAppSettings.json`, and `FastFlagProfiles/` files from earlier Rustrap / Corestrap / Bloxstrap installations remain compatible.

---

## Download & Features

Download the latest **`Rustrap-v*.exe`** from **[GitHub Releases](https://github.com/Zeppd/rustrap/releases/latest)** (with **`SHA256SUMS.txt`** checksums published on every release).

- **Self-Installing Setup Wizard & Uninstaller (`v2.2`)** — Running `Rustrap-v*.exe` from `Downloads` or `Desktop` opens a native Setup Installer (with Fresh Install, Upgrade, and Portable modes). Automatically installs to `%LOCALAPPDATA%\Rustrap`, creates Desktop & Start Menu shortcuts, registers `roblox-player:` / `roblox:` browser protocols, and integrates with Windows **Apps & Features** (`-uninstall` keeps Settings, FastFlags, and Mods by default).
- **Ultra-Low RAM Headless Watcher (`--watcher`)** — Once Roblox launches, the OpenGL GUI exits and hands the session off to a lightweight background `Rustrap.exe --watcher` process with Win32 working-set trimming, freeing GPU/UI memory while keeping System Tray, Activity Watcher, and Discord RPC active.
- **100% Pure Rust GUI (`egui` / `eframe`)** — Light, Dark, and System themes, 5 customizable accent colors, floating auto-dismiss notifications, and full **English & Bahasa Indonesia** localization.
- **Native Rust Roblox Bootstrapper** — Concurrent Roblox CDN mirror racing, version/manifest resolution, parallel streaming package downloads with MD5 verification & Roblox cache reuse, Zip Slip–safe extraction, and MD5-aware Mods synchronization.
- **Activity Watcher & Discord Rich Presence** — Real-time Roblox log tailing with automatic log switching, Discord IPC Rich Presence (`SetGame`, custom `BloxstrapRPC` overrides, buttons, and thumbnails), `ipinfo.io` server location display, and Custom Integrations with automatic `AutoClose` cleanup.
- **FastFlags Profiles & 18 Allowlisted Presets UI** — Built-in safe rendering presets (`Default`, `Performance`, `Balanced`, `High Visual Quality`), custom profile save/apply/delete, direct controls for all 18 officially allowlisted Roblox FastFlags, and a lenient JSONC FastFlag Editor.
- **Built-in Self-Updater with SHA-256 Verification** — Check for updates in-app, download new releases with live progress, and verify against `SHA256SUMS.txt` before launching.
- **1-Click Cache Cleaner, Backup & Restore, and Diagnostic Export** — Clean old logs/downloads, back up or restore all configs as ZIP archives, and export diagnostic bundles.
- **Telemetry Disabled** — Upstream Corestrap telemetry and exception reporting (`services.corestrap.app`) are disabled.

---

## Screenshots

<p align="center">
  <img src="Images/screenshots/launch-menu.png" alt="Rustrap Launch Menu" width="520" />
</p>

| Engine Settings & FastFlags Profiles | Appearance & Accent Colors |
| :---: | :---: |
| <img src="Images/screenshots/settings-fastflags.png" alt="Engine Settings & FastFlags Profiles" width="420" /> | <img src="Images/screenshots/settings-appearance.png" alt="Appearance & Accent Colors" width="420" /> |

<details>
<summary>More Screenshots (Integrations, Behaviour, Mods, Shortcuts, Rustrap, About)</summary>

| Integrations | Behaviour |
| :---: | :---: |
| <img src="Images/screenshots/settings-integrations.png" alt="Integrations Settings" width="420" /> | <img src="Images/screenshots/settings-behaviour.png" alt="Behaviour Settings" width="420" /> |
| **Mods** | **Shortcuts** |
| <img src="Images/screenshots/settings-mods.png" alt="Mods Settings" width="420" /> | <img src="Images/screenshots/settings-shortcuts.png" alt="Shortcuts Settings" width="420" /> |
| **Rustrap Maintenance & Updates** | **About Rustrap** |
| <img src="Images/screenshots/settings-rustrap.png" alt="Rustrap Maintenance Settings" width="420" /> | <img src="Images/screenshots/about.png" alt="About Rustrap" width="420" /> |

</details>

---

## Architecture & Rust Workspace Crates

All code lives inside the Cargo workspace under `corestrap-rs/`:

| Crate | Purpose |
| :--- | :--- |
| `rustrap-app` | Main `Rustrap.exe` binary: Setup Installer & Uninstaller (`-install`, `-uninstall`, `-portable`), `eframe`/`egui` GUI (Launch Menu, Settings, About, Bootstrapper), headless `--watcher` mode, Win32 System Tray, Session Manager, Custom Integrations, and CLI (`-player`, `-studio`, `-settings`, `-force`). |
| `corestrap-downloader` | Streaming HTTP downloads (Schannel on Windows, `rustls` on Linux/macOS), MD5 hashing, Roblox cache reuse, retry & rollback, parallel batch downloads, ZIP extraction with Zip Slip defense, and ZIP archive creation. |
| `corestrap-fastflags` | Atomic `ClientAppSettings.json` management, corrupt JSON `.bak` backup, 18 allowlisted presets, dirty tracking, full prefix/filter validation, and lenient JSONC importer. |
| `corestrap-activity` | Auto-discovery & live rotation of Roblox `*Player*.log` files (skipping CrashHandler logs), shared-read tailer, pre-compiled regex state machine, teleport `RootActivity` tracking, and `BloxstrapRPC` rate limiter. |
| `corestrap-rpc` | Cross-platform Discord IPC transport (`\\.\pipe\discord-ipc-0..9` on Windows, Unix sockets on Unix) with auto-reconnect, `PresenceManager`, dynamic buttons, 20-entry thumbnail cache, and `<reset>` handling. |
| `corestrap-updater` | GitHub Releases version checking, semver comparison, `SHA256SUMS.txt` parsing, streaming update download with SHA-256 verification, and atomic `.part` swap. |
| `corestrap-deployment` | Concurrent CDN mirror latency racing, Roblox `ClientVersion` & `ApplicationSettings` fetching with primary/fallback failover, and `rbxPkgManifest.txt` / `rbxManifest.txt` parsing. |
| `corestrap-files` | Cache & old log scanning/cleaning, config ZIP backup/inspect/restore with JSON validation, and MD5-aware Mods directory synchronization. |
| `corestrap-roblox-api` | Roblox batch thumbnail fetching, bulk `UniverseDetails` + game icons, `UserDetails` + avatar headshots, and `ipinfo.io` server location lookup. |
| `corestrap-native` | Optional panic-safe `extern "C"` library crate exposing the Rust core modules. |

---

## Building & Testing

### Prerequisites
- **[Rust](https://rustup.rs/)** (stable toolchain with `x86_64-pc-windows-msvc` target for Windows builds)

### Clone, Test & Build
```bash
git clone https://github.com/Zeppd/rustrap.git
cd rustrap

# Run all workspace unit & integration tests
cargo test --manifest-path corestrap-rs/Cargo.toml --workspace

# Build standalone Rustrap.exe (Windows Release)
cargo build --manifest-path corestrap-rs/Cargo.toml --release --target x86_64-pc-windows-msvc --bin Rustrap
```

The compiled executable will be at `corestrap-rs/target/x86_64-pc-windows-msvc/release/Rustrap.exe`.

---

## Credits & Attribution

- **[Bloxstrap](https://github.com/selvoxel/corestrap)** — Originally created by **pizzaboxer** (`Copyright (c) 2022 pizzaboxer`). Rustrap preserves Bloxstrap's core concepts, feature set, and config compatibility.
- **[Corestrap](https://github.com/selvoxel/corestrap)** (`selvoxel/corestrap`) — Upstream repository from which Rustrap was forked (Bloxstrap rebranded to Corestrap on November 28, 2026).

## License

Rustrap is distributed under the **MIT License** — see [LICENSE](LICENSE) for full details. Original copyright notice for Bloxstrap (`Copyright (c) 2022 pizzaboxer`) is preserved as required by the MIT license.

[shield-repo-license]: https://img.shields.io/github/license/Zeppd/rustrap
[shield-repo-release]: https://img.shields.io/github/v/release/Zeppd/rustrap
[shield-repo-workflow]: https://img.shields.io/github/actions/workflow/status/Zeppd/rustrap/ci-release.yml?branch=main&label=builds
[shield-rust]: https://img.shields.io/badge/100%25-Rust-orange?logo=rust
[shield-egui]: https://img.shields.io/badge/UI-egui%20%2F%20eframe-blue

[repo-license]: https://github.com/Zeppd/rustrap/blob/main/LICENSE
[repo-releases]: https://github.com/Zeppd/rustrap/releases/latest
[repo-actions]: https://github.com/Zeppd/rustrap/actions
