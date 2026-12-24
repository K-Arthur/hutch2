# Hutch Media — Third-Party Notices

`hutch-media` is a first-party Hutch workspace crate. It compiles non-destructive
timeline documents into argv-only subprocess invocations of a pinned FFmpeg
binary and optional local `whisper.cpp` CLI. No upstream source is linked into
the binary and no upstream binary is redistributed by this repository.

Pinned versions, git tags, commits and verified operator-build hashes live in
`media/upstream.lock.json`. Each `commit` is the peeled commit SHA of the tag (re-checked
against GitHub on 2026-12-24); where an annotated tag object differs it is kept as
`tag_object`. License texts are preserved under `media/licenses/`.

| Upstream | Pin | License | Role |
|---|---|---|---|
| [FFmpeg](https://github.com/FFmpeg/FFmpeg) | `n9.1` (`74e4393595cf2b5857f0da925c4e0dd74ea306e5`) | LGPL-2.1-or-later core; GPL-2.0-or-later only for `--enable-gpl` builds | Render/transcode/probe/cut/concat/loudness/thumbnail engine, invoked as a child process |
| [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO) | `v0.18.0` (`209d72343bec4487a3b518fea7d7955da5765af3`) | Apache-2.0 | OTIO-compatible timeline schema subset and `.otio` import/export mapping |
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp) | `v1.9.6` (`96ec4d9823e9d0211944172da35f9f29134af990`) | MIT | Optional external `whisper-cli` for word timestamps |
| [auto-editor](https://github.com/WyattBlue/auto-editor) | `31.13.0` (`c2a1c6216f7b5863e14334d9d8e21ce7410e501a`) | Unlicense | Reference for silence/motion cut heuristics; not bundled or invoked |
| [libass](https://github.com/libass/libass) | `0.17.5` (`4a05d8127f525943ebf45fdc6497c9e665947f0d`) | ISC | ASS/SSA caption rendering inside FFmpeg's `subtitles` filter |

## FFmpeg distribution policy

- Every FFmpeg invocation uses an explicit argv array (never a shell), passes
  local files only and pins the expected `n9.1` version. A strict pin check also
  matches the binary SHA-256 against a verified build entry in
  `media/upstream.lock.json` (both `ffmpeg` and `ffprobe`).
- A distributed Hutch build must ship an LGPL FFmpeg build (`--disable-gpl`),
  hardware encoders where available and permissive CPU encoders. The verified
  build listed in this repository's lock file is an operator-supplied system
  binary on the development host; it is GPL-enabled and is neither bundled nor
  redistributed. Codec patent licensing remains a separate review item.
- Hardware encoder probes are advisory: every hardware attempt is verified with
  `ffprobe` and deterministically falls back to the tuned CPU encoder.

## Rust crates

`hutch-media` uses `serde`, `serde_json` and `sha2` for its typed protocol and
binary pin hashing; all three are already declared in `docs/dependencies.md`.
No new third-party crate is added by this crate.
