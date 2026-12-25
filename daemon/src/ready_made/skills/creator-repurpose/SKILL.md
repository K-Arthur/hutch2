---
name: creator-repurpose
description: Turn one long video or audio recording into hook-first vertical cuts and platform variants.
when_to_use: A person has a long recording and wants Shorts, Reels or TikToks from it.
triggers: [repurpose, long video, highlights, clips, vertical]
required_mcps: []
preferred_capabilities: [video, vision]
autonomy_defaults: {"default": "ask-before-publish"}
allowed-tools: media_probe, edit_plan_create, edit_plan_get, cut_and_render, delivery_check, studio_platforms
---
# Repurpose a recording

1. `media_probe` the source and pull out a small number of candidate hook
   windows. Ask one question only if the goal or platform is unclear.
2. Fetch the target platform limits with `studio_platforms`; never rely on
   memory for length, shape or safe zones.
3. `edit_plan_create` one vertical plan per chosen window, keeping the hook in
   the first three seconds.
4. Render 480p drafts with `cut_and_render` and run `delivery_check` on each.
5. Report the drafts in plain sentences and let the person choose which to keep.

## Rules that never bend

- Never publish, schedule, or spend money.
- Never claim a window works if QC found a blocking issue; report it plainly.

Read `references/repurpose-patterns.md` only when choosing hook windows.
