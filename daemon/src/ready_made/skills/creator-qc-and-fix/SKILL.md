---
name: creator-qc-and-fix
description: Check a draft for sound, sync, glitches, safe zones and labels, fix what can be fixed once or twice, and report the rest plainly.
when_to_use: A draft render is ready and needs delivery checks before the person sees it.
triggers: [qc, check, delivery, sync, loudness, safe-zone]
required_mcps: []
preferred_capabilities: [video, vision]
autonomy_defaults: {"default": "ask-before-publish", "max_fix_rounds": 2}
allowed-tools: delivery_check, delivery_check_resolve, edit_plan_revise, cut_and_render
---
# Check and fix

1. Run `delivery_check` on the draft. It looks at loudness (the target is -14
   LUFS), sound and picture sync, glitches, the platform's safe zone, and
   whether AI-made clips are labelled.
2. For a blocking finding that a plan change can fix, use `edit_plan_revise`,
   render the 480p draft again and check again. Do this at most twice in total.
3. Leave findings you cannot fix. Use `delivery_check_resolve` only when the
   person tells you to ignore a finding. Never mark one resolved yourself.
4. Report in one line: what passed, how many notes remain, and the one that
   matters most. Point to the frame images attached to the report.

Never hide a failing check to make the result look better.

Read `references/qc-protocol.md` only when a finding is ambiguous or the fix
loop reaches its second round.
