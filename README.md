# Local Live Subtitles

Real-time speech transcription and translation subtitles captured directly from browser tab audio. The Chrome extension works with a native Rust server for local GPU inference or optional cloud transcription.

> **Browser Compatibility:** Currently **mainly tested on Google Chrome**. Other Chromium-based browsers that support Manifest V3 `tabCapture` and `offscreen` documents may work, though they are not actively tested.

## Features

- **100% Local GPU Inference:** Captures active tab audio at 16 kHz and transcribes locally on Vulkan (Linux/Windows) or Metal (macOS).
- **Unified ASR Model Selection:** Searchable, provider-grouped **ASR Model** dropdown (**Local** first, cloud models sorted A–Z). Use Whisper Large v3 (default), Kotoba Whisper v2.2 (Japanese), or import Hugging Face / local `.bin` models in **Settings → Model List**; optionally connect your own API key for **Google Gemini**, **Soniox**, or **ElevenLabs**.
- **Flexible Translation (`Translation Model`):** Choose `Disabled` (transcribe only), `Built-in ASR` (direct English translation on Whisper Large v3, or multi-language direct S2TT on supported Gemini models), or `Hy-MT3 (1.8B)` (local GGUF translator via `llama.cpp`) to translate any local or cloud ASR model—including Whisper Large v3—into any supported target language.
- **Japanese Furigana:** Automatic kanji reading annotations powered by embedded `lindera` (IPADIC).
- **Speech Pipeline & Speaker Diarization:** Configurable **Speech Detection** (`Silero VAD v5` or `RMS Energy`), **Endpoint Detection** (`Silence Pause` or `Fixed Window`), and optional streaming **Diarization Model** (`Nemotron-3 Sortformer`) with stacked multi-speaker subtitle rows.
- **On-Demand Runners & Auto-Downloads:** Missing models and runtimes (**Model Runners**: `llama.cpp` and `ONNX Runtime`, manageable in **Settings → Model Runners**) download automatically on first start via parallel HTTP Range requests with live progress, `MB/s` speed, and **Cancel** support.
- **Customizable Overlay:** Adjust font size, colors, background opacity, **Max Rows** (`1–5`), and **Row Duration** (`1–15s`) in **Display → Subtitle Style**.

---

## Quick Setup (Prebuilt Releases)

Download the Chrome extension zip and the desktop server archive for your OS from the [**Releases**](https://github.com/Ghalistan/local-live-subtitles/releases) page:

### 1. Start the Native Desktop Server

- **Linux (`local-live-subtitles-server-v*-linux-x86_64.tar.gz`):**
  ```bash
  tar -xzf local-live-subtitles-server-v0.2.0-linux-x86_64.tar.gz
  ./live-subtitles-native
  ```
  Starts in the background with a system tray icon (`Show / Hide`, `Clear History`, `Quit`) listening on `ws://127.0.0.1:8765`.
- **macOS (`local-live-subtitles-server-v*-macos-arm64.tar.gz`):**
  ```bash
  tar -xzf local-live-subtitles-server-v0.2.0-macos-arm64.tar.gz
  ./live-subtitles-native
  ```
- **Windows (`local-live-subtitles-server-v*-windows-x86_64.zip`):**
  Unzip the archive and run `live-subtitles-native.exe`.

> **Options:** Pass `--headless` to run without opening a desktop UI window. Override the default WebSocket bind address (`127.0.0.1:8765`) via `LIVE_SUBTITLES_ADDR` or in the desktop **Settings** panel (and match the Listen Port in the extension's **Settings** tab). Override model storage (`~/.cache/live-subtitles`) via `LIVE_SUBTITLES_CACHE_DIR`.

### 2. Install the Chrome Extension

1. Download and unzip `local-live-subtitles-extension-v*-chrome.zip` into a permanent folder.
2. Open Chrome and navigate to `chrome://extensions`.
3. Enable **Developer mode** (top right).
4. Click **Load unpacked** and select the unzipped extension folder.

### 3. Capture Live Subtitles

1. Open a tab with audio (e.g., YouTube or Twitch) and click the **Local Live Subtitles** extension icon.
2. Confirm the native server is online and choose an **ASR Model** from the searchable dropdown. For local models, adjust the **Quantization** slider if desired. For cloud models (**Google Gemini**, **Soniox**, or **ElevenLabs**), open **Settings → Cloud Provider API Keys**, add your API key, and use **Test Connection** to verify it.
3. Choose the **Spoken Language**, optional **Diarization Model**, and **Translation Model** (`Disabled`, `Built-in ASR`, or `Hy-MT3 (1.8B)` + **Target Language**), then click **Start Subtitles on Active Tab**. Any missing model weights or runners (`llama.cpp`, `ONNX Runtime`) download automatically on first start (with **Cancel** support).

When a provider connection fails, open **Network** in the desktop app and retry **Test Connection** from the extension. The log shows recent requests, outcomes, and timings. **Copy Log** copies those details for troubleshooting.

---

## Build from Source

### Prerequisites

- **Rust** (stable toolchain) & **CMake**
- **Bun** (`>= 1.2`)
- **Windows:** LunarG Vulkan SDK (`VULKAN_SDK`), LLVM (`LIBCLANG_PATH`), and MSVC Build Tools
- **macOS:** Xcode Command Line Tools (Metal enabled automatically)
- **Linux:** a C/C++ toolchain, CMake, pkg-config, libclang, the Vulkan **headers + loader**, `glslc`, and X11/Wayland/GTK3/DBus/OpenSSL dev headers:

```bash
# Debian / Ubuntu
sudo apt-get install -y build-essential cmake pkg-config libclang-dev libvulkan-dev glslc \
  libx11-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libwayland-dev \
  libgtk-3-dev libssl-dev libdbus-1-dev

# Arch / Manjaro / CachyOS
sudo pacman -S --needed base-devel cmake pkgconf clang vulkan-headers vulkan-icd-loader shaderc \
  libx11 libxcb libxkbcommon wayland gtk3 openssl dbus

# Fedora
sudo dnf install -y gcc-c++ cmake pkgconf-pkg-config clang-devel vulkan-headers vulkan-loader-devel glslc \
  libX11-devel libxcb-devel libxkbcommon-devel wayland-devel gtk3-devel openssl-devel dbus-devel
```

> Having a Vulkan *driver* installed is not enough — the build needs the Vulkan **headers**
> (`vulkan-headers` on Arch/Fedora, `libvulkan-dev` on Debian/Ubuntu). Without them the
> `whisper-rs-sys` build fails with `Could NOT find Vulkan (missing: Vulkan_INCLUDE_DIR)`.

### Commands

```bash
# 1. Start the native GPU server
cargo run --release --manifest-path native/Cargo.toml

# 2. Install, test, and build the Chrome extension
bun install --cwd extension
bun --cwd extension test
bun --cwd extension build   # outputs to extension/.output/chrome-mv3/
```

> Note: `install` must come before `--cwd` — `bun --cwd extension install` looks for a
> package.json *script* named `install` and fails with `Script not found "install"`.

Load `extension/.output/chrome-mv3/` via `chrome://extensions` → **Load unpacked**.

---

## License

This project's source code is licensed under the [MIT License](LICENSE).

AI models and runtimes downloaded on demand at runtime (including OpenAI Whisper GGML weights, Kotoba-Whisper, Hy-MT3 GGUF weights, Silero VAD, NVIDIA Nemotron-3 Diarization ONNX, llama.cpp, and ONNX Runtime) are subject to their respective upstream licenses.
