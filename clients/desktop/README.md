# Desktop design system

S2.1's design-system frontend: C5 tokens regenerated from the finished Figma
file, the reusable Web Components, the gallery, and the design-gate evidence.
There is no Tauri shell here yet; S2.2 adds the window, routing and live daemon
state around these components.

## Run the gallery

```sh
python3 -m http.server 8765 --directory clients/desktop
# open http://127.0.0.1:8765/
```

Views: `?view=colors`, `type`, `scales`, `components`, `controls`, `chat`,
`cards`, `avatars`, `accessibility`, `gate`, or the default `all`.
Modes: `?mode=dark`, `light` or `both`. Add `&reduce=1` for reduced motion.

The gallery is a static frontend. It has no npm project, no build step and no
runtime font service; Geist and Geist Mono are bundled under `assets/fonts/`
with the SIL OFL licence and provenance.

## Regenerate the tokens

1. In the Figma desktop app, import
   `clients/desktop/design/figma-plugin/manifest.json` as a development plugin
   (Plugins → Development → Import plugin from manifest). Run it on
   **Hutch — Design Foundation**; run it from **02 Desktop app** if you also want
   the component inventory. Download the JSON and save it as
   `clients/desktop/design/figma-export.json`.
2. Run:

   ```sh
   python3 clients/desktop/tools/generate_tokens.py
   ```

The generator reads the explicit role mapping in `design/token-mapping.json`
and the accessibility requirements in `design/accessibility-spec.json`. It
writes the marked generated files under `src/tokens/`, `tokens.json`, and the
C5 diff at `design/evidence/token-diff.md`. Never edit a generated file by hand;
change the Figma file and re-run.

The exporter also includes the avatar and icon SVG maps in the JSON. The runtime
copies are committed under `src/assets/avatars/` and `src/assets/icons/`; refresh
those files from the export if the Figma art changes.

## Checks

```sh
./clients/desktop/check.sh
```

This re-runs the generator and confirms the generated files are byte-identical,
then fails if a component contains a raw colour or a raw visual pixel size
(outside the reviewed `src/tokens/metrics.css`). It then writes and prints the
WCAG contrast table. The repository gate is separate:

```sh
./scripts/check.sh
```

## Design gate evidence

- `design/evidence/design-gate.md` — the checklist with exact numbers.
- `design/evidence/design-gate.html` — gallery screenshots beside the Figma frames.
- `design/evidence/contrast.md` — the computed contrast table.
- `design/evidence/token-diff.md` — every value that differs from the C5 snapshot.
- `design/evidence/gallery/` — the gallery screenshots, dark and light.
- `design/evidence/figma/` — the exported Figma frames.

The gate passes 11/11 contrast pairs, 31/31 desktop targets, the Figma keyboard
order, 4/4 approval action labels, 40/40 avatar cells and reduced motion. See the
checklist for the exact numbers and the deliberate differences.

## First frame

`design/evidence/first-frame.md` records the S0.6-probe measurement of the full
gallery and the chat surface on this machine. Both are over the 1,000 ms tracking
budget; that is the S0.8 obligation 3 risk, reported rather than waived. The
launch gate is measured on reference hardware later in Phase 1.

The harness is `tools/measure_first_frame.py`; it expects the S0.6 scratch Tauri
probe rebuilt with this gallery as its frontend and a first-frame hook that waits
for the gallery's ready flag. The PR records the probe path and setup.

## Dependencies

No npm packages and no Cargo dependencies are added by this slice. The fonts are
assets under the SIL OFL. The reusable components are native custom elements;
the gallery is plain ES modules and CSS.
