# C5 — Design token contract (v1)

Status: v1, frozen for Phase 1. Machine shape: [c5-design-tokens.json](./c5-design-tokens.json).
Owner: Lane D feeds it, Lane B consumes it. Consumers: desktop, mobile, web,
the approval card, the roster and run views.

## What this contract is

C5 is the design system as code: colour, type, spacing, radius and motion values,
in Dark and Light modes, plus the Hutch Colony avatar set and its status-ring
rules. It is the build artifact every surface consumes, so a screen cannot
quietly invent a colour, a corner or a state signal.

Figma is the source of the values. The file "Hutch — Design Foundation" is the
source of design truth, and Claude's design run there is not yet declared done by
Kevin. This v1 pack therefore freezes the names, types, mode structure, residents
and ring rules, and carries a snapshot of the values. S2.1 regenerates the values
from the finished Figma file and builds the components; the names and structure
in this contract stay fixed.

## Why one JSON artifact

C5 is a generated data file consumed by three clients, not a transport. The JSON
file carries the token values directly, so the generator and every consumer share
one artifact instead of a schema plus a separate value dump. The resident keys,
the five state names and the two mode keys are closed by this contract; the
design gate checks every consumer against them. Values are strings in CSS units
so the same file feeds web, Tauri and mobile without a second conversion table.

## Modes

`colour` has exactly two modes: `dark` and `light`. Dark is the flagship look;
Light is kept (Kevin's decision, December 11, 2026) and is a first-class mode,
not a filter or an afterthought. A token name exists in both modes; a client
reads the active mode by name and never falls back to a dark value for a light
surface.

## Colour roles

The role rules are part of the contract, not styling advice:

- **Emerald** (`primary`) is brand and primary action. Emerald fills carry the
  near-black `primary-ink`; white on emerald is not used.
- **Azure** (`focus`) is interaction only: focus rings, selection, links. It is
  never a state colour.
- **Amber** (`warning`) means a person is needed now. It is not a generic
  attention colour.
- **Rose** (`error`) means failure, denial or a destructive action.
- **Neutrals** are graphite in dark mode and paper in light mode: ground, panel,
  raised, sidebar and sunken surfaces, with three text steps and the line,
  edge, emphasis, hairline and track tokens.
- **Identity colours** are the eight avatar colours. An identity colour names an
  assistant; it never encodes run state.

## Typography

Geist is the interface, display and wordmark face; Geist Mono is for code,
commands, paths, ids, durations, tokens, budgets and tabular numbers. Both are
bundled locally, never fetched from a remote font service. Prose never uses
mono (the Mono Rule).

The scale is fixed at the documented roles: display, page title, section title,
body, reading, label, caption, brand and mono. Sizes, weights, line heights and
tracking are in the schema. A surface does not add a size between the steps; if a
new role is needed, it is a contract change.

## Spacing and radius

Spacing sits on the 4px grid: 4, 8, 12, 16, 24, 32, 40 and 56. Roles, not taste,
pick the step. The radius scale has five steps plus the circle:

| Token | Value | Role |
|---|---|---|
| `micro` | 4px | keycaps, inline code, bubble tail |
| `control` | 8px | buttons, fields, selects, small rows |
| `panel` | 12px | cards, menus, modals, approval cards |
| `chat` | 20px | conversation bubbles, composer |
| `chip` | 100px | chips, badges, counts, pills |
| `circle` | 50% | avatars, status dots, spinners |

Nesting steps down, never up: chat → panel → control → micro.

## Motion

Motion is short, functional and state-linked. The schema carries the duration and
easing tokens plus the per-state choreography:

- `working`: a 3.2s saccadic eye scan with a 120ms return blink, and a 1.6s
  grounded body hover.
- `waiting`: a 2.8s operator inquiry, tilting toward the user with a flutter
  blink.
- `blocked`: a static worried droop that reads without motion.
- `asleep`: a static crescent rest.
- `idle`: steady by design; idle indicators never loop.

Reduced motion is not an afterthought: the static expression must carry the
state, and the ring must still be shown. Motion never fakes progress; a state is
driven by a real run event, never a timer or a guess.

## The Hutch Colony

The Colony is eight resident silhouettes, each with a stable slot key so existing
overrides and tests keep working:

| Key | Resident | Identity colour |
|---|---|---|
| `orb` | Ghost Bell | `#3DE8C5` |
| `capsule` | Gable Hutch | `#35C3F0` |
| `bean` | Hopper Hare | `#5B9BFF` |
| `drop` | Lantern Cowl | `#9B7CFF` |
| `pebble` | Transceiver Pod | `#C77DFF` |
| `shield` | Bastion Keep | `#FF6FA5` |
| `triangle` | Beacon Spire | `#FFA83C` |
| `hex` | Mecha Chassis | `#7BD85A` |

The parent "Visor Hutch" mark is the shelter emblem; the residents are the
individual assistants. Each resident is a single solid silhouette with two
contrast-ink eyes, no visor cutout, no pupils and no outlines. The identity colour
fills the resident; the face and ring carry state.

## Five states and the status ring

Every resident has five states: `idle`, `working`, `waiting`, `blocked` and
`asleep`. The schema also records the UI aliases: `working` is the old `running`,
`needs_you` is `waiting`, `failed` is `blocked`, and `paused` is `asleep`.

The status ring is a separate 2px stroke at a 2px offset around the avatar:

| State | Ring | Expression |
|---|---|---|
| `idle` | none | calm, balanced default gaze |
| `working` | `success` | focused working gaze |
| `waiting` | `warning` | widened, upward inquiry |
| `blocked` | `error` | worried droop |
| `asleep` | `text-tertiary`, hollow | peaceful crescent |

Ring rules, all binding:

- The ring colour comes only from the state token.
- The ring is always paired with a text label; it is never the sole signal.
- The ring is driven by the transcript/run state, never by a timer or a guess.
- The identity colour never changes with state; state never recolours the face.
- Reduced motion keeps the ring and the static expression.
- `idle` has no ring, so an idle assistant is not decorated as active.

## Snapshot provenance

The values in the schema are the v1 snapshot. They come from DESIGN.md, the
system the Figma foundation was built from; the Figma export was not available to
the S1.2 session, so the file records `generated_from: figma` and a
`snapshot_note` saying the values are the DESIGN.md snapshot and that the
light-mode values are provisional. S2.1 replaces the values from the finished
Figma file. Names, types, mode keys, the eight resident keys and the five state
names do not change in that regeneration; only values may.

## Change rules

C5 is versioned `1.0.0`. After Phase 1 starts, a change to a token name, a mode
key, a resident key or a state name needs a PR note, a version bump and the board
told, because three clients and the design gate consume them. A value-only
regeneration from Figma is not a contract change; it is the S2.1 job. Adding a
new resident or a sixth state is a major change, not a patch.
