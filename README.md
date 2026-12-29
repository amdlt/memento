<div align="center">

<img width="110" src="apps/desktop/packaging/icons/stable/128x128@2x.png" alt="Memento icon" />

<h1>Memento</h1>

<p><b>A 100% local, pure-MIT macOS AI notepad &amp; meeting recorder — Apple Notes speed + Granola-style bilingual (EN/FR) call synthesis on Apple Silicon.</b></p>

<p>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT%20(100%25)-black" alt="Pure MIT license" /></a>
  <img src="https://img.shields.io/badge/platform-macOS%20Apple%20Silicon-111111" alt="macOS Apple Silicon" />
  <img src="https://img.shields.io/badge/cloud-zero%20%2F%20offline-2ea44f" alt="100% local" />
</p>

<p><i>Open-source fork of <a href="https://github.com/fastrepl/anarlog">fastrepl/anarlog</a> with all cloud, SaaS paywall, and non-MIT enterprise modules removed.</i></p>

</div>

---

## Why Memento?

**Memento** combines an everyday native macOS scratchpad (**Apple Notes / OneNote speed in Rust + GPUI**) with a **bot-free, 100% on-device AI meeting recorder** tuned for **16 GB Apple Silicon Macs** (macOS 14.2+ / 15 Sequoia+):

- **3-Pane Apple Notes Workspace:**
  1. **Left Sidebar:** Quick actions (`New Note ⌘N`, `Search ⌘K`, `All Notes`, `Inbox`, `Pinned`, `Open Action Items`, `Ask My Notes ⌘J`), nested user folders, `Templates`, and `Settings`.
  2. **Middle Note List + Universal Search (`⌘K`):** Instant local Tantivy `multilang` search across Unified Notes, Raw Free-Hand Notes, and Spoken Transcripts—with `[Note]`, `[Summary]`, and `[Transcript · Marie @ 14:18]` hit badges that jump straight to the exact spoken moment.
  3. **Unified Living Note Canvas:** One clean, directly editable page by default (`⌘N` creates a free-hand note anytime, with or without a call).
- **Collapsible `[Sources]` Verification Drawer:**
  - Every AI-enriched bullet carries a clickable **`[14:18 · Marie]`** source chip (`#t=14:18`).
  - Clicking any chip (or **`Sources`** in the header) slides open the right-hand drawer (`Transcript` + audio scrubber | untouched `Raw Notes` | `AI Pass` with `Auto | EN | FR`, `Re-boost`, Version History, and 1-click custom Templates) and plays back the exact audio moment. Press `Esc` or `×` to collapse back to a clean single sheet.
- **Smart Agenda Attach & Subtle Meeting Detection:**
  - Watches microphone activation across Zoom, Google Meet, Microsoft Teams, Slack, and FaceTime (`8s` threshold)—never sending a bot into the call.
  - If you already have an unrecorded pre-call agenda note open (even while Zoom is focused!), the primary 1-click action offers **`Record into "<Current Note>"`** alongside **`New Note`**.
- **Quiet Capture Budget for 16 GB Unified Memory:**
  - Records crash-safe dual-track audio (`Track 0 = Your Mic`, `Track 1 = System Audio` with echo bleed suppression) using **0 MB of AI model weights in RAM during the call**—zero fan noise, zero video-call stutter.
  - Sequentially runs **Whisper STT → CoreML Speaker Diarization → Local LLM Merge** when you press **Stop**, then unloads models from memory.
- **Bilingual English ↔ French Speech & Adaptive Note Merge:**
  - On-device **`whisper-large-v3-turbo` (`Q8_0` on Metal)** with pause-valley sub-windowing for mid-call EN↔FR code-switching and UTF-8 token-reassembled word timestamps.
  - Local **`Qwen 2.5 Instruct` (`3B` default / `7B` optional)** via auto-managed `llama-server` on Metal uses your rough headings/bullets as the structural backbone (or falls back to *Key Takeaways · Decisions · Next Steps* checkboxes if you typed nothing), outputting in the language of your notes with a 1-click **`Auto | EN | FR`** toggle.
- **Multi-Speaker CoreML Diarization & Local Voiceprint Memory:**
  - Separates `You` + `Speaker 1, Speaker 2, Speaker 3…` on remote audio via `pyannote-local` on Apple CoreML (and automatically switches to full room mic diarization for in-person meetings).
  - Renaming `Speaker 1` → `Marie` saves her voiceprint locally in SQLite (no Keychain popups), suggests **`Marie (?) ✓`** for 1-click confirmation on future calls, and propagates renames across both the Transcript and Unified Note (`[14:18 · Speaker 1]` → `[14:18 · Marie]`).
- **Dual Storage: Live Finder Markdown Mirror & 30-Day Audio Cleanup:**
  - Instant SQLite + Tantivy speed **plus** automatic live `.md` mirroring to `~/Documents/Memento/<Folder>/<Title>.md` (with YAML frontmatter and a collapsible `<details>` Sources block containing your untouched Raw Notes and Transcript).
  - Audio recordings default to **30-day retention** (`oneMonth`), auto-cleaning old audio files while keeping Unified Notes, Raw Notes, and Transcripts forever.

---

## Architecture

```mermaid
flowchart LR
    Capture["Quiet Dual-Track Capture<br/>Mic + System Audio (<100 MB RAM)"] -->|On Stop| STT["Whisper Large-v3-Turbo (Q8_0)<br/>Metal · Bilingual EN/FR"]
    STT --> Diar["Pyannote + WeSpeaker CoreML<br/>Multi-Speaker + SQLite Voiceprints"]
    Diar --> Merge["Qwen 2.5 Instruct (llama.cpp Metal)<br/>Backbone Merge + [MM:SS · Speaker] Chips"]
    Merge --> Store["SQLite + Tantivy Multilang<br/>+ Live ~/Documents/Memento/*.md Mirror"]
```

---

## Quickstart on macOS (Apple Silicon)

### Requirements
- Apple Silicon Mac (`M1` / `M2` / `M3` / `M4`, 16 GB+ Unified Memory recommended)
- macOS 14.2+ (Sonoma) or macOS 15+ (Sequoia)
- Xcode Command Line Tools + Homebrew

### Build & Run

```bash
# 1. Install local Metal LLM server & build tools
brew install llama.cpp cmake pkgconf rustup
rustup toolchain install 1.98.1

# 2. Download local on-device AI models (~2.8 GB total: Whisper Large-v3-Turbo + Qwen 2.5 3B)
bash scripts/download-local-models.sh        # pass --7b to also fetch Qwen 2.5 7B Instruct

# 3. Build & package native signed Memento.app bundle (`~/Applications/Memento.app`)
cd apps/desktop
export SDKROOT="$(xcrun --show-sdk-path)"
export CMAKE_OSX_SYSROOT="$SDKROOT"
export CPLUS_INCLUDE_PATH="$SDKROOT/usr/include/c++/v1"
export CXXFLAGS="-isystem $SDKROOT/usr/include/c++/v1"
cargo build --locked
cd ../..

python3 scripts/package-local-macos-app.py
open "$HOME/Applications/Memento.app"
```

---

## Privacy & License

- **100% Pure [MIT License](LICENSE).** All proprietary `enterprise/` modules, cloud sync endpoints, paywall locks, and analytics/crash telemetry from upstream have been removed (enforced in CI via `.github/scripts/check_license_boundary.py`).
- **Zero Cloud Calls:** Audio, transcripts, voiceprints, embeddings, and notes never leave your Mac.
- **Credits:** Built upon the open-source Rust + GPUI foundation created by the [fastrepl/anarlog](https://github.com/fastrepl/anarlog) team, [`whisper.cpp`](https://github.com/ggml-org/whisper.cpp), [`llama.cpp`](https://github.com/ggml-org/llama.cpp), and [`pyannote`](https://github.com/pyannote/pyannote-audio).
