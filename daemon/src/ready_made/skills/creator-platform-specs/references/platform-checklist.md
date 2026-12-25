# Platform checklist (on demand)

- Always fetch limits with `studio_platforms`; this file is not a source of truth.
- Keep captions within the platform's own length limit.
- Check safe-zone overlap before rendering vertical variants.
- One source clip can produce one variant per platform; reuse the same cut.
