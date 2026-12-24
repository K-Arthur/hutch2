# Hutch TUI: motion and accessibility

Written Dec 15, 2026, with the TUI design build (rounds 6 and 7). The standard is WCAG 2.2 AA, with ARIA as the map for how the client's surfaces are exposed to assistive technology. The TUI is a terminal surface, so each rule is stated in terminal terms and checked against the design, not assumed.

## Motion: three interactions, no more

1. **Streaming reveal.** Assistant text lands in chunks as the run streams. The block cursor blinks at 530 ms, steps(1), only while the run is live. Reduced motion: the full line appears at once and the cursor is steady.
2. **Presence pulse.** The working glyph cycles ● ◐ ◑ ◒ at 120 ms a frame, one shared cycle across the status bar, the roster and the sidebar. It stops the moment the state changes. Reduced motion: a static ● and the word working.
3. **Approval attention.** When an approval parks, the approval bar pulses twice (2 x 400 ms, border and label weight), then rests. It never loops. Reduced motion: it appears at rest, with the ⧗ glyph and the words waiting on you.

Nothing else animates. No spinners beyond the presence cycle, no transitions between screens, no timed movement of content.

## Key actions are not prose

A key you can press is drawn as a chip (the TUI/KeyChip component): raised surface, medium weight, the key name only. Prose never names a bare key inline; a hint line is a row of chips with plain labels. The chip's shape carries the meaning, so the separation survives every theme and grayscale (WCAG 1.4.1, 1.4.11). Approval actions use the same chips at button size. Reference tables (the help overlay, the keyboard map) may list keys in a headed Key column, because the column header does the separating there.

## WCAG 2.2 AA, applied

- **Contrast (1.4.3, 1.4.11).** text-primary and text-secondary hold 4.5:1 or better on surface-ground and surface-panel in every shipped theme (table below, computed from the theme values). text-tertiary is meta only, never carries meaning, and holds 3:1 or better. Focus and state colours hold 3:1 or better against their surface. Hutch Light was verified in the S2.1 design gate (11 of 11 contrast pairs, both modes).
- **Use of colour (1.4.1).** Every state has a glyph and a word; every action has an icon and a word; keys are chips. Colour is never the only signal.
- **Focus visible (2.4.7) and focus order (2.4.3).** Focus shows as the focus colour plus bold text. Focus order follows reading order. Overlays trap focus, Esc releases it, and focus returns to the element that opened the overlay.
- **Keyboard (2.1.1, 2.1.2).** Everything is reachable and operable by keyboard. Approvals take letter keys; Enter never approves. No keyboard traps outside modal overlays.
- **Timing (2.2.1).** The only clock is approval expiry. It is announced when the approval parks and again before it lapses; a lapsed approval can be re-asked from the run, never silently dropped.
- **Motion and flashing (2.3.3, 2.3.1).** prefers-reduced-motion stills all three interactions. Nothing flashes more than twice; the approval pulse is two cycles and stops.
- **Resize and reflow (1.4.4, 1.4.10).** The grid is character cells: a larger terminal font scales every surface, and the compact layout takes over below 100 columns rather than clipping.

## ARIA map for the client

- Transcript: role=log; completed messages announced with aria-live=polite. Streaming text is not announced token by token.
- Approval prompt: role=alertdialog, aria-modal=true, labelled by the what and the why; the decision keys are real buttons with text labels.
- Status bar: role=status; updates announced on state changes only, throttled, never per token or per cost tick.
- Pickers, switchers and the palette: role=listbox with role=option children and aria-activedescendant following the highlight.
- Overlays (spend, help, model, posture): role=dialog with aria-label; focus trapped while open.
- Private frame: aria-label names it private and not saved, announced on entry and on close.
- Themes: applying a theme announces the theme name once; nothing else changes semantically.

## Contrast, computed (text roles on surfaces)

Ratios computed from the theme tables in TUI-THEMES.md on Dec 15, 2026. Primary is text-primary on surface-ground; Secondary is text-secondary on surface-ground; Tertiary is text-tertiary on surface-ground (meta only, 3:1 bar).

| Theme | Primary | Secondary | Tertiary |
|---|---|---|---|
| Hutch Dark | 17.03 | 7.97 | 6.14 |
| Dracula | 13.36 | 7.77 | 3.03 |
| Nord | 10.84 | 9.25 | 4.00 |
| Gruvbox Dark | 10.75 | 8.59 | 5.30 |
| Solarized Dark | 12.25 | 5.61 | 3.37 |
| Tokyo Night | 10.59 | 8.10 | 3.95 (corrected, see below) |
| Catppuccin Mocha | 11.34 | 9.26 | 4.44 |
| One Dark | 6.57 | 4.53 | 3.82 (corrected, see below) |
| Monokai | 13.94 | 9.45 | 3.03 |
| Ayu Dark | 10.27 | 7.64 | 3.45 |
| Rose Pine | 13.39 | 9.95 | 3.42 |
| Kanagawa | 11.26 | 8.89 | 3.33 |
| Everforest Dark | 7.38 | 5.78 | 3.84 |
| GitHub Dark | 16.02 | 12.26 | 5.07 |
| Night Owl | 13.54 | 9.06 | 3.87 |
| Palenight | 6.11 | 5.17 | 3.85 (corrected, see below) |
| Synthwave 84 | 13.33 | 7.52 | 4.03 |

Corrections made Dec 15, 2026: three palettes' comment colours fell under 3:1 as text-tertiary (Tokyo Night 2.76, One Dark 2.32, Palenight 2.76). Their tertiary values were brightened one step inside the same palette family: Tokyo Night #565f89 to #6d77a8, One Dark #5c6370 to #7d8698, Palenight #676e95 to #7e86b0. The Figma modes for Tokyo Night and One Dark carry the corrected values; Palenight's corrected value is in its theme table. Every other role in those themes is unchanged.

## Screen-reader mode alignment (Phase 4)

The TUI reads the Desktop `appearance.screen_reader` preference on start:
`on` and `off` are explicit, while `auto` follows
`HUTCH_SCREEN_READER=1|0` and otherwise resolves Off on the safe path with no
platform probe. When resolved On, `motion_active` is false, so the same switch
that stills reduced motion and performance mode also stops the presence cycle,
cursor blink and approval attention pulse; words, state glyphs and logical
transcript order remain the only channel, and idle polling stays at 0 req/s.
Terminal emulator screen readers announce the cell updates; the TUI never
claims DOM ARIA semantics.

## Performance mode: motion off (added Dec 15, 2026)

The Motion frame carries a fourth panel, OFF. Performance mode stills all three interactions at once and goes further: streamed text lands in chunks, the sidebar refreshes on state changes only, older history pages in instead of staying drawn, and compact density turns on with it. It exists for the same reason the TUI exists: the least redraws and the least CPU. It is a Settings choice and a palette command. prefers-reduced-motion is respected first and independently; performance mode never overrides a user's reduced-motion need, it only adds stillness on top.
