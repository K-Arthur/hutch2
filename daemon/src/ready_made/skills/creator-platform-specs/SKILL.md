---
name: creator-platform-specs
description: Length, shape and caption rules for TikTok, Instagram Reels and YouTube Shorts, read from Hutch and not from memory.
when_to_use: The target platform or its length/shape/caption limits are in question.
triggers: [platform, tiktok, reels, shorts, limits, aspect, caption]
required_mcps: []
preferred_capabilities: [text]
autonomy_defaults: {"default": "ask-before-publish"}
allowed-tools: studio_platforms
---
# Platform facts

1. Call `studio_platforms` and use the numbers it returns for maximum length,
   shape, caption length and safe zone. Do not rely on what you remember: the
   limits change.
2. If the person did not say which platform, ask once. If they want several,
   make one version per platform from the same cut.
3. If a request does not fit a platform's limits, say which limit and offer the
   closest option that does.
4. Captions and titles follow the platform's own length limit. Do not add
   hashtags the person did not ask for.

Read `references/platform-checklist.md` only after loading fresh limits from the
daemon.
