# Changelog

All notable changes to **Local Live Subtitles** are documented in this file.

## [v0.2.0] - 2026-12-02

### Cloud Transcription & Model Catalogs
- Added cloud transcription provider support for **Google Gemini** (Live & Generate), **Soniox**, and **ElevenLabs** realtime speech-to-text, alongside **Test Connection** validation for provider API keys in **Settings**.
- Added a desktop **Network** activity log with request timings, error summaries, and **Copy Log** export for troubleshooting provider requests.
- Added Hugging Face URL model inspection (**Check** + **Add to List**) and **Add a model by filename** custom GGML model management in **Settings → Model List**.

### Unified ASR & Translation Dropdowns
- Replaced separate ASR provider and cloud model selectors with a single searchable, provider-grouped **ASR Model** custom dropdown (**Local** first, cloud providers and models sorted A–Z) positioned at the top of the **Model** tab.
- Added a searchable **Translation Model** custom dropdown (`Disabled`, `Built-in ASR` direct S2TT when supported by the active ASR model, and `Hy-MT3 (1.8B)`) that unlocks translating Whisper Large v3 and non-translate-only Gemini models into any supported target language.
- Hid local **Speech Detection** and **Endpoint Detection** controls automatically when using cloud-endpointed providers (Soniox and ElevenLabs).

### On-Demand Runners & Faster Auto-Downloads
- Introduced shared on-demand **Model Runners** (`llama.cpp` and `ONNX Runtime`) managed in **Settings → Model Runners**, switching `ort` and `parakeet-rs` to dynamic loading (`load-dynamic`) for a smaller native server binary.
- Replaced per-component Download buttons on the **Model** tab with automatic one-click downloads when starting subtitles, complete with **Cancel** support.
- Upgraded file downloads to a 4-connection parallel HTTP Range manager for assets ≥ 16 MiB, with automatic single-stream fallback and partial-file cleanup on cancellation.

### Subtitle Display & Pipeline Controls
- Added configurable **Max Rows** (`1–5`) and **Row Duration** (`1–15s`) numeric inputs in **Display → Subtitle Style** with per-row expiry timers.
- Added selectable **Speech Detection** (`Silero VAD v5`, `RMS Energy`), **Endpoint Detection** (`Silence Pause (Balanced)`, `Silence Pause (Fast)`, `Fixed Window (3s)`), and streaming **Diarization Model** (`Nemotron-3 Sortformer`) controls.

---

## [v0.1.0] - 2026-11-24

- Initial release featuring 100% local tab audio capture and Vulkan/Metal Whisper GPU transcription, direct speech-to-English translation (S2TT), embedded `lindera` Japanese furigana annotations, optional ONNX speaker diarization, customizable subtitle overlay styling, and multi-platform release workflows.
