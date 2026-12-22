# TUI frames state-back (item 7: TUI frames that cost what the screen shows)

Built on branch `agent/perf-tui-frames` from `origin/main` at `2a28a62`
(PERF-DESKTOP-SHELL merge). Write set: `clients/tui/` only. No dependency was
added.

## Design chosen from the research

- **Incremental timeline state.** `transcript::build::Builder` now keeps tool,
  approval, assistant and pending-question indexes plus the transcribed run
  cost while records are applied, so applying a record is O(1) for the common
  stream/tool path and output matches the old full rebuild. `App` caches the
  public and private timelines behind cheap input signatures, reuses the
  builder when records were only appended (including a burst flushed as one
  batch), and rebuilds only when a non-append input changes. Render and update
  paths use borrowed cached slices (`with_timeline`), while the old
  `timeline()` clone remains for callers/tests.
- **Viewport-bounded transcript rendering.** `render_view` builds only the
  bottom blocks that fit the viewport, plus the focus block when scrolling,
  instead of wrapping every timeline item before choosing the visible few.
  Compact folding walks only the needed tool group; group/panel sizes are
  computed from the same bounded helpers. Huge assistant/user blocks stop
  wrapping at the visible budget (`bounded.rs`) and compact previews flatten
  only the visible prefix. Status/transcript cost and pending questions come
  from cached metadata rather than rescanning all records.
- **Record bookkeeping without quadratic work.** Public and private record
  storage uses sorted insert/upsert helpers (`record_order.rs`): streaming
  append is O(1), late duplicates binary-search, and detail merges upsert in
  place instead of cloning/finding/sorting the entire record list per record.
- **Default stream coalescing.** The 120 ms deferred stream chunking and deadline
  are no longer gated on `performance_mode`; default mode holds streamed text
  records until the chunk tick or a non-stream event flushes them. A burst is
  applied in one batch and produces one dirty frame rather than one per record.
  Existing performance-mode tests keep their pinned chunking behaviour.
- **Motion without full rebuilds.** `tick_motion` marks dirty only when the
  visible presence glyph, cursor blink or approval pulse actually changes, so a
  parked run in one second produces one cursor-blink frame. Timeline, chats,
  approval cards and History rows are cached keyed on their inputs, so motion
  ticks do not re-derive history or rescan detail records.
- **History shares the fix.** `ui/history/cache.rs` caches filtered chats,
  precomputed chat metadata (latest time, cost label), row layout and the
  chat-to-row index; rendering and selection use cached rows and only build
  visible row lines. Performance-mode paging builds rows only for its page.
- **Scrolling keys without cloning history.** Chat/private stream navigation
  and mouse/mention/History selection read the cached timeline or chat count
  instead of cloning the full timeline Vec on each key.

## Evidence

Headless integration tests in `clients/tui/tests/t7_perf_frames.rs` and
`tests/t7_default_chunking.rs` (existing stream/mouse/frame tests still pass):

- `frame_cost_stays_flat_as_history_grows_for_chunks_keys_and_scroll`: frame
  cost for one streamed chunk, one keystroke and one scroll key stays within
  the flat budget from hundreds to thousands of records for both chunk-history
  and tool-history growth.
- `burst_stream_coalesces_by_default_and_renders_bounded_by_screen`: 1,500
  streamed chunks in default mode leave records empty and dirty false, then
  flush as one batch on the 120 ms tick; render cost across 200 vs 2,000 tool
  records stays flat.
- `per_record_cost_late_in_a_long_run_matches_early`: per-record
  update+tick+render late in a long synthetic run stays within the budget of
  early records.
- `parked_run_motion_second_does_near_zero_work_and_no_rebuild`: a parked
  run with an approval and a large detail renders at most two frames in one
  second and stays well under the time budget across 100 vs 1,000 tool pairs.
- `history_screen_renders_flat_with_many_saved_chats`: History render and
  selection keystroke stay flat from 60 to 600 saved chats.
- Local gate: `./scripts/check.sh` passed in full (format, clippy, typecheck,
  workspace tests, size limits, dependency manifest and performance harness).

## Left / friction found from the lane report research

- No separate lane report artifact was present in this tree. Research
  confirmed History shared the eager row-build pattern and it is fixed here;
  the performance harness has no TUI target, so the crate's headless tests are
  the proof vehicle.
- History filter edits still filter the saved-chat list on each filter
  keystroke (inherent to the live filter); the cached rows/metadata keep
  scroll/selection and frame redraws independent of chat count.
- Input dispatch still marks the app dirty for every key/mouse event at the
  boundary; the frame path no longer spends history-proportional CPU on those
  frames, and motion ticks only dirty when visible glyphs change. Fixing
  per-handler no-op dirty tracking would touch the whole input surface and was
  left as a follow-up rather than risking missed redraws in this slice.
- Motion frames still rebuild the small cell buffer for the screen and emit
  only changed rows through the existing diff renderer; off-screen transcript
  layout and history derivation are not rebuilt.
