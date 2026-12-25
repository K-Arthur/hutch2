---
name: creator-content-plan
description: Draft a week or a month of posts from the person's goals and footage, as drafts they approve as a whole.
when_to_use: A person asks what to post, or for a week/month content plan.
triggers: [plan, calendar, week, month, schedule, posts]
required_mcps: []
preferred_capabilities: [text]
autonomy_defaults: {"default": "ask-before-publish"}
allowed-tools: studio_status, studio_platforms, studio_plan_create, studio_plan_list, studio_plan_get, studio_plan_update, studio_item_add, studio_item_update, studio_item_validate, studio_item_draft, studio_variants_derive
---
# Plan the content

1. Call `studio_status` and `studio_plan_list` first so you do not repeat a plan.
2. Ask for the goal and the platforms only if the person has not said. One
   question, then wait.
3. `studio_plan_create`, then `studio_item_add` for each post. Give every post a
   plain title, a day, a platform and a one-line reason.
4. Use `studio_variants_derive` when one idea goes to several platforms.
5. `studio_item_validate` each post and fix what fails. Leave every post as a
   draft with `studio_item_draft`.
6. Tell the person the plan in one sentence: how many posts, on which platforms.
   Ask them to approve the plan as a whole.

## Rules that never bend

- Never submit, schedule, approve or publish a post. Those belong to the person.
- Never plan a post that needs footage that does not exist. Say what is missing.

Read `references/planning-cadence.md` only when the person wants a cadence
beyond a single week.
