<div align="center">

<img width="110" src="apps/desktop/packaging/icons/stable/128x128@2x.png" alt="anarlog icon" />

<h1>anarlog — local macOS edition</h1>

<p><b>A 100% local, pure-MIT macOS fork of <a href="https://github.com/fastrepl/anarlog">fastrepl/anarlog</a> built for bilingual (English/French) Granola-style meeting notes on Apple Silicon.</b></p>

<p>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT%20(100%25)-black" alt="Pure MIT license" /></a>
  <img src="https://img.shields.io/badge/platform-macOS%20Apple%20Silicon-111111" alt="macOS Apple Silicon" />
  <img src="https://img.shields.io/badge/cloud-zero%20%2F%20offline-2ea44f" alt="100% local" />
</p>

</div>

---

## What This Fork Changes

Upstream [fastrepl/anarlog](https://github.com/fastrepl/anarlog) is a local-first Rust/GPUI meeting notepad with optional cloud services and a mixed-license `enterprise/` directory. This fork turns it into a **strictly local, daily-driver macOS app** engineered for **16 GB Apple Silicon MacBooks** (macOS 14.2+ / 15 Sequoia+):

1. **100% Pure MIT & Zero Telemetry:** Removed the proprietary `enterprise/` directory and `LICENSE.enterprise`, disabled analytics/crash telemetry, CloudSync, and background update checks by default. Nothing leaves your Mac.
2. **Subtle 1-Click Meeting Detection:** Watches microphone activation across Zoom, Google Meet, Microsoft Teams, Slack, and FaceTime (`8s` threshold) and pops a subtle *"Take notes?"* confirmation banner instead of recording unprompted or sending a bot into the call.
3. **Quiet Capture Memory Discipline (16 GB RAM Friendly):** Records dual-track crash-safe audio (`Track 0 = Your Mic`, `Track 1 = System Audio` with echo bleed suppression) with **0 MB of AI weights loaded in RAM during the call**—zero fan noise or video-call stutter. Models load sequentially *after* you press Stop and auto-evict when idle.
4. **Bilingual English ↔ French Code-Switching + Word Timestamps:** Defaults to on-device `Whisper Large-v3-Turbo` (`Q8_0` on Apple Metal) with pause-valley sub-windowing for mid-call EN↔FR switches and UTF-8 byte-reassembled token timestamps (preserving French accents across BPE boundaries).
5. **CoreML Multi-Speaker Diarization:** Enables Apple Silicon CoreML acceleration on `pyannote-local` to separate multiple remote callers on system audio (`You`, `Speaker 1`, `Speaker 2`, …)—and automatically diarizes your microphone across multiple speakers in the room during in-person meetings.
6. **Granola-Style Live Notes + Smart EN/FR Merge:** Auto-discovers local `llama-server` (`llama.cpp` on Metal GPU) with **Qwen 2.5 Instruct (3B / 7B Q4_K_M)** to fuse your live rough notes (as the structural priority backbone) with the diarized transcript. Output language automatically matches the language of your live notes (or the call's dominant spoken language if you took no notes), with a **1-click `Auto · EN · FR` pill** on every summary header.

### Quickstart on macOS (Apple Silicon)

```bash
# 1. Install local Metal LLM runner & Rust toolchain
brew install llama.cpp cmake pkgconf rustup
rustup toolchain install 1.98.1

# 2. Download on-device AI models (Whisper Large-v3-Turbo + Qwen 2.5 3B Instruct)
bash scripts/download-local-models.sh        # pass --7b to also fetch Qwen 2.5 7B

# 3. Build & package signed native macOS bundle (`~/Applications/Anarlog Local.app`)
cd apps/desktop && cargo build --locked --release && cd ../..
python3 scripts/package-local-macos-app.py
open "$HOME/Applications/Anarlog Local.app"
```

---

## Upstream Anarlog Overview

<br />

On macOS 15 or later:

```bash
brew install --cask anarlog
```

On Windows 10 or 11, x64 (beta), in PowerShell:

```powershell
winget install --id Microsoft.VCRedist.2015+.x64 --exact --source winget
winget install --id XPDLN196NKSW10 --source msstore
```

The first command adds the Microsoft Visual C++ runtime that anarlog needs. The second installs anarlog from Microsoft Store.

On Linux (beta), copy the commands for [Debian and Ubuntu](#apt-repository-debian-and-ubuntu), [Arch Linux](#arch-linux), or [another distribution](#other-linux-distributions).

Windows and Linux builds (beta) and the macOS DMG are on [anarlog.so/download](https://anarlog.so/download). Every option is under [Install](#install).

anarlog is an open-source alternative to Granola. It takes notes in your meetings without sending a bot to join the call: it listens to your device audio, can transcribe on your machine, and keeps your notes in a local SQLite database.

If anarlog fits how you work, [star the repository](https://github.com/fastrepl/anarlog). It helps other people find it.

<a id="get-started"></a>

## Install

| Platform                                            | How to install                                                                                                                                    | Status |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| macOS 15 or later (Apple Silicon or Intel)          | `brew install --cask anarlog`, or the DMG from [anarlog.so/download](https://anarlog.so/download)                                                 |        |
| Windows 10 or 11 (x64)                              | WinGet commands above, or the installer or Microsoft Store from [anarlog.so/download](https://anarlog.so/download)                                | Beta   |
| Debian 13, Ubuntu 24.04, or later (x64 or ARM64)    | Signed APT repository, [commands below](#apt-repository-debian-and-ubuntu), or the `.deb` from [anarlog.so/download](https://anarlog.so/download) | Beta   |
| Arch Linux (x64 or ARM64)                           | PKGBUILD, [commands below](#arch-linux)                                                                                                           | Beta   |
| Other Linux with glibc 2.39 or later (x64 or ARM64) | [Homebrew](#other-linux-distributions), or the AppImage from [anarlog.so/download](https://anarlog.so/download)                                   | Beta   |

The [desktop installation guide](https://docs.anarlog.so/desktop-installation) covers each option in more detail.

Every release, with a SHA-256 checksum for each build, is on [GitHub Releases](https://github.com/fastrepl/anarlog/releases/latest).

Live on-device transcription (Soniqo, Apple Speech) needs a supported Apple Silicon Mac. Built-in Whisper models also transcribe on your device on Apple Silicon, Windows, and Linux (on x86-64, a CPU with AVX2, FMA, F16C, and BMI2), in batches rather than live. On Intel Macs, use a local transcription server or a provider you choose.

### APT repository (Debian and Ubuntu)

For Debian 13, Ubuntu 24.04, or later. On older releases the package installs, but anarlog doesn't start.

```bash
sudo apt update && sudo apt install -y curl ca-certificates

sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://anarlog.so/apt/anarlog-archive-keyring.asc \
  | sudo tee /etc/apt/keyrings/anarlog.asc > /dev/null
sudo chmod a+r /etc/apt/keyrings/anarlog.asc

sudo tee /etc/apt/sources.list.d/anarlog.sources > /dev/null <<'EOF'
Types: deb
URIs: https://anarlog.so/apt
Suites: stable
Components: main
Signed-By: /etc/apt/keyrings/anarlog.asc
EOF

sudo apt update && sudo apt install anarlog
```

New releases then arrive through `apt upgrade`.

### Arch Linux

With `base-devel` installed, build the package from this repository's PKGBUILD:

```bash
mkdir -p anarlog-bin && cd anarlog-bin
curl -fsSLO https://raw.githubusercontent.com/fastrepl/anarlog/main/packaging/aur/anarlog-bin/PKGBUILD
makepkg -si
```

Run the same commands again to update.

### Other Linux distributions

With [Homebrew](https://brew.sh), the same command as on macOS installs the AppImage and adds it to your app menu:

```bash
brew install --cask anarlog
```

Next, [record your first meeting](https://docs.anarlog.so/quickstart).

## Why anarlog

- **No bot joins your call.** anarlog captures audio directly on your device. Nothing appears in the participant list.
- **Local when you choose it.** Built-in transcription models run on-device: live on supported Apple Silicon Macs, and Whisper in batches on Apple Silicon, Windows, and Linux. With a local model server such as Ollama or LM Studio, summaries and chat run on your computer too; if a signed-in chat uses web search, the search query goes to Anarlog's hosted service.
- **Your data, in a format you can read.** Notes and transcripts live in local SQLite, recordings are local files, and you can export Markdown whenever you want.
- **Bring your own AI.** Use your own API key with a supported provider, or any OpenAI-compatible local server.
- **Cloud is optional.** Local recording and notes don't require an account. Hosted AI, encrypted CloudSync, and sharing are Anarlog Pro features, and Anarlog Cloud runs in the US. CloudSync is on by default for Pro and starts once encryption setup finishes; you can turn it off in **Settings → Sync**.
- **MIT-licensed.** Fork it, audit it, or build it yourself.

## anarlog, Granola, and Otter

All three write AI meeting notes. They differ in where your meetings are stored and processed, and in whether you can read the code.

**Bot in the call**

- **anarlog:** None. It captures your device audio
- **Granola:** None. It captures device audio for real-time transcription and doesn't keep a recording
- **Otter:** Optional. Otter Notetaker joins Zoom, Google Meet, or Teams as a visible guest; the desktop app records without it

**Where meetings live**

- **anarlog:** Local SQLite on your computer
- **Granola:** Your Granola account, on AWS in the US, with a local cache for offline viewing
- **Otter:** Your Otter workspace, hosted on AWS

**Transcription and AI**

- **anarlog:** Your choice: on-device models, a local server, your own API key, or optional Anarlog Cloud (US)
- **Granola:** Granola's cloud. Bring-your-own models aren't available
- **Otter:** Otter's cloud. Desktop and offline recordings upload for transcription

**Source code**

- **anarlog:** MIT-licensed, on GitHub
- **Granola:** No open-source license listed
- **Otter:** No open-source license listed

They're ahead of anarlog in places: Otter Notetaker can attend a call you skip, Granola runs a managed workspace for shared, AI-enhanced notes, and both have SOC 2 Type II reports. anarlog claims no SOC 2, ISO 27001, or HIPAA, and its optional cloud runs in the US.

Vendor details were checked against their public pages in December 2026: Granola [security](https://www.granola.ai/security), [transcription](https://docs.granola.ai/help-center/taking-notes/transcription), and [data FAQ](https://docs.granola.ai/help-center/consent-security-privacy/security-privacy-data-faqs); Otter [Notetaker](https://help.otter.ai/hc/en-us/articles/4425393298327-Otter-Notetaker-Overview), [desktop app](https://help.otter.ai/hc/en-us/articles/35973988280215-Otter-Desktop-App-Mac-Windows), [offline recording](https://help.otter.ai/hc/en-us/articles/44008744581271-Record-with-Otter-offline-or-without-an-internet-connection), and [privacy and security](https://otter.ai/privacy-security). The full comparisons are [anarlog vs Granola](https://anarlog.so/blog/anarlog-vs-granola/) and [anarlog vs Otter](https://anarlog.so/blog/anarlog-vs-otter/).

## Anarlog 2.0: rebuilt in GPUI

Anarlog 2.0 replaces the Tauri and system WebView shell with a native Rust UI built on [GPUI](https://www.gpui.rs/). Your notes stay in the same local SQLite database. On macOS, compared with 1.4.35:

| Measurement (macOS)           | 1.4.35     | 2.0      |
| ----------------------------- | ---------- | -------- |
| Cold launch (5,000-note list) | 4,404.8 ms | 248.7 ms |
| Idle memory (window visible)  | 985.1 MiB  | 52.2 MiB |

Linux and Windows results, the test fixture, and caveats are in [Rebuilding Anarlog in GPUI](https://anarlog.so/blog/rebuilding-anarlog-in-gpui/). Release notes live in the [changelog](https://anarlog.so/changelog).

## What runs where

| Part of the workflow         | Where it happens                                                                                                                                                                                                                                                                                                                                                                                                           |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Audio capture and recording  | Your device                                                                                                                                                                                                                                                                                                                                                                                                                |
| Transcription                | Your device with an on-device model or local server, or the provider you select                                                                                                                                                                                                                                                                                                                                            |
| Notes and transcript storage | Local SQLite plus local files                                                                                                                                                                                                                                                                                                                                                                                              |
| AI summaries and chat        | Your choice: local model, your own API key, or optional Anarlog Cloud (US)                                                                                                                                                                                                                                                                                                                                                 |
| Sync                         | Local only without Pro. With Pro, CloudSync is on by default and starts once encryption setup finishes; turn it off in **Settings → Sync**                                                                                                                                                                                                                                                                       |
| Sharing                      | Only when you share, or set a folder to share new notes. A note share sends the title, meeting time, participants, and summary, keeps the summary updated while shared, and adds the recording only if you turn on **Share audio**. A folder share sends its instructions and every note inside it (the summary, or the note text when there is none), without recordings. See [Sharing](https://docs.anarlog.so/sharing). |

## How AI works

anarlog keeps audio transcription separate from the language model used for summaries and chat. You can change either one without changing the other.

| Stage                                       | App setting                 | Anarlog Cloud (optional, runs in the US)                                                                                                                                     | Local or bring your own                                                                                                                                                |
| ------------------------------------------- | --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Audio → transcript                          | **AI → Transcription**      | Managed **Pro (Cloud)** prefers Soniox 6 for live and batch transcription, with Deepgram Nova 3 as primary fallback and other eligible fallbacks based on language and mode. | Soniqo or Apple Speech (live) on supported Apple Silicon Macs, Whisper (batch) on Apple Silicon, Windows, and Linux, or your selected transcription provider and model |
| Transcript + memo → summary, title, or chat | **AI → Summaries and chat** | Managed **Auto** (also shown as Pro (Cloud)) currently uses the latest Claude Sonnet alias through OpenRouter.                                                               | Your selected API, subscription, OpenAI-compatible server such as Ollama, or eligible Apple Intelligence                                                               |

Your selected provider and model, or the managed route, are always visible under **Settings → Voice** and **Settings → Intelligence**. Read [Models and providers](https://docs.anarlog.so/models-and-providers) for the current routes, local model list, and privacy boundaries.

## CLI and MCP

The `anarlog` command is a CLI and a local MCP server in one executable. It reads the desktop app's local database, so agents can search and read your meetings without a cloud account. Install it from **Settings → Integrations** (under **Advanced**, then **CLI & MCP**) in direct-download builds of the desktop app. The Mac App Store build doesn't include it, so build it from source there:

```bash
cargo install --locked --path apps/cli
anarlog --version
```

To connect an MCP client over stdio:

```json
{
  "mcpServers": {
    "anarlog": {
      "command": "anarlog",
      "args": ["mcp"]
    }
  }
}
```

The local server opens no port and sends no meeting data to Anarlog's servers. See [CLI installation](https://docs.anarlog.so/installation) and [MCP for agents](https://docs.anarlog.so/agents/mcp).

## Bug reports and feedback

Report bugs in [GitHub Issues](https://github.com/fastrepl/anarlog/issues), and include your operating system and Anarlog version. Ask questions and share ideas in [GitHub Discussions](https://github.com/fastrepl/anarlog/discussions), or join us on [Discord](https://anarlog.so/discord).

Please report security vulnerabilities privately through [GitHub private vulnerability reporting](https://github.com/fastrepl/anarlog/security/advisories/new), not in a public issue. See [SECURITY.md](SECURITY.md).

## Repository map

| Path                | What lives there                                                                       |
| ------------------- | -------------------------------------------------------------------------------------- |
| `apps/desktop`      | Native Rust desktop app built on GPUI                                                  |
| `apps/web`          | anarlog.so website, account portal, and shared-note pages; not the desktop notepad     |
| `apps/api`          | Optional hosted services for AI, sync, sharing, and integrations                       |
| `apps/cli`          | Local CLI and MCP server                                                               |
| `apps/mobile`       | iOS and Android client source                                                          |
| `apps/stripe`       | Billing integration                                                                    |
| `apps/watch/apple`  | watchOS companion source built with the mobile app                                     |
| `crates/*`          | Rust libraries for audio capture, transcription, diarization, storage, and services    |
| `packages/*`        | Shared TypeScript packages for the editor, mobile DB runtime, Supabase helpers, and UI |
| `supabase/`         | Hosted authentication, sharing, sync, billing, and Cloud API data                      |
| `skills/anarlog`    | Published agent skill for the CLI and MCP server                                       |
| `enterprise/`       | Source-visible enterprise components, commercially licensed                            |

## Local development

The local-first desktop app and website start without secrets. Hosted AI, CloudSync, authentication, billing, and connected integrations need their optional local services and configuration.

You need Node.js 22 or later, pnpm 11.1.1, Rust (`rust-toolchain.toml` for the root workspace and `apps/desktop/rust-toolchain.toml` for the desktop app), and [process-compose](https://f1bonacc1.github.io/process-compose/installation/) 1.122.0 or later (`brew install process-compose` on macOS). Apple Silicon Macs also need Xcode with its Metal Toolchain component to compile the MLX shader library (Xcode 26 and later: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer xcodebuild -downloadComponent MetalToolchain`); the Command Line Tools alone are not enough. On Debian or Ubuntu, the repository can install the required toolchains and system packages:

```bash
bash scripts/setup-linux.sh
```

Install the workspace and start the app you want to work on:

```bash
pnpm install --frozen-lockfile
pnpm dev:desktop
# or
pnpm dev:web
```

Process Compose builds shared UI first, manages the app processes, and saves logs under `.process-compose/`. Use `pnpm dev` for the combined desktop, web, API, and local Supabase stack after configuring the optional backend.

Read [CONTRIBUTING.md](CONTRIBUTING.md) for backend setup, process controls, validation commands, code ownership, and the contribution workflow. Ask [DeepWiki](https://deepwiki.com/fastrepl/anarlog) for a code-indexed explanation of a subsystem.

## Name history

**anarlog** started as **Hyprnote**, then briefly used the **char** name.

Fastrepl now builds two products. **anarlog** is Fastrepl's open-source, local-first meeting notetaker, actively developed and commercially supported for teams and enterprises: an MIT-licensed community client plus commercially licensed enterprise controls and customer-hosted capture (see [Enterprise](https://anarlog.so/enterprise) and [EU & GDPR](https://anarlog.so/eu)). **[char](https://char.com)** is Fastrepl's separate AI todo notepad.

The community application stays MIT-licensed, forkable, buildable from source, and built for local notes you control.

If you came here from Granola, welcome. If you came here from Hyprnote, welcome back.

Either way, it's yours.

## Contributing

Pull requests and docs fixes are welcome.

- Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.
- Report bugs in [GitHub Issues](https://github.com/fastrepl/anarlog/issues), and ask questions or share ideas in [GitHub Discussions](https://github.com/fastrepl/anarlog/discussions).
- Join the community on Discord or [r/anarlog](https://www.reddit.com/r/anarlog/).

Contributions outside `enterprise/` are distributed under the MIT license.

## License

- Community application: [MIT](LICENSE)
- Enterprise components: [commercial](LICENSE.enterprise)
- Full boundary: [LICENSING.md](LICENSING.md)

Maintained by [fastrepl](https://github.com/fastrepl).

## Contributors

<a href="https://github.com/fastrepl/anarlog/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=fastrepl/anarlog" alt="Contributors" />
</a>
