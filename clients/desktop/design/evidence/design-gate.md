# S2.1 — design gate evidence

Source of truth: **Hutch — Design Foundation**, file `lqUxHTLyVIWyqEMw2Fwo1G`.
Raw export: `clients/desktop/design/figma-export.json`, read 2026-12-12T08:08:36Z.
Generated tokens: `clients/desktop/src/tokens/`. Figma frames: `figma/`.
Gallery screenshots: `gallery/`. Side-by-side sheet: [`design-gate.html`](./design-gate.html).

## Verdict

**PASS on every check the Figma Accessibility page specifies.** No requirement is
reported as passing without its number. The contrast table is in
[`contrast.md`](./contrast.md) and the C5 diff is in
[`token-diff.md`](./token-diff.md).

| Check | Result |
|---|---|
| Contrast, both modes | **11/11 pairs pass**; all computed values match the Figma table within 0.1 |
| Targets, desktop | **31/31** interactive controls at least 24 px |
| Target, phone | **112.8 × 44.0 px**, at least 44 px |
| Focus | **3 px** ring; **31/31** controls matched a visible ring programmatically; static demo is `solid 3px` |
| Keyboard order | **matches** the nine-step Figma order (expanded: skip link then new chat); extras named below |
| Screen reader labels | **4/4** approval actions named with action and target; group named by its title; live region present |
| Avatar names | **43/43** avatars have an accessible name |
| Status words | **1/1** status badge has a visible shape and word |
| Never colour alone | **5** legend items with shape + word; **40** avatar cells with a word |
| Reduced motion | running ring animation `turn` → `none` with reduce motion on |
| Gallery screenshots | dark and light for every surface; paired with Figma frames in the HTML sheet |

## Contrast numbers

| Pair | Dark | Light | Needs | Figma |
|---|---|---|---|---|
| Body text | 17.03 | 14.84 | 4.5 | 17.0 / 14.8 |
| Body text on cards | 16.26 | 15.98 | 4.5 | 16.3 / 16.0 |
| Secondary text | 7.60 | 7.71 | 4.5 | 7.6 / 7.7 |
| Quiet text | 5.86 | 5.40 | 4.5 | 5.9 / 5.4 |
| Quiet text in the sidebar | 6.21 | 4.64 | 4.5 | 6.2 / 4.6 |
| Primary button | 7.70 | 6.29 | 4.5 | 7.7 / 6.3 |
| Emerald as text | 10.35 | 5.66 | 4.5 | 10.3 / 5.7 |
| Needs you | 11.38 | 5.76 | 4.5 | 11.4 / 5.8 |
| Failed | 6.87 | 5.93 | 4.5 | 6.9 / 5.9 |
| Focus ring | 7.83 | 5.72 | 3.0 | 7.8 / 5.7 |
| Control edge | 3.56 | 3.79 | 3.0 | 3.6 / 3.8 |

Dividers and tracks are decorative and carry no state; the Figma table marks them
`None`, and the gallery does not use them as a status signal.

## Keyboard order

Expected from the Accessibility page (the first bullet expands to two stops):
Skip link → New chat → Chat list → Run details → Show steps → Allow once →
Always allow → Deny → Edit draft → Message box.

Measured on the gallery chat surface: the same sequence. The approval card's
`Hide details` disclosure is an additional real-button stop before `Allow once`;
the composer controls follow the message box. Both are named in the gate report,
not hidden.

## Visual comparison pairs

| Surface | Gallery | Figma |
|---|---|---|
| Colour, dark | `gallery/colors-dark.png` | `figma/foundation-dark.png` |
| Colour, light | `gallery/colors-light.png` | `figma/foundation-light.png` |
| Type | `gallery/type-dark.png` | `figma/type-specimen.png` |
| Radius and spacing | `gallery/scales-dark.png` | `figma/scales.png` |
| Controls, dark | `gallery/controls-dark.png` | `figma/desktop-components.png` |
| Controls, light | `gallery/controls-light.png` | `figma/desktop-components.png` |
| Chat, dark | `gallery/chat-dark.png` | `figma/permission-prompt.png`, `figma/message-user.png`, `figma/message-assistant.png`, `figma/composer.png` |
| Chat, light | `gallery/chat-light.png` | same frames (the file's component frames are dark; light is rendered from the Light tokens) |
| Cards | `gallery/cards-dark.png`, `gallery/cards-light.png` | `figma/update-card.png`, `figma/feed-card.png` |
| Avatars | `gallery/avatars-dark.png`, `gallery/avatars-light.png` | `figma/avatar-frame.png`, `figma/status-legend.png` |
| Accessibility | `gallery/accessibility-dark.png`, `gallery/accessibility-light.png` | `figma/contrast-table.png`, `figma/targets-focus.png`, `figma/screen-reader.png`, `figma/keyboard-order.png` |
| Gate | `gallery/gate-dark.png`, `gallery/gate-light.png` | the checklist above |

## Deliberate differences and notes

1. **Approval card cost and expiry.** The Figma permission prompt has no separate
   cost/expiry row; C1 and S2.4 require the card to show cost so far and expiry.
   The row is additive; the title, summary, preview, facts, actions, keycaps and
   recommendation support match the frame. Unknown cost is shown as
   “Cost unknown”, never `$0.00`.
2. **Light warn button ink.** The finished Button component is dark-only and uses
   `#1f1503` on the amber fill. On the Light amber (`#9a4a04`) that ink is not
   legible, so the light-mode ink flips to `primary-ink` (`#f7faf5`). The dark
   mode keeps the file's `#1f1503`. This is a component-colour token, recorded in
   `tokens.json` as `color.component.warning-ink-light`.
3. **Sidebar composition.** The gallery composes the sidebar from nav items to
   show the component set's expanded and collapsed shape. The shell, routing and
   live daemon state are S2.2, not this slice.
4. **Website and canvas type.** Those styles name Barlow Semi Condensed in the
   file. The desktop app bundles Geist and Geist Mono; the website track owns
   Barlow. The specimens are present as token data and fall back where Barlow is
   not bundled.
5. **Keyboard-order list.** The Figma list omits the approval card's details
   disclosure. The built toggle is a real button for accessibility, so it is an
   extra tab stop before `Allow once`; the specified nine-step order is a
   subsequence of the measured order.
6. **Figma table surfaces.** The `Needs you` and `Failed` rows are computed on
   `surface-panel`, not the ground; that matches the Figma numbers (11.4/5.8 and
   6.9/5.9). The gallery's status chips sit on panel surfaces.

## How it was run

```sh
./clients/desktop/check.sh                  # token idempotence + contrast
python3 -m http.server 8765 --directory clients/desktop
# open ?view=gate&mode=light and ?view=gate&mode=dark
```

No dev server or browser was left running after the evidence capture.
