# Hutch TUI: themes

Written Dec 15, 2026, alongside the TUI design build. Themes work the way OpenCode's do: one set of colour roles, many value sets. No component ever names a colour; every fill and text colour in the design is bound to a C5 role (surface-ground, text-primary, primary, warning, and the rest). A theme is a complete table of values for those same roles, nothing else changes.

## How switching works

- In Figma: each theme is a mode on the existing colour collection. Setting a frame's mode re-skins everything inside it. Proven on the page: Screen 01 exists in Hutch Dark, Hutch Light, Dracula and Nord, all from one set of components.
- In code: each theme is one table (a theme file) mapping role names to hex values. The TUI resolves roles when it draws; switching themes swaps the table and redraws. No component, layout or glyph changes, and a user theme is just another table with the same keys.
- The role list is closed. A theme that cannot fill every role does not ship; a component that needs a new colour asks for a new role in C5 first, never a hardcoded value.

## The themes (18)

Live modes in the Figma file (10): Hutch Dark and Hutch Light (the C5 originals), Dracula, Nord, Gruvbox Dark, Solarized Dark, Tokyo Night, Catppuccin Mocha, One Dark, Monokai. Figma caps one collection at 10 modes, so the other 8 are specified here in full and shown as specimens on the TUI page's Themes frame; code has no such cap and ships all 18.

Core roles per theme (the remaining roles derive by the rules under the table):

| Theme | ground | panel | raised | sidebar | text | secondary | tertiary | primary | success | warning | error | focus | selection |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Dracula | #282a36 | #21222c | #343746 | #1e1f29 | #f8f8f2 | #b9bedb | #6272a4 | #ff79c6 | #50fa7b | #f1fa8c | #ff5555 | #8be9fd | #44475a |
| Nord | #2e3440 | #3b4252 | #434c5e | #272c36 | #eceff4 | #d8dee9 | #8892a8 | #88c0d0 | #a3be8c | #ebcb8b | #bf616a | #81a1c1 | #4c566a |
| Gruvbox Dark | #282828 | #32302f | #3c3836 | #242424 | #ebdbb2 | #d5c4a1 | #a89984 | #83a598 | #b8bb26 | #fabd2f | #fb4934 | #fe8019 | #504945 |
| Solarized Dark | #002b36 | #073642 | #0a4050 | #00222b | #eee8d5 | #93a1a1 | #657b83 | #268bd2 | #859900 | #b58900 | #dc322f | #2aa198 | #0d4a5c |
| Tokyo Night | #1a1b26 | #1f2335 | #24283b | #16161e | #c0caf5 | #a9b1d6 | #565f89 | #7aa2f7 | #9ece6a | #e0af68 | #f7768e | #7dcfff | #283457 |
| Catppuccin Mocha | #1e1e2e | #181825 | #313244 | #11111b | #cdd6f4 | #bac2de | #7f849c | #cba6f7 | #a6e3a1 | #f9e2af | #f38ba8 | #89b4fa | #45475a |
| One Dark | #282c34 | #21252b | #2c313a | #1e222a | #abb2bf | #8a93a5 | #5c6370 | #61afef | #98c379 | #e5c07b | #e06c75 | #56b6c2 | #3e4451 |
| Monokai | #272822 | #2d2e27 | #3e3d32 | #1e1f1a | #f8f8f2 | #cfcfc2 | #75715e | #66d9ef | #a6e22e | #e6db74 | #f92672 | #ae81ff | #49483e |
| Ayu Dark | #0b0e14 | #0f131a | #131721 | #090b10 | #bfbdb6 | #9fa3ab | #626873 | #39bae6 | #aad94c | #ffb454 | #f07178 | #59c2ff | #16324a |
| Rose Pine | #191724 | #1f1d2e | #26233a | #14111f | #e0def4 | #c4c0d4 | #6e6a86 | #c4a7e7 | #9ccfd8 | #f6c177 | #eb6f92 | #9ccfd8 | #403d52 |
| Kanagawa | #1f1f28 | #16161d | #2a2a37 | #131318 | #dcd7ba | #c8c093 | #727169 | #7e9cd8 | #98bb6c | #e6c384 | #e82424 | #7fb4ca | #223249 |
| Everforest Dark | #2d353b | #272e33 | #343f44 | #232a2e | #d3c6aa | #b8b09c | #859289 | #a7c080 | #83c092 | #dbbc7f | #e67e80 | #7fbbb3 | #414b50 |
| GitHub Dark | #0d1117 | #161b22 | #1c2128 | #090c10 | #e6edf3 | #c9d1d9 | #7d8590 | #2f81f7 | #3fb950 | #d29922 | #f85149 | #58a6ff | #26425f |
| Night Owl | #011627 | #0b253a | #11293d | #010e1a | #d6deeb | #a7b8cc | #637777 | #82aaff | #addb67 | #ecc48d | #ef5350 | #7fdbca | #1d3b53 |
| Palenight | #292d3e | #232635 | #32374a | #1e2030 | #a6accd | #959dcb | #676e95 | #82aaff | #c3e88d | #ffcb6b | #f07178 | #89ddff | #444267 |
| Synthwave 84 | #262335 | #1e1a2e | #2d2745 | #171423 | #f0eff1 | #b8b3c9 | #84809a | #ff7edb | #72f1b8 | #fede5d | #fe4450 | #36f9f6 | #372b4d |

Tertiary corrections (Dec 15, 2026, from the contrast pass in TUI-MOTION-AND-ACCESSIBILITY.md): Tokyo Night text-tertiary is #6d77a8 (not the palette comment #565f89), One Dark is #7d8698 (not #5c6370), Palenight is #7e86b0 (not #676e95). The palette comment colours fell under 3:1 on their grounds; the corrected values stay in the same palette family.

Derivation rules for the roles not listed: surface-sunken is the ground darkened one step (the Figma modes carry exact values); bubble-user equals raised; primary-deep and primary-bright are the primary darkened and lightened one step (exact values in the Figma modes and in each theme's source palette); the wash roles (primary-wash, warning-wash, error-wash, focus-wash, warning-line) take their base role's value and are used at low opacity; the line family (line, line-strong, edge, border-emphasis, hairline-top, track) is white on dark themes and the theme's ink on light themes, always used at low opacity; primary-ink and focus-ink take surface-sunken; overlay is black.

Palettes are the themes' published colours, mapped onto Hutch's roles. Where a palette has no exact match for a role (Rosé Pine has no green, so foam stands in for success), the mapping chooses the nearest palette colour and the word beside the glyph still carries the meaning.

## Switching in the app

- ctrl+shift+t cycles themes; the palette command "Theme: name" jumps to one. The status bar does not change shape; only colours move.
- The choice is per user, stored with their other TUI preferences, and applies to every screen at once, including overlays and the private frame.
- Contrast rule: a theme ships only if text-primary on surface-ground and on surface-panel passes the same contrast bar the Accessibility page sets for Hutch Dark and Light. All 18 above were chosen from palettes that meet it; a user-supplied theme that fails is accepted but flagged in the theme list as low contrast.
