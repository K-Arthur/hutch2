# Hutch Voice — Third-Party Notices

`hutch-voice` pins exact upstream versions and wraps them behind the
Hutch-native traits in `voice/src/engine.rs` and `voice/src/audio.rs`. Upstream
license texts are preserved in `voice/licenses/`.

## Rust crates (pinned)

| Crate | Version | License | Upstream | Role |
|---|---|---|---|---|
| `sherpa-onnx` | `=2.0.4` | Apache-2.0 | <https://github.com/k2-fsa/sherpa-onnx> | Streaming ASR (`OnlineRecognizer`) and Kokoro TTS (`OfflineTts` streaming callback) |
| `earshot` | `=2.0.0` | MIT OR Apache-2.0 | <https://github.com/pykeio/earshot> | Streaming 16 kHz VAD and barge-in gate |
| `cpal` | `=0.18.2` | Apache-2.0 | <https://github.com/RustAudio/cpal> | Cross-platform audio device enumeration, capture and playback |
| `rubato` | `=5.1.1` | MIT OR Apache-2.0 | <https://github.com/HEnquist/rubato> | Streaming sample-rate conversion |
| `decibri-aec` | `=0.2.0` | Apache-2.0 | <https://github.com/decibri/decibri-aec> | Pure-Rust 16 kHz acoustic echo cancellation |

License texts:

- `voice/licenses/sherpa-onnx-LICENSE.txt`
- `voice/licenses/earshot-LICENSE-MIT.txt`, `voice/licenses/earshot-LICENSE-APACHE.txt`
  (the `earshot` crate package ships source only; its Cargo manifest declares
  `MIT OR Apache-2.0` and these are the matching standard texts)
- `voice/licenses/cpal-LICENSE.txt`
- `voice/licenses/rubato-LICENSE-MIT.txt`, `voice/licenses/rubato-LICENSE-APACHE.txt`
- `voice/licenses/decibri-aec-LICENSE.txt`

`serde` (MIT OR Apache-2.0) and `serde_json` (MIT OR Apache-2.0) are also used
by the host protocol; they were already declared for the desktop shell.

## Prebuilt native archive

`sherpa-onnx-sys 2.0.4` links a pinned prebuilt static library archive:

- File: `sherpa-onnx-v2.0.4-linux-x64-static-lib.tar.bz2`
- Source: <https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-linux-x64-static-lib.tar.bz2>
- SHA-256: `26b2dcc7d07885bf3d0662c656bd6f8bdd24f83dad024fead68b1571aba052ed`
- Set `SHERPA_ONNX_ARCHIVE_DIR` to a pre-downloaded archive directory to keep
  builds offline and reproducible.

## Models (opt-in download, pinned in `voice/models.lock.json`)

Model weights are never fetched at daemon boot or without an explicit install
request. The manifest pins size, SHA-256, source URL and license per model;
installs verify size and digest before extraction and keep upstream
`LICENSE`/`README` files inside the installed model directory.

| Model id | Kind | Revision | License | Bytes | SHA-256 |
|---|---|---|---|---|---|
| `asr-streaming-zipformer-en-2023-06-26` | asr | 2023-06-26 | Apache-2.0 | 310,414,022 | `639e25b578e9e997131402199419c13a941f8e4e198e2da1ce57dbf5cf401282` |
| `tts-kokoro-int8-multi-lang-v1_1` | tts | v1_1 | Apache-2.0 | 147,052,523 | `259c9c8bc906d6078e4e0570421885dabb68b539c2f970fcbb890a58eeaf3e9c` |

Sources: `https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models` and
`https://github.com/k2-fsa/sherpa-onnx/releases/tag/tts-models`.
