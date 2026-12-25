---
name: creator-edit-video
description: Turn a raw clip and a script into a platform-ready draft, then wait for the person's decision.
when_to_use: A person gives a clip, and usually a script, and asks for a Short, Reel, TikTok or YouTube cut.
triggers: [clip, edit, short, reel, tiktok, youtube, cut]
required_mcps: []
preferred_capabilities: [video, vision]
autonomy_defaults: {"default": "ask-before-publish"}
allowed-tools: video_tool_preflight, media_probe, edit_plan_create, edit_plan_get, edit_plan_revise, cut_and_render, delivery_check
---
# Edit a video

Use this when someone gives you a clip, and usually a script, and asks for a
Short, a Reel, a TikTok or a YouTube cut.

## Before you start

1. If none of the Hutch media tools named above are offered to you in this run,
   say so in one sentence and stop. Do not describe edits you cannot make.
2. Call `video_tool_preflight`. If FFmpeg or another needed tool is missing,
   name it, say how to install it, and stop.
3. Ask a question only when the platform, the length or the clip is unclear.
   Ask one question, then wait.

## The job

1. `media_probe` the clip. Note its length, size and whether it has sound.
2. `edit_plan_create` with the script and the platform. Check the plan yourself.
   Do not read editing terms back to the person.
3. `edit_plan_approve` is a decision for the person. Hutch asks them, not you.
   Wait for the answer. If they say no, change the plan or stop.
4. `cut_and_render` a 480p draft only. Never render a final until the person
   has seen the draft and said it is good.
5. `delivery_check` the draft and follow the creator-qc-and-fix skill.
6. Tell the person in three plain sentences what you changed and give the checks
   in one line. Offer three choices only: Looks good, Change something, Stop.
7. On Looks good, render the final at the platform's size. On Change, go back
   to step 2 with their words.

## Rules that never bend

- Never post, publish, upload or schedule anything. Drafts are queued by the
  person, never by you.
- Never spend money. A generated clip costs money: say the price and ask first.
- If a plan breaks a rule on the person's hard-no list, do not render it. Name
  the rule and offer a different plan.
- Do not ask for progress approvals. Work on your own between the moments above.

Read `references/edit-playbook.md` only when you need the detailed cut order or
platform shape checklist.
