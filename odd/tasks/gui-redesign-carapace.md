# GUI redesign: "Carapace" (translucent plates and seams)
Objective: redesign Karkinos' whole aesthetic with a modern look, configurable window transparency, and no unintentional empty space. This document is the design spec; another agent implements it.
Branch: `feat/gui-redesign-carapace` (create from `main`) · Delivery: `ask-on-risk` · Test runner: `cargo test -p karkinos` (theme/app tests) and `cargo test --workspace`.

## Specs

### S1 — User request (verbatim, Spanish)
> "rediseñar toda la estetica del editor pero solo deja pensado en algun archivo para que otro agente pueda implementarlo a detalle, quiero que tenga una estetica moderna, que se le pueda configurar transparencia y que no queden espacios vacios y si los hay que sean de acuerdo a un diseño vanguardista"

Acceptance, derived only from S1:
- S1.a Modern aesthetic across every surface (title bar, tabs, rail, sidebar, editor, dock, status bar, modals, popups).
- S1.b The user can configure the window transparency.
- S1.c No leftover empty space. Any space that remains is a deliberate part of the composition (S6), not a gap.

### S2 — Concept
Karkinos is the crab of Greek myth, later the constellation Cancer. The design takes two ideas from that subject:

- **Carapace.** The UI is a set of hard, rounded **plates** (editor, sidebar, dock, modals) floating over a **substrate** (the window background).
- **Seams.** The 6px gaps between plates are the only "empty" space, and they are structural: they show the substrate, and when transparency is on they show the desktop. Seams are never padding by accident. They either separate two plates or carry information (the status bar lives inside the bottom seam).

There is one memorable element, the **empty-editor constellation** (S6.1). Everything else stays quiet and disciplined.

Rejected defaults (do NOT drift back to them):
- Near-black with a single acid or vermilion accent. The base is a clearly blue-green ink, and the accent is amber.
- Identical SaaS cards with one radius and a grey shadow. Radius follows hierarchy (S3.3), and plates use edge light, not drop shadows.
- ALL-CAPS tracked labels and monospace for UI labels. UI text is sans in sentence case. Mono is for code only.

### S3 — Design tokens

#### S3.1 Color — new default theme `Tidepool` (dark)
Add `ThemeMode::Tidepool` and make it the default **only when no `editor_theme` is persisted**. Keep `Dark` (Graphite), Monokai, Dracula and OneDark selectable, and port them to the new token set (S3.4).

| Token (new or renamed) | Hex | Role |
|---|---|---|
| `substrate` | `#04131A` | Window background, seams, title/tab/status zone |
| `plate` (was `bg`) | `#09212B` | Editor canvas, gutter |
| `shell` (was `surface_bg`) | `#0D2B37` | Sidebar, dock, rail |
| `raised` (was `elevated_bg`) | `#153C4C` | Modals, popovers, autocomplete, menus, hover |
| `edge_light` | `#FFFFFF` α 16 | 1px top/left inner highlight on plates (replaces shadows) |
| `edge_dark` | `#000000` α 60 | 1px bottom/right inner line on plates |
| `text` | `#EEF8F6` | Primary text |
| `text_muted` | `#9CC2C3` | Secondary text, line numbers (must be ≥ 4.5:1 on `plate` and `shell`) |
| `accent` | `#FFB53D` (carapace amber) | Caret, focus ring, active tab lip, primary button fill |
| `on_accent` | `#04131A` | Text and icons on an accent fill |
| `selection` | `#1F5A70` | Text selection |
| `active_line` | `#FFFFFF` α 9 | Current-line band |
| `seam_text` | `#88B0B5` | Status bar text drawn on `substrate` (≥ 4.5:1 on `substrate`) |
| `danger` / `warning` / `info` / `success` | `#FF6161` / `#FFB53D` / `#4FC3FF` / `#4ADB8E` | Diagnostics, git, close hover. Replaces hardcoded literals. |
| `git_added` / `git_modified` / `git_deleted` | `#4ADB8E` / `#4FC3FF` / `#FF6161` | Gutter marks, source control letters |
| Syntax: `keyword` / `type` / `string` / `comment` / `number` | `#FFB53D` / `#55DDF2` / `#B6EE70` / `#6E979C` / `#FF8C68` | Code. `comment` must be ≥ 3:1 on `plate`. |

The implementer must verify every pair with the existing contrast test helper (`theme.rs:382`), not by eye. If a value fails, adjust its lightness only, keep the hue, and record the change in `## Log`.

#### S3.2 Typography
- **UI:** Geist (sans, OFL), Regular and SemiBold, added under `karkinos/assets/fonts/` and mapped to `FontFamily::Proportional` ahead of egui's defaults. Keep the emoji fallback.
- **Code:** Geist Mono Regular (existing). Map **Geist Mono Bold** (already embedded but unmapped, `fonts.rs:19-27`) to a named family `"mono-bold"`, and add a `"ui-semibold"` family for Geist SemiBold.
- Remove `faux_bold_label` (`title_bar.rs:363`) and every call to it; use the real bold families instead.
- **Scale (px):** 11 status/kbd · 12.5 UI secondary · 13.5 UI body · 15 section titles in modals · editor default 14 (user zoom unchanged) · 44 the empty-state wordmark only.
- Replace hardcoded `.size(11.0)` calls with named constants in a new `theme::type_scale` module.
- Sentence case everywhere. No letter-spaced caps.
- Startup budget: the added font files must keep cold start under 50 ms (README promise). Measure before and after, and record the numbers in `## Log`.

#### S3.3 Shape, spacing, depth
- **Radius by hierarchy:** window 12 · plates 10 · modals 12 · controls (buttons, inputs, tabs) 6 · pills and kbd chips fully round · selection 3.
- **Seam:** 6px everywhere between plates and between plates and the window edge (all four sides).
- **Spacing scale:** 2, 4, 6, 8, 12, 16, 24. Set `style.spacing` in `apply_visuals` (today it is never set): `item_spacing` (6,4), `button_padding` (8,4), `menu_margin` 6, `window_margin` 12, `interact_size.y` 26.
- **Depth:** no drop shadows on plates; edge light (`edge_light` and `edge_dark` 1px inner strokes) gives the depth. Modals and popovers keep one shadow: offset (0,12), blur 32, `#000000` α 110.
- **Focus:** every focusable control shows a 2px `accent` ring with 2px offset (`visuals.selection.stroke` and `widgets.*.bg_stroke` on focus).

#### S3.4 Token model
- Extend `Theme` (`theme.rs:166-193`) with the new tokens above. Remove the dead `panel_bg`.
- Each existing theme supplies values for every token. For Monokai, Dracula and OneDark, set `substrate` to their current `surface_bg` darkened 25%, and `plate`, `shell` and `raised` to their current bg, surface and elevated.
- Move **every** `Color32` literal outside `theme.rs` into a token or a derived helper. The baseline is ui.rs 70, editor_widget.rs 36, ui_source_control.rs 7, title_bar.rs 5 and ui_components.rs 4. Pure layout uses of `Color32::TRANSPARENT` may stay.

### S4 — Transparency (configurable)
- **Window:** `ViewportBuilder::with_transparent(true)` (`main.rs:130-134`). Override `App::clear_color` to return fully transparent. Plates, the substrate and the seams then paint their own alpha.
- **Setting:** `window_opacity: f32`, range **0.55–1.00**, step 0.05, default **1.00**. Persist it as the eframe Storage key `"window_opacity"` next to `editor_theme` (`ui.rs:2841-2845`) and load it in `main.rs:174-184`.
- **What the value scales:**
  - `substrate` alpha = `opacity`. Seams and window chrome become see-through first.
  - `shell` and `raised` alpha = `lerp(opacity, 1.0, 0.35)`.
  - `plate` (the editor canvas) alpha = `max(opacity, 0.88)`. This is a readability floor: code is always over a nearly solid plate whatever the desktop behind it is.
  - Text, icons, caret and selection are always fully opaque.
- **Controls:**
  - File menu → Appearance → "Window opacity" slider (0.55–1.00), next to the existing Theme submenu (`ui.rs:3423`).
  - Command palette entries: "Preferences: Increase window opacity", "Preferences: Decrease window opacity", "Preferences: Reset window opacity".
  - The change applies live, with no restart.
- **Unsupported compositor or WSLg:**
  - WSL forces software GL (`main.rs:126-128`), and transparency may be ignored there or render black.
  - If the platform helper detects WSL, keep `with_transparent(true)` and the slider, and add the hint "Transparency depends on your compositor" under the slider.
  - Never crash or change layout because of it.
  - Verify on WSLg and on one native Wayland compositor, and record the results in `## Log`.
- **Out of scope:** background blur. egui and winit have no portable blur, so do not fake it.

### S5 — Layout: plates and seams
```
┌ substrate ──────────────────────────────────────────────────────────────┐
│ ◇ karkinos   ⌕ Search files  Ctrl+P            ▶ run  ⚙ build   ─ □ ✕ │  title zone (36px, on substrate, no fill)
│  main.rs  ui.rs ╭─ theme.rs ─╮  app.rs                 src › theme.rs   │  tab zone (30px): only the active tab is a plate lip
│┌rail┐┌sidebar plate───┐╭───────── editor plate ──────────────────────╮ │
││ ▣  ││ Explorer        ││  12 │ fn apply_visuals(...)                   │ │
││ ⌕  ││ ▸ src           ││  13 │                                         │ │
││ ⑂  ││ ▸ crates        ││     │                                         │ │
││ ⬚  ││                 ││     │                                         │ │
││    ││                 │╰─────────────────────────────────────────────╯ │
││ ◐  ││                 │╭ dock plate: Terminal · Problems · Debug ─────╮ │
││ ⚙  ││                 ││ $ cargo build                               │ │
│└────┘└─────────────────┘╰─────────────────────────────────────────────╯ │
│  ⑂ main  ✓ 0  ⚠ 2      Ln 12, Col 4   UTF-8   LF   Rust      ◐ 90%       │  status lives IN the bottom seam (22px, no fill)
└─────────────────────────────────────────────────────────────────────────┘
```

#### S5.1 Title zone (36px)
- No fill: it is substrate, so it becomes transparent along with the substrate.
- Keep logo, name, search pill, Cargo actions and window controls.
- The search pill is `raised`, fully round, 28px tall and centered in the free width.
- Window controls are 46×36. Close hover uses `danger`.

#### S5.2 Tab zone (30px)
- Inactive tabs are text only on substrate (`text_muted`, `text` on hover).
- The **active tab is a lip of the editor plate**: same fill as `plate`, top corners rounded 6, no gap to the plate below, and a 2px `accent` line on its top edge. This replaces the current 2px bottom underline.
- The breadcrumb is right-aligned in `seam_text`.
- The File menu button moves into the title zone, left of the search pill.

#### S5.3 Rail (replaces the 44px activity bar, `ui.rs:749`)
- A 40px-wide `shell` plate.
- Top group: Explorer, Search, Symbols, Source control, Extensions.
- Bottom group, filling the space that is empty today:
  - Opacity quick toggle (`◐`): click cycles 100% → 85% → 70%, and a long press or right click opens the slider.
  - Toggle dock.
  - Settings (opens the File → Appearance submenu).
- The active item uses a `raised` 32×32 square with radius 6 and an `accent` icon.

#### S5.4 Sidebar plate
- `shell` fill. Default width 260 (range 200–550), unchanged.
- Section title in UI SemiBold 13.5.
- **When `SidebarTab::None`**, the plate disappears and the seam closes. Do not leave its width as a gap.

#### S5.5 Editor plate
- `plate` fill, radius 10 (the top-left corner stays 0 under the active tab lip).
- Gutter: same fill as the plate, separated only by a 1px `edge_dark` line.
- Scrollbar: an overlay 6px wide (10px on hover), thumb `text_muted` α 90, no track. This fixes the white α10 track that fails non-text contrast.

#### S5.6 Minimap (off by default, unchanged toggle)
- When on, it sits **inside** the editor plate as a right column with no extra gap.
- The viewport box is `accent` α 28 with a 1px `accent` α 90 border.

#### S5.7 Dock plate
- `shell` fill, a separate plate below the editor with a 6px seam between them.
- Tabs are a segmented pill control (existing) using the new tokens.
- **When hidden, it takes zero height.** Remove the forced full-height padding at `ui.rs:2035`; content fills the plate, and the empty states in S6 fill the rest.

#### S5.8 Status seam (22px)
- No plate. The text is `seam_text`, drawn directly on the substrate in the bottom seam.
- Pills only for interactive items: branch, problems, opacity percentage. Clicking the percentage opens the slider.

#### S5.9 Modals and popups
- `raised`, radius 12, with the shadow from S3.3.
- Backdrop: `substrate` α 150, not black α130.
- The autocomplete popup (`editor_widget.rs:3266-3333`) uses `raised`, `edge_light` and `text` tokens instead of its hardcoded `#202228` and `#1a1c22`.

### S6 — Empty space policy (no accidental gaps)
#### S6.1 Empty editor: the constellation (the one bold element)
- **Trigger:** the active buffer is untitled, empty and unmodified.
- **What it replaces:** the watermark in `draw_watermark` (`ui.rs:2769-2788`), which also ignores the theme today.
- **Composition (left-aligned, asymmetric):**
  - **Left column**, starting at 12% from the left and 22% from the top:
    - The wordmark "karkinos" in Geist Mono Bold 44, `text` α 85.
    - Under it, three actions as text buttons, each with a kbd chip: "Open folder" (Ctrl+K Ctrl+O, or the existing binding), "Find a file" (Ctrl+P) and "Run a command" (Ctrl+Shift+P).
    - If a recent workspaces list exists in app state, show up to 5 entries under the actions. If it does not, omit the list; do not add persistence for it.
  - **Right side:** the Cancer asterism drawn as vector art, anchored to the bottom-right quadrant at about 45% of the plate height.
    - Five stars: Acubens, Al Tarf, Asellus Australis, Asellus Borealis and Iota Cancri, using their real relative positions.
    - Stars are filled circles of radius 2.5–4 in `accent`.
    - The joining lines are 1px `accent` α 60.
- **Behavior:**
  - The caret stays active. The first keystroke hides the composition instantly, with no animation.
  - Clicking an action runs its command.
  - The composition hides when the plate is narrower than 520px, keeping only the actions.

#### S6.2 Empty sidebar states (use `empty_state`, `ui_components.rs:557`)
| State | Text | Action |
|---|---|---|
| No folder open | "No folder open" | "Open folder" button |
| Search with no query | "Type to search across the workspace" | none |
| Search with no results | "No matches for “{query}”" | "Clear filters" when filters are set |
| No symbols | "This file has no symbols" | none |
| Source control, clean | "Working tree clean" | none |

#### S6.3 Empty dock states
| Tab | Text | Action |
|---|---|---|
| Problems with none | "No problems in open files" | none |
| Debugger idle | "Start debugging" | Button that starts debugging (F5) |
| Terminal with no session | none | Create one automatically |

#### S6.4 Seams and window edges
- **Hard rule:** any visible space that is not a 6px seam, a plate's internal padding (12px) or the S6.1 composition is a bug.
- This covers collapsed panels: they release their space, with no leftover strips.

### S7 — Motion
- Motion only answers a user action.
- **Durations:** dock open/close 140 ms ease-out (height) · modal open 120 ms (opacity 0→1, scale 0.98→1) · active tab lip moves with 120 ms (x position) · opacity changes apply instantly.
- **Reduce motion:** add `reduce_motion: bool`, persisted as the Storage key `"reduce_motion"`, default false, toggled under File → Appearance. When it is true, set `style.animation_time = 0`.
- Nothing animates on startup (50 ms budget).

### S8 — Accessibility (WCAG 2.1 AA)
- **Text contrast:** all text tokens are ≥ 4.5:1 on the surface they sit on, and syntax comments are ≥ 3:1. Pin these pairs in theme tests.
- **Non-text contrast:** `accent` focus ring, scrollbar thumb, gutter marks and tab lip line are ≥ 3:1 against their background (1.4.11).
- **Transparency:** contrast is only guaranteed for `plate` content, which is why `plate` has the 0.88 floor. Chrome text on the translucent substrate is guaranteed only at opacity 1.00. Document this in the hint text.
- **Keyboard:**
  - Rail items, the opacity slider, empty-state actions and dock tabs are reachable and operable by keyboard.
  - The slider moves by 0.05 with the arrow keys.
  - Focus is always visible (S3.3).
- **Targets:** clickable controls are at least 24×24 (rail items 32×32, window controls 46×36).
- **Readability:** UI body text is ≥ 12.5px. The current 11px labels may stay only for status and kbd chips.

### S9 — Current design critique (input for the implementer, not a requirement)
| Finding | Severity | Addressed by |
|---|---|---|
| 120+ hardcoded `Color32` literals outside the theme, so themes look inconsistent (autocomplete, scrollbar, git, diagnostics) | 🔴 | S3.4 |
| Fake bold (text drawn twice, 0.6px apart) blurs at small sizes, and egui's default Ubuntu-Light at 11px reads weak | 🟡 | S3.2 |
| The activity bar is a 44px column with empty space below its icons | 🟡 | S5.3 |
| The dock pads to full height even when empty, and the empty buffer shows a theme-blind watermark | 🟡 | S5.7, S6.1 |
| Scrollbar track (white α10) fails 1.4.11 non-text contrast | 🟡 | S5.5 |
| Every theme shares the same `border_subtle` and `badge_bg` (white α18 and α14), so themes lose their identity | 🟢 | S3.4 |
| What works: the three-level elevation, the pill status bar and the floating find widget. Keep them and re-tokenize them. | ✅ | n/a |

## Tasks
| ID | Specs | Work | Route | Risk | Status | Commit |
|---|---|---|---|---|---|---|
| T1 | S3.1, S3.3, S3.4, S8 | Token model, `Tidepool` theme, port the other 4 themes, `apply_visuals` spacing/radius/focus, contrast tests | inline | item 6 is mitigated by contrast tests | done | 3ac7932 |
| T2 | S3.4 | Replace hardcoded `Color32` outside theme.rs with tokens | inline | none | done | a6b8f39 |
| T3 | S3.2 | Geist UI font and real bold families, remove faux bold, type scale constants | inline | item 5 (embedded assets) | done; startup not measured | 582eefd |
| T4 | S4, S8 | Transparent viewport, `clear_color`, `window_opacity` persistence, palette commands, alpha mapping, Appearance menu with slider, WSL hint | inline | item 5 (compositor behavior) | done; real compositing not verified | 3ac7932, 2d432a3 |
| T5 | S5 | Plates and seams: substrate, title/tab/status zones, tab lip, rail with bottom group, sidebar, editor, dock, gutter separator | inline | none | done | 817729c |
| T6 | S6 | Constellation empty editor, search/symbols/source control/diagnostics empty states | inline | none | done (debugger idle state not changed) | 817729c |
| T7 | S7, S8 | Reduce motion, animated dock, focus ring on rail items, clippy pass | inline | none | done (modal and tab-lip animations not added) | bbfdd06 |

## Log`.

#### S3.2 Typography
- **UI:** Geist (sans, OFL), Regular and SemiBold, added under `karkinos/assets/fonts/` and mapped to `FontFamily::Proportional` ahead of egui's defaults. Keep the emoji fallback.
- **Code:** Geist Mono Regular (existing). Map **Geist Mono Bold** (already embedded but unmapped, `fonts.rs:19-27`) to a named family `"mono-bold"`, and add a `"ui-semibold"` family for Geist SemiBold.
- Remove `faux_bold_label` (`title_bar.rs:363`) and every call to it; use the real bold families instead.
- **Scale (px):** 11 status/kbd · 12.5 UI secondary · 13.5 UI body · 15 section titles in modals · editor default 14 (user zoom unchanged) · 44 the empty-state wordmark only.
- Replace hardcoded `.size(11.0)` calls with named constants in a new `theme::type_scale` module.
- Sentence case everywhere. No letter-spaced caps.
- Startup budget: the added font files must keep cold start under 50 ms (README promise). Measure before and after, and record the numbers in `## Log`.

#### S3.3 Shape, spacing, depth
- **Radius by hierarchy:** window 12 · plates 10 · modals 12 · controls (buttons, inputs, tabs) 6 · pills and kbd chips fully round · selection 3.
- **Seam:** 6px everywhere between plates and between plates and the window edge (all four sides).
- **Spacing scale:** 2, 4, 6, 8, 12, 16, 24. Set `style.spacing` in `apply_visuals` (today it is never set): `item_spacing` (6,4), `button_padding` (8,4), `menu_margin` 6, `window_margin` 12, `interact_size.y` 26.
- **Depth:** no drop shadows on plates; edge light (`edge_light` and `edge_dark` 1px inner strokes) gives the depth. Modals and popovers keep one shadow: offset (0,12), blur 32, `#000000` α 110.
- **Focus:** every focusable control shows a 2px `accent` ring with 2px offset (`visuals.selection.stroke` and `widgets.*.bg_stroke` on focus).

#### S3.4 Token model
- Extend `Theme` (`theme.rs:166-193`) with the new tokens above. Remove the dead `panel_bg`.
- Each existing theme supplies values for every token. For Monokai, Dracula and OneDark, set `substrate` to their current `surface_bg` darkened 25%, and `plate`, `shell` and `raised` to their current bg, surface and elevated.
- Move **every** `Color32` literal outside `theme.rs` into a token or a derived helper. The baseline is ui.rs 70, editor_widget.rs 36, ui_source_control.rs 7, title_bar.rs 5 and ui_components.rs 4. Pure layout uses of `Color32::TRANSPARENT` may stay.

### S4 — Transparency (configurable)
- **Window:** `ViewportBuilder::with_transparent(true)` (`main.rs:130-134`). Override `App::clear_color` to return fully transparent. Plates, the substrate and the seams then paint their own alpha.
- **Setting:** `window_opacity: f32`, range **0.55–1.00**, step 0.05, default **1.00**. Persist it as the eframe Storage key `"window_opacity"` next to `editor_theme` (`ui.rs:2841-2845`) and load it in `main.rs:174-184`.
- **What the value scales:**
  - `substrate` alpha = `opacity`. Seams and window chrome become see-through first.
  - `shell` and `raised` alpha = `lerp(opacity, 1.0, 0.35)`.
  - `plate` (the editor canvas) alpha = `max(opacity, 0.88)`. This is a readability floor: code is always over a nearly solid plate whatever the desktop behind it is.
  - Text, icons, caret and selection are always fully opaque.
- **Controls:**
  - File menu → Appearance → "Window opacity" slider (0.55–1.00), next to the existing Theme submenu (`ui.rs:3423`).
  - Command palette entries: "Preferences: Increase window opacity", "Preferences: Decrease window opacity", "Preferences: Reset window opacity".
  - The change applies live, with no restart.
- **Unsupported compositor or WSLg:**
  - WSL forces software GL (`main.rs:126-128`), and transparency may be ignored there or render black.
  - If the platform helper detects WSL, keep `with_transparent(true)` and the slider, and add the hint "Transparency depends on your compositor" under the slider.
  - Never crash or change layout because of it.
  - Verify on WSLg and on one native Wayland compositor, and record the results in `## Log`.
- **Out of scope:** background blur. egui and winit have no portable blur, so do not fake it.

### S5 — Layout: plates and seams
```
┌ substrate ──────────────────────────────────────────────────────────────┐
│ ◇ karkinos   ⌕ Search files  Ctrl+P            ▶ run  ⚙ build   ─ □ ✕ │  title zone (36px, on substrate, no fill)
│  main.rs  ui.rs ╭─ theme.rs ─╮  app.rs                 src › theme.rs   │  tab zone (30px): only the active tab is a plate lip
│┌rail┐┌sidebar plate───┐╭───────── editor plate ──────────────────────╮ │
││ ▣  ││ Explorer        ││  12 │ fn apply_visuals(...)                   │ │
││ ⌕  ││ ▸ src           ││  13 │                                         │ │
││ ⑂  ││ ▸ crates        ││     │                                         │ │
││ ⬚  ││                 ││     │                                         │ │
││    ││                 │╰─────────────────────────────────────────────╯ │
││ ◐  ││                 │╭ dock plate: Terminal · Problems · Debug ─────╮ │
││ ⚙  ││                 ││ $ cargo build                               │ │
│└────┘└─────────────────┘╰─────────────────────────────────────────────╯ │
│  ⑂ main  ✓ 0  ⚠ 2      Ln 12, Col 4   UTF-8   LF   Rust      ◐ 90%       │  status lives IN the bottom seam (22px, no fill)
└─────────────────────────────────────────────────────────────────────────┘
```

#### S5.1 Title zone (36px)
- No fill: it is substrate, so it becomes transparent along with the substrate.
- Keep logo, name, search pill, Cargo actions and window controls.
- The search pill is `raised`, fully round, 28px tall and centered in the free width.
- Window controls are 46×36. Close hover uses `danger`.

#### S5.2 Tab zone (30px)
- Inactive tabs are text only on substrate (`text_muted`, `text` on hover).
- The **active tab is a lip of the editor plate**: same fill as `plate`, top corners rounded 6, no gap to the plate below, and a 2px `accent` line on its top edge. This replaces the current 2px bottom underline.
- The breadcrumb is right-aligned in `seam_text`.
- The File menu button moves into the title zone, left of the search pill.

#### S5.3 Rail (replaces the 44px activity bar, `ui.rs:749`)
- A 40px-wide `shell` plate.
- Top group: Explorer, Search, Symbols, Source control, Extensions.
- Bottom group, filling the space that is empty today:
  - Opacity quick toggle (`◐`): click cycles 100% → 85% → 70%, and a long press or right click opens the slider.
  - Toggle dock.
  - Settings (opens the File → Appearance submenu).
- The active item uses a `raised` 32×32 square with radius 6 and an `accent` icon.

#### S5.4 Sidebar plate
- `shell` fill. Default width 260 (range 200–550), unchanged.
- Section title in UI SemiBold 13.5.
- **When `SidebarTab::None`**, the plate disappears and the seam closes. Do not leave its width as a gap.

#### S5.5 Editor plate
- `plate` fill, radius 10 (the top-left corner stays 0 under the active tab lip).
- Gutter: same fill as the plate, separated only by a 1px `edge_dark` line.
- Scrollbar: an overlay 6px wide (10px on hover), thumb `text_muted` α 90, no track. This fixes the white α10 track that fails non-text contrast.

#### S5.6 Minimap (off by default, unchanged toggle)
- When on, it sits **inside** the editor plate as a right column with no extra gap.
- The viewport box is `accent` α 28 with a 1px `accent` α 90 border.

#### S5.7 Dock plate
- `shell` fill, a separate plate below the editor with a 6px seam between them.
- Tabs are a segmented pill control (existing) using the new tokens.
- **When hidden, it takes zero height.** Remove the forced full-height padding at `ui.rs:2035`; content fills the plate, and the empty states in S6 fill the rest.

#### S5.8 Status seam (22px)
- No plate. The text is `seam_text`, drawn directly on the substrate in the bottom seam.
- Pills only for interactive items: branch, problems, opacity percentage. Clicking the percentage opens the slider.

#### S5.9 Modals and popups
- `raised`, radius 12, with the shadow from S3.3.
- Backdrop: `substrate` α 150, not black α130.
- The autocomplete popup (`editor_widget.rs:3266-3333`) uses `raised`, `edge_light` and `text` tokens instead of its hardcoded `#202228` and `#1a1c22`.

### S6 — Empty space policy (no accidental gaps)
#### S6.1 Empty editor: the constellation (the one bold element)
- **Trigger:** the active buffer is untitled, empty and unmodified.
- **What it replaces:** the watermark in `draw_watermark` (`ui.rs:2769-2788`), which also ignores the theme today.
- **Composition (left-aligned, asymmetric):**
  - **Left column**, starting at 12% from the left and 22% from the top:
    - The wordmark "karkinos" in Geist Mono Bold 44, `text` α 85.
    - Under it, three actions as text buttons, each with a kbd chip: "Open folder" (Ctrl+K Ctrl+O, or the existing binding), "Find a file" (Ctrl+P) and "Run a command" (Ctrl+Shift+P).
    - If a recent workspaces list exists in app state, show up to 5 entries under the actions. If it does not, omit the list; do not add persistence for it.
  - **Right side:** the Cancer asterism drawn as vector art, anchored to the bottom-right quadrant at about 45% of the plate height.
    - Five stars: Acubens, Al Tarf, Asellus Australis, Asellus Borealis and Iota Cancri, using their real relative positions.
    - Stars are filled circles of radius 2.5–4 in `accent`.
    - The joining lines are 1px `accent` α 60.
- **Behavior:**
  - The caret stays active. The first keystroke hides the composition instantly, with no animation.
  - Clicking an action runs its command.
  - The composition hides when the plate is narrower than 520px, keeping only the actions.

#### S6.2 Empty sidebar states (use `empty_state`, `ui_components.rs:557`)
| State | Text | Action |
|---|---|---|
| No folder open | "No folder open" | "Open folder" button |
| Search with no query | "Type to search across the workspace" | none |
| Search with no results | "No matches for “{query}”" | "Clear filters" when filters are set |
| No symbols | "This file has no symbols" | none |
| Source control, clean | "Working tree clean" | none |

#### S6.3 Empty dock states
| Tab | Text | Action |
|---|---|---|
| Problems with none | "No problems in open files" | none |
| Debugger idle | "Start debugging" | Button that starts debugging (F5) |
| Terminal with no session | none | Create one automatically |

#### S6.4 Seams and window edges
- **Hard rule:** any visible space that is not a 6px seam, a plate's internal padding (12px) or the S6.1 composition is a bug.
- This covers collapsed panels: they release their space, with no leftover strips.

### S7 — Motion
- Motion only answers a user action.
- **Durations:** dock open/close 140 ms ease-out (height) · modal open 120 ms (opacity 0→1, scale 0.98→1) · active tab lip moves with 120 ms (x position) · opacity changes apply instantly.
- **Reduce motion:** add `reduce_motion: bool`, persisted as the Storage key `"reduce_motion"`, default false, toggled under File → Appearance. When it is true, set `style.animation_time = 0`.
- Nothing animates on startup (50 ms budget).

### S8 — Accessibility (WCAG 2.1 AA)
- **Text contrast:** all text tokens are ≥ 4.5:1 on the surface they sit on, and syntax comments are ≥ 3:1. Pin these pairs in theme tests.
- **Non-text contrast:** `accent` focus ring, scrollbar thumb, gutter marks and tab lip line are ≥ 3:1 against their background (1.4.11).
- **Transparency:** contrast is only guaranteed for `plate` content, which is why `plate` has the 0.88 floor. Chrome text on the translucent substrate is guaranteed only at opacity 1.00. Document this in the hint text.
- **Keyboard:**
  - Rail items, the opacity slider, empty-state actions and dock tabs are reachable and operable by keyboard.
  - The slider moves by 0.05 with the arrow keys.
  - Focus is always visible (S3.3).
- **Targets:** clickable controls are at least 24×24 (rail items 32×32, window controls 46×36).
- **Readability:** UI body text is ≥ 12.5px. The current 11px labels may stay only for status and kbd chips.

### S9 — Current design critique (input for the implementer, not a requirement)
| Finding | Severity | Addressed by |
|---|---|---|
| 120+ hardcoded `Color32` literals outside the theme, so themes look inconsistent (autocomplete, scrollbar, git, diagnostics) | 🔴 | S3.4 |
| Fake bold (text drawn twice, 0.6px apart) blurs at small sizes, and egui's default Ubuntu-Light at 11px reads weak | 🟡 | S3.2 |
| The activity bar is a 44px column with empty space below its icons | 🟡 | S5.3 |
| The dock pads to full height even when empty, and the empty buffer shows a theme-blind watermark | 🟡 | S5.7, S6.1 |
| Scrollbar track (white α10) fails 1.4.11 non-text contrast | 🟡 | S5.5 |
| Every theme shares the same `border_subtle` and `badge_bg` (white α18 and α14), so themes lose their identity | 🟢 | S3.4 |
| What works: the three-level elevation, the pill status bar and the floating find widget. Keep them and re-tokenize them. | ✅ | n/a |

## Tasks
| ID | Specs | Work | Route | Risk | Status | Commit |
|---|---|---|---|---|---|---|
| T1 | S3.1, S3.3, S3.4, S8 | Token model, `Tidepool` theme, port the other 4 themes, `apply_visuals` spacing/radius/focus, contrast tests | inline | item 6 is mitigated by contrast tests; update the pinned-palette tests (`theme.rs:457,475`) intentionally | pending | |
| T2 | S3.4 | Replace every hardcoded `Color32` outside theme.rs with tokens | inline | none | pending | |
| T3 | S3.2 | Geist UI font and real bold families, remove faux bold, type scale constants, measure startup | inline | item 5 (embedded asset size and startup budget) | pending | |
| T4 | S4, S8 | Transparent viewport, `clear_color`, `window_opacity` persistence, slider, palette commands, alpha mapping, WSL hint | inline | item 5 (platform and compositor behavior) | pending | |
| T5 | S5 | Plates and seams layout: title/tab zones, tab lip, rail, sidebar, editor, minimap, dock, status seam, modals | inline | none | pending | |
| T6 | S6 | Constellation empty state, sidebar and dock empty states, collapse-to-zero rules | inline | none | pending | |
| T7 | S7, S8 | Motion, `reduce_motion`, keyboard and focus pass, final a11y verification | inline | none | pending | |

Order: T1 → T2 → T3 → T4 → T5 → T6 → T7. Each task gets its own Conventional Commit, with tests alongside.

## Log
- **L1 (2026-11-29, user, verbatim):** "ponte la primera, la segunda y la cuarta para rediseñar toda la estetica del editor pero solo deja pensado en algun archivo para que otro agente pueda implementarlo a detalle, quiero que tenga una estetica moderna, que se le pueda configurar transparencia y que no queden espacios vacios y si los hay que sean de acuerdo a un diseño vanguardista"
- **L2:** The spec was written with the frontend-design, design-critique and accessibility-review skills. The baseline map (egui 0.27, no transparency, no settings struct, 22 theme tokens, unmapped Geist Mono Bold) came from a read-only exploration with path:line evidence cited above.
- **L3, proposed decisions for the implementer to confirm with the user if in doubt:**
  - A new `Tidepool` theme instead of mutating Graphite, so users with a persisted theme see no surprise.
  - An opacity floor of 0.55 for the window and 0.88 for the editor plate.
  - No blur.
  - Geist as the UI font, which adds font assets.
- **Next step:** the implementer creates the branch and starts T1.
- **L4 (2026-11-29, user, verbatim):** "implementalo tu y comitea y subelo"
- **L5, implementation notes and deviations from the spec:**
  - Token names `bg`, `surface_bg` and `elevated_bg` were kept instead of renaming them to `plate`, `shell` and `raised`; they mean the same thing, and the rename would have touched every file with no visible change. The dead `panel_bg` token was removed.
  - Raised surfaces (menus, popups, modals) get a 0.92 opacity floor, not the plain `lerp` from S4, so menu text stays readable over the editor.
  - `interact_size` was left at egui's default instead of 26px, to avoid inflating explorer and menu rows; `item_spacing`, `button_padding`, `menu_margin` and `window_margin` follow S3.3.
  - The File menu stays at the left of the tab strip instead of moving to the title zone. The tab strip is now laid out after the side panels, so it spans only the editor plate and the active-tab lip lands on it.
  - The opacity rail icon is drawn as vector strokes, because "◐" is missing from Geist and egui's fonts.
  - The `type_scale::TITLE` constant was dropped because nothing used it.
- **L6, verification:**
  - `cargo test --workspace`: 304 passed and 2 ignored (karkinos), 178 passed (karkinos-core).
  - `cargo clippy -p karkinos --all-targets` reports no warnings.
  - Contrast pairs from S3.1 and S8 were measured and pinned in `theme.rs` tests (Tidepool `text_muted` on `raised` is 4.99:1, `seam_text` on `substrate` 6.34:1, comments on `plate` 4.51:1).
  - Screenshots were taken of the X11 window under WSLg with an isolated HOME. The empty editor, an open file at 70% opacity, the rail and the seams render as designed.
- **L7, pending checks:**
  - Real window transparency was not observed: the capture drops alpha, and WSLg uses software GL. It needs checking on a native Wayland or X11 compositor.
  - Cold-start time with the two added Geist files (+254 KB) was not measured.
  - The debugger idle state, the modal open animation and the tab-lip animation from S6.3 and S7 were not implemented.
- **Next step:** the user reviews the branch and verifies transparency on a native compositor.
- **L8 (2026-11-29, user, verbatim):** "quiero que rediseñes el tema y que mejores la calidad del diseño de los botones, hay botones que el contorno parece pixeleado y el tema parece muy palido"
- **L9, analysis and changes (S3.1 and S3.3 revised):**
  - Pixelated outlines: egui 0.27 does not snap rects to the pixel grid, so a centered 1 px stroke on a fractional edge splits across two pixels at half alpha. Confirmed on a 4x screenshot of the title bar buttons.
  - Resting, hovered and open egui widgets have no outline. A fill one step above `raised` separates them, and hover and press lighten it toward `text`. Only keyboard focus keeps the 2 px accent ring. Text inputs became a recessed well (`Theme::well()`, the panel at half light) instead of an outlined box.
  - Hand-painted controls (pills, segmented control, search field, chips, rail focus ring, title bar icons) use `snap_rect_to_pixels`, `crisp_stroke_rect` and `crisp_point` in `theme.rs`.
  - Pale theme: Tidepool is deeper and more saturated. The S3.1 table above holds the new values. Run is the amber primary button (`ui_components::primary_button`).
  - Tests: new `botones_sin_contorno_fino_y_con_relleno_visible`, `crisp_stroke_rect_cae_en_pixeles_enteros`, `crisp_point_centra_trazos_impares_en_el_pixel`; palette test updated. The input-well contrast floor is 1.1, not 1.2, because Dark and Monokai panels are already near black.
  - Verification: `cargo test -p karkinos` 307 passed, clippy clean, before/after screenshots compared on WSLg X11. Modals with inputs (Quick Open) were not opened in the capture.
