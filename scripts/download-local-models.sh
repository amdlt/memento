#!/usr/bin/env bash
set -euo pipefail

# Downloads the local on-device AI models for Anarlog Local (Apple Silicon 16 GB edition):
#   1. Whisper Large-v3-Turbo Q8_0 (~834 MB) — bilingual EN/FR code-switching STT
#   2. Qwen 2.5 3B Instruct Q4_K_M (~2.0 GB) — fast bilingual EN/FR Granola-style note merger
#      (Pass --7b to also download Qwen 2.5 7B Instruct Q4_K_M, ~4.36 GB)

PROFILE_DIR="${ANARLOG_PROFILE_DIR:-$HOME/.anarlog-gpui-sandbox}"
STT_DIR="$PROFILE_DIR/models/stt"
LLM_DIR="$PROFILE_DIR/models/llm"

mkdir -p "$STT_DIR" "$LLM_DIR"

download_verified() {
  local label="$1"
  local url="$2"
  local dest="$3"
  local expected_bytes="$4"

  if [[ -f "$dest" ]]; then
    local actual_bytes
    actual_bytes=$(stat -f%z "$dest" 2>/dev/null || stat -c%s "$dest")
    if [[ "$actual_bytes" == "$expected_bytes" ]]; then
      echo "✓ $label already downloaded ($dest)"
      return 0
    fi
    echo "Resuming/replacing incomplete $label ($actual_bytes / $expected_bytes bytes)..."
  else
    echo "Downloading $label..."
  fi

  local part="${dest}.part"
  local attempt=1
  while [[ $attempt -le 6 ]]; do
    if curl --http1.1 -fL -C - --retry 5 --retry-delay 2 --retry-connrefused --progress-bar "$url" -o "$part"; then
      break
    fi
    echo "Transient network interruption (attempt $attempt/6); resuming in 2s..."
    sleep 2
    attempt=$((attempt + 1))
  done
  local downloaded_bytes
  downloaded_bytes=$(stat -f%z "$part" 2>/dev/null || stat -c%s "$part")
  if [[ "$downloaded_bytes" != "$expected_bytes" ]]; then
    echo "✗ Size mismatch for $label: expected $expected_bytes bytes, got $downloaded_bytes" >&2
    exit 1
  fi
  mv "$part" "$dest"
  echo "✓ Installed $label -> $dest"
}

echo "=== Setting up Anarlog Local AI Models in $PROFILE_DIR/models ==="

download_verified \
  "Whisper Large-v3-Turbo Q8_0 (Bilingual EN/FR Speech-to-Text, 834 MB)" \
  "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin" \
  "$STT_DIR/ggml-large-v3-turbo-q8_0.bin" \
  "874188075"

download_verified \
  "Qwen 2.5 3B Instruct Q4_K_M (Bilingual EN/FR Note Merger, 2.0 GB)" \
  "https://huggingface.co/Qwen/Qwen2.5-3B-Instruct-GGUF/resolve/main/qwen2.5-3b-instruct-q4_k_m.gguf" \
  "$LLM_DIR/qwen2.5-3b-instruct-q4_k_m.gguf" \
  "2104932768"

if [[ "${1:-}" == "--7b" ]]; then
  download_verified \
    "Qwen 2.5 7B Instruct Q4_K_M (Bilingual EN/FR Flagship Note Merger, 4.36 GB)" \
    "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/main/Qwen2.5-7B-Instruct-Q4_K_M.gguf" \
    "$LLM_DIR/Qwen2.5-7B-Instruct-Q4_K_M.gguf" \
    "4683074240"
fi

echo ""
echo "All local AI models are ready. 100% of audio, speaker diarization, and summaries run on your Mac."
