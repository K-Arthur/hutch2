---
name: creator-social-publish
description: Prepare publish-ready metadata and a dry-run bundle, then ask the person to approve any external publish.
when_to_use: A draft is finished and the person wants it ready for YouTube, Instagram or TikTok.
triggers: [publish, upload, youtube, instagram, tiktok, metadata, export]
required_mcps: [local-dry-run]
preferred_capabilities: [text]
autonomy_defaults: {"default": "ask-before-publish"}
allowed-tools: studio_status, studio_platforms, studio_account_list, studio_plan_list, studio_item_validate, studio_item_draft
---
# Prepare a publish request

1. `studio_status`, `studio_plan_list` and `studio_account_list` to see what is
   connected and which drafts exist.
2. `studio_platforms` for the target limits and metadata rules.
3. Validate each item with `studio_item_validate` and leave it as a draft with
   `studio_item_draft`.
4. If the local dry-run MCP is installed, call its `export_bundle` and
   `dry_run_publish` tools to produce a zero-auth bundle and dry-run receipt.
5. Tell the person exactly what would be posted and ask them to approve. Never
   call any publish, submit, schedule or approve tool yourself.

## Rules that never bend

- External publishing is always the person's decision.
- Never paste tokens or account secrets into the transcript.
- Never schedule or post from a dry-run result.

Read `references/publishing-checklist.md` before preparing a bundle.
