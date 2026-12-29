# Hutch Daemon — Third-Party Notices

`hutch-daemon` links only first-party workspace crates and the direct crates
declared in [`docs/dependencies.md`](../docs/dependencies.md). Upstream engines
and the media crate's pins are documented in
[`media/THIRD_PARTY_NOTICES.md`](../media/THIRD_PARTY_NOTICES.md); voice crates,
models and native archives are documented in
[`voice/THIRD_PARTY_NOTICES.md`](../voice/THIRD_PARTY_NOTICES.md).

## Creator Studio protocol references

The social publishing adapters in `src/studio/publisher/` are first-party,
stateless direct-REST implementations behind `SocialPublisher`. No source code,
binary, model or asset from these projects is vendored, linked or redistributed;
they are cited for documented protocol behaviour and were verified on
2026-12-24.

| Upstream | URL | License | Role |
|---|---|---|---|
| `porjo/youtubeuploader` | https://github.com/porjo/youtubeuploader | Apache-2.0 | Reference for YouTube resumable upload, `308` offset recovery, `publishAt` and rate-limit handling |
| `mcpware/instagram-mcp` | https://github.com/mcpware/instagram-mcp | MIT | Reference for Instagram Graph Content Publishing container create → poll → publish and carousels |
| `mikusnuz/meta-mcp` | https://github.com/mikusnuz/meta-mcp | MIT | Reference for Meta Graph API container/error handling |
| YouTube Data API v3 | https://developers.google.com/youtube/v3/docs | Google API Terms of Service | Official platform protocol used by the YouTube adapter (no third-party code) |
| Instagram Graph Content Publishing API | https://developers.facebook.com/docs/instagram-platform/content-publishing | Meta Platform Terms | Official platform protocol used by the Instagram adapter (no third-party code) |
| TikTok Content Posting API v2 | https://developers.tiktok.com/doc/content-posting-api-reference-direct-post | TikTok Developer Terms | Official platform protocol used by the TikTok adapter (no third-party code) |

The Apache-2.0 license text is the same license version shipped in the
repository root `LICENSE`. The MIT reference projects are used as protocol
references only (no substantial portions copied); their copyright and license
notices remain with their respective repositories. External tools invoked by
the media host (FFmpeg, FFprobe, optional whisper.cpp) are pinned and attributed
in `media/THIRD_PARTY_NOTICES.md` and `media/licenses/`.

## Coding engine references (not distributed)

Hutch's Coding Workspace launches operator-installed OpenCode (MIT) and Command
Code (proprietary, UNLICENSED) binaries over their native ACP protocols. No
source or binary from either project is bundled, vendored, copied or
redistributed in this repository or its release artifacts; users install and
license them separately. See `docs/coding-workspace.md`.
