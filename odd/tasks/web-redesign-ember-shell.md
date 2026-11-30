# Website redesign: "Ember & Nib"
Objective: redesign the Karkinos website (`docs/`, GitHub Pages) so it looks modern and has its own personality, rooted in the logo. Optionally redraw the logo as a vector mark. This document is the spec; other agents implement it.
Branch: create `feat/web-ember-nib` from `main` · Delivery: one PR per task below, stacked · Checks: the QA list in S9 (no Rust code changes).

## Specs

### S1 — User request (verbatim)
> "ahora haz un archivo para delegar la implementacion a otros agentes, quiero que rediseñes la web para que parezca moderna y tenga personalidad, puedes cambiar algunas cosas de la palesta pero que tenga referencia a el logo, si quieres puedes mejorar el logo, pero delega la implementacion a los otros agentes"

Acceptance, derived only from S1:
- S1.a Modern look with a clear personality, not a template.
- S1.b The palette references the logo. It may change from today's.
- S1.c An improved logo is optional; S7 proposes one.
- S1.d Implementation is delegated; this file is the brief.

### S2 — Subject and concept
- **Subject.** Karkinos is a native Rust code editor: fast cold start (< 50 ms), small memory, Cargo, LSP and DAP built in, an Open VSX marketplace, and a growing extension engine. The audience is Rust and systems developers on Windows and Linux. The page's job is to make them download it or build it.
- **Logo, as built today** (`docs/assets/logo.png`, `assets/karkinos.png`):
  - a faceted, low-poly crab in crimson-to-ember red;
  - cream eyes;
  - a fountain-pen nib held in one claw, writing three horizontal ink lines;
  - all inside a thin red ring, on black.
- **Concept, "Ember & Nib":** the crab is a hard shell that writes. The page borrows three things from the logo:
  1. **Facets.** Hard, angled planes are the structural device: section edges are cut at an angle, and panels have one chamfered corner. Nothing is "softly rounded everywhere".
  2. **The nib's three ink lines.** They are the one recurring motif: the hero's load animation, list markers for real sequences, and the underline of the active nav item.
  3. **Ink on paper.** The nib writes on cream paper, so the page alternates dark "shell" bands with cream "paper" bands where the product is explained. This breaks the all-dark default, and it is the page's most memorable trait.
- **Rejected defaults (do not drift back to them):**
  - **Near-black with a single red accent**, which is what a literal copy of the logo gives. The dark base is tinted oxblood; cream paper and the app's own Tidepool teal give the palette three poles.
  - **The current GitHub-like kit** (`#0d1117` grays, Inter, identical rounded cards, blue focus). Remove it.
  - **Generated-page tells:**
    - ALL-CAPS eyebrows above headings;
    - meta strings joined with middle dots;
    - a single highlighted word in a headline;
    - `→` appended to links;
    - monospace for small UI labels;
    - numbered markers on content that isn't a sequence;
    - fade-and-slide-up on every section;
    - gradient-text headlines (today's `gradient-text` goes away).

### S3 — Color tokens (replace `:root` in `docs/css/style.css`)
| Token | Hex | Source | Role |
|---|---|---|---|
| `--shell` | `#150A0A` | darkest logo red, nearly black | Page background for dark bands |
| `--shell-2` | `#22100E` | | Raised dark surfaces (panels, nav when scrolled) |
| `--carapace` | `#B3301E` | the logo's main body red | Large fills, facets, primary button |
| `--ember` | `#F0642E` | the logo's lit facets | Highlights, hover, focus ring, links on dark |
| `--nib` | `#EFDDC4` | the cream of the eyes and nib | Text on dark; background of paper bands |
| `--paper-ink` | `#2A1411` | ink on cream | Body text on paper bands |
| `--paper-line` | `#D9C2A3` | | Hairlines and table rules on paper |
| `--tide` | `#12333C` | the app's Tidepool shell | Code panels and the editor mockup frame |
| `--tide-plate` | `#09212B` | the app's Tidepool editor plate (`theme.rs`) | Code canvas inside the editor mockup |
| `--tide-amber` | `#FFB53D` | the app's accent | Only inside code and editor mockups |

Rules:
- Text on dark is `--nib` (`14.64:1` on `--shell`, `13.77:1` on `--shell-2`). Secondary text on dark is `--nib` at 72% opacity (`7.84:1` on `--shell`, `7.58:1` on `--shell-2`, ≥ 4.5:1).
- Text on paper is `--paper-ink` (`13.10:1` on `--nib`). Secondary text on paper is `--paper-ink` at 72% opacity (`6.03:1` on `--nib`).
- `--ember` on `--shell` (`6.08:1`) and `--shell-2` (`5.72:1`) is used for links and focus rings on dark bands. `--carapace` is never used for small text on dark (`3.11:1`, fails 4.5:1).
- On paper bands (`--nib`), links use `--carapace` (`4.71:1`, darkening to `--paper-ink` `13.10:1` on hover with underline) and focus rings use `--carapace` (`4.71:1`), never `--ember` (`2.41:1`, fails WCAG 1.4.11 and 1.4.3). Define a band-aware `--focus-ring` custom property (`--ember` on dark bands, `--carapace` on paper bands).
- Primary button default is `--nib` text on `--carapace` fill (`4.71:1`); on hover, fill shifts to `--ember` and text switches to `--shell` (`6.08:1` — keeping `--nib` on `--ember` would drop to `2.41:1` and fail WCAG AA).
- All pairs above are pre-verified in L4; if any token changes during implementation, re-measure with a contrast checker, adjust only lightness, and record the updated values in `## Log`.
- Code samples use the app's Tidepool syntax colors (text `#EEF8F6`, keyword `#FFB53D`, type `#55DDF2`, string `#B6EE70`, comment `#6E979C`, number `#FF8C68` on `--tide-plate` inside `--tide` chrome; comments hit `5.20:1` on `--tide-plate`). The site then shows the real editor look.

### S4 — Typography
- One family, the same as the app: **Geist** for everything and **Geist Mono** for code only.
  - Self-host Latin-subset `.woff2` files under `docs/assets/fonts/`. Note: `karkinos/assets/fonts/` currently ships TTF files for Geist 400/600 and Geist Mono 400/700, without Geist 800; convert/subset the existing weights and fetch Geist 800 (or Geist Variable `.woff2`) from the official Vercel release (OFL).
  - No Google Fonts request.
- Weights: 400 for body, 600 for UI, 800 for display.
- Scale (px, desktop / mobile): wordmark `clamp(4rem, 11vw, 10.5rem)` (64–168 px) · h2 56/34 · h3 24/20 · body 18/17 · small 15/14 · code 15/14.
- Line height: body 1.6, display 0.95.
- The display wordmark "Karkinos" in the hero is set in Geist 800 with tight tracking (−0.04em) and spans the full hero width above the two-column content split so it never collides with the editor mockup at 1024–1440 px. Its letterforms carry **one legibility-safe diagonal facet cut** along a 12° plane (chamfering only a deliberate edge sliver or crisp split hairline, verified legible at both 64 px and 168 px). This is the type treatment that carries the personality.
- Sentence case everywhere. Line length ≤ 70ch.

### S5 — Layout and sections (left aligned; the editor mockup is the only centered object)
```
┌ dark: shell ──────────────────────────────────────────────────────────────┐
│ ◆ Karkinos            Features  Speed  Extensions  Download   [GitHub]     │  nav, transparent → shell-2 on scroll (mobile menu <768px)
│                                                                           │
│ KARKINOS  ← full-width monumental wordmark (64–168px), 12° facet cut      │
│ A text editor with a hard shell.          ┌─ tide frame, one chamfer ───┐ │
│ Native Rust. Starts in under 50 ms.       │ fn main() {   ← written     │ │
│ [Download for Windows] [Linux] [Build]    │   ...           by the nib  │ │
│ cargo install --git …  [Copy]             └─────────────────────────────┘ │
└──────────────── angled bottom edge (capped 28–72px) ──────────────────────┘
┌ paper: nib ───────────────────────────────────────────────────────────────┐
│ What it does                                                              │
│ ── Cargo, LSP, DAP built in        (text column)   [screenshot tabs]      │  8 non-extension features as a two-column "spec sheet",
│ ── Carapace look & 39 languages                                           │  not a grid of identical cards (no decorative emojis)
│ ...                                                                       │
└───────────────────────────────────────────────────────────────────────────┘
┌ dark: shell ── Speed ─────────────────────────────────────────────────────┐
│ Benchmark table, Karkinos column highlighted with an ember facet rail     │
└───────────────────────────────────────────────────────────────────────────┘
┌ paper ── Extensions ──────────────────────────────────────────────────────┐
│ Open VSX marketplace · color themes · "Works in Karkinos" badges (true)   │
│ Engine status: phase 2 of 3 (honest, no claims that Prettier runs yet)    │
└───────────────────────────────────────────────────────────────────────────┘
┌ dark ── Download ── 3 chamfered cards (Win / Linux+AUR / Build 1-2-3) ────┐
│ Update Karkinos: two unnumbered options (Cargo --force | In-app updater)  │
└ footer: small ring mark, BSL-1.1 license, project & community links ──────┘
```

Sections, keeping all current real content (`docs/index.html`):
1. **Nav.** The new mark (S7) plus the text links (`#features`, `#benchmarks`, `#extensions`, `#downloads`, GitHub). The active item is underlined with the three-line nib motif. A sticky bar becomes `--shell-2` with a 1 px `--carapace` bottom edge after scrolling 24 px. Below 768 px, collapse the links behind an accessible menu toggle button (`aria-expanded`, `aria-controls`) so the header never overflows at 360 px.
2. **Hero** (dark). Full-width monumental `h1` wordmark "Karkinos" at top, followed by an asymmetric two-column layout: left column holds the one-line promise, subline, three download/build buttons, and the `cargo install` copy box (keep the `copyCargoCommand` behavior).
   - The right column is an editor mockup in the app's Tidepool colors (`--tide` frame + `--tide-plate` canvas). It is built in HTML and CSS, not an image, so it stays sharp and themable.
   - The primary button is `--carapace` fill with `--nib` text (`4.71:1`); hover shifts fill to `--ember` and text to `--shell` (`6.08:1`). The secondary buttons are outlined `--nib` at 40%.
   - Copy: headline "Karkinos"; promise "A text editor with a hard shell." The subline must use the real numbers from the benchmarks section, no new claims.
3. **What it does** (paper, `#features`). `docs/index.html` currently lists 9 features (including v0.3.0's *Carapace look & 39 languages*): *Open VSX Extension Marketplace* moves to **Extensions** (S5.5), and the remaining **8** features become a two-column spec sheet.
   - The left column is the feature title, and the right column holds one or two sentences. Rows are separated by `--paper-line` hairlines.
   - Each title is preceded by a short three-line nib glyph. Use a glyph, not a number, because features are not a sequence. Remove decorative emojis from titles, showcase tabs, and cards.
   - Beside it sits the existing screenshot switcher (`#showcase`, `switchScreenshot`, 5 SVGs) in a `--tide` frame with one chamfered corner.
4. **Speed** (dark, `#benchmarks`). Keep the benchmark table and all 11 rows/numbers (including `BSL-1.1 Open Source`) exactly as today.
   - Restyle: no zebra stripes and no vertical borders. Rows have `--shell-2` hairlines.
   - The Karkinos column gets an `--ember` 3 px rail on its left edge, and its values are in `--nib` 600.
   - On mobile the table becomes stacked rows with the metric as the row title.
5. **Extensions** (paper, `#extensions`). The Open VSX marketplace, color themes from VS Code extensions (One Dark Pro, Catppuccin, Night Owl…), and "Works in Karkinos" compatibility before download.
   - One honest status line about the extension engine: "Running VS Code extensions is in progress: the engine runs extension JavaScript today; editor features come next."
6. **Download** (dark, `#downloads`).
   - Windows `.zip`, Linux `.tar.gz` (also noting Arch Linux AUR: `yay -S karkinos-bin` / `paru -S karkinos-bin` per `README.md`), and Build from source, as three cards with one chamfered corner each. These are the only "cards" on the page. Only Build from source uses a numbered sequence (`1. Clone → 2. Build → 3. Run`), because it is a true step-by-step sequence.
   - The update instructions follow as two unnumbered alternatives (Cargo `cargo install --git … --force` with `copyCommand` button, and self-updating portable downloads from v0.2.85+ via the title-bar button) — unnumbered because they are choices, not sequential steps.
7. **Footer** (shell). Small ring mark, **BSL-1.1** (Business Source License 1.1) line — never MIT — plus all existing Project and Community links (`Source Code`, `GitHub Releases`, `BSL-1.1 License`, `Issue Tracker`, `Pull Requests`, `Open VSX Registry`).

Section edges:
- The bottom edge of each dark band is cut diagonally with `clip-path`, alternating direction. That is the facet device; it is the only decoration.
- Cap the cut height with `--facet-cut: clamp(28px, 4.5vw, 72px)` (a literal 12° angle at 1440 px would consume ~306 px) and pair it with matching bottom padding and background continuity so there is never a hairline seam gap or clipped content on mobile.

### S6 — Motion (one orchestrated moment)
- **On load, once**, the nib writes. Three ink lines draw left to right in the hero mockup (stroke-dashoffset, 900 ms total, staggered 120 ms). They then resolve into the first three lines of highlighted Rust code: the text fades in while the line strokes fade out.
- Everything else moves only in response to the user:
  - button hover lightens the fill in 120 ms;
  - the screenshot switcher crossfades in 180 ms;
  - the copy button changes its label to "Copied".
- `prefers-reduced-motion: reduce` shows the final state with no animation.
- No scroll-triggered reveals.

### S7 — Logo: vector redraw (optional, recommended)
Today's mark is a detailed raster painting. It loses its shape below 48 px, and it doesn't scale as a favicon. Deliver an SVG redraw that keeps the identity:
- **Construction:**
  - the crab's head as 7–9 flat triangular facets in two tones (`--carapace` body, `--ember` lit planes) plus a darker shade `#7A1D14`;
  - two cream eyes (`--nib`), angled down for the same stern look;
  - one claw holding the nib (cream with a `--paper-ink` slit);
  - three ink lines under it;
  - the ring is broken where the ink lines exit it, so the writing leaves the shell. Ring stroke = 4% of the diameter.
- **Variants** (files under `docs/assets/brand/`):
  - `mark.svg` is the full mark.
  - `mark-small.svg` (favicon, ≤ 32 px) keeps only the head facets, eyes and ring, with no pen.
  - `mark-mono.svg` is a single color through `currentColor`.
  - `favicon.ico` holds 16, 32 and 48 px; add `apple-touch-icon.png` (180 px) and `og-image.png` (1200×630: wordmark plus mark on `--shell`, with the facet cut).
- **Acceptance:**
  - it is recognizable at 16 px (render it and compare in the QA screenshots);
  - no gradients, at most 4 fills;
  - it works on `--shell` and on `--nib`;
  - the SVG is under 6 KB after `svgo`.
- **Out of scope:** replacing the app's window icon (`assets/karkinos.png`). Propose it in the PR description only.

### S8 — Implementation constraints
- Static site only: `docs/index.html`, `docs/css/style.css` and `docs/js/main.js`. No framework, no build step, no CDN.
- Performance budget:
  - JavaScript under 6 KB;
  - CSS under 30 KB;
  - total transfer for the first view under 400 KB, fonts included (subset Geist to Latin);
  - LCP under 1.5 s on a throttled "Fast 3G" Lighthouse run.
- Accessibility:
  - landmarks (`<header>`, `<nav>`, `<main>`, `<footer>`, skip link);
  - one `h1`;
  - visible focus (a 2 px `var(--focus-ring)` ring with a 2 px offset: `--ember` on dark bands, `--carapace` on paper bands) on every interactive element;
  - working keyboard support in the screenshot tabs (arrow keys, Home/End, `role="tablist"`, `role="tab"`, `aria-selected`);
  - `alt` text on every image;
  - every contrast as in S3.
- Responsive at 360, 768, 1024 and 1440 px. No horizontal scroll.
- Keep every existing link URL, the `copyCargoCommand`, `copyCommand`, and `switchScreenshot` behavior, and the update instructions text, but restyle them (remove the hardcoded `#3fb950` inline color and `'Copied! ✓'` from `main.js`; use a CSS state class and `"Copied"`).
- Copy: sentence case, plain verbs, and no claim that isn't true today. The extension engine status must stay honest, as in S5.5.

### S9 — QA (the last task; it closes the feature)
- Screenshots at the 4 widths, in dark and on paper bands, attached to the PR.
- Lighthouse report (performance, accessibility, best practices, SEO), each ≥ 95, attached.
- The contrast pairs from S3, recorded in the Log.
- Logo at 16, 32, 48 and 180 px, side by side with the old one.
- Check that the reduced-motion preference disables the load animation.

## Tasks
| ID | Specs | Owner files | Depends on | Route |
|---|---|---|---|---|
| T1 | S3, S4 | `docs/css/style.css` (tokens, base, typography), `docs/assets/fonts/` | — | writer A |
| T2 | S7 | `docs/assets/brand/`, `<link rel=icon>` tags in `docs/index.html` `<head>` only | — | writer B (parallel with T1) |
| T3 | S5.1–S5.2, S6 | hero and nav markup in `docs/index.html`, hero CSS block, `docs/js/main.js` | T1, T2 | writer A |
| T4 | S5.3–S5.7 | the remaining sections in `docs/index.html` and their CSS blocks | T1 | writer C (parallel with T3: separate CSS blocks marked with `/* == section: … == */` comments) |
| T5 | S8, S9 | fixes only | T3, T4 | verifier, then the owning writer |

Rules for the writers:
- Each writer touches only its owner files. `docs/index.html` is shared, so T3 and T4 edit disjoint regions bounded by the existing `<section>` tags.
- Read this file down to `## Log`, then report the S# covered and the measured numbers.

## Log
- **L1 (2026-11-30, user, verbatim):** see S1.
- **L2, current state:**
  - `docs/` is a GitHub-like dark kit: `#0d1117` grays, Inter and Fira Code from Google Fonts, `--rust-orange #de6432`, 8 identical feature cards, a gradient-text headline.
  - Content worth keeping: the download links, the `cargo install` box, the screenshot switcher with 5 SVGs, the benchmark table, the update instructions.
- **L3, design review against generated-page defaults:**
  - **First instinct:** "near-black + logo red" (default 2), revised to a tinted base plus cream paper bands plus Tidepool teal.
  - **Second instinct:** "feature card grid" (default 4), replaced by a spec-sheet list.
  - **Kept on purpose:** a single typeface (Geist), because it is the app's own UI font and the website then matches the product.
- **L4 (2026-11-30, pre-implementation design & WCAG 2.1 AA audit):**
  - **Measured contrasts (WCAG 2.1 AA):**
    - `--nib` on `--shell`: `14.64:1` (PASS ≥ 12:1) · `--nib` on `--shell-2`: `13.77:1` (PASS)
    - `--nib` @ 72% on `--shell`: `7.84:1` (PASS) · on `--shell-2`: `7.58:1` (PASS)
    - `--paper-ink` on `--nib`: `13.10:1` (PASS ≥ 12:1) · `--paper-ink` @ 72% on `--nib`: `6.03:1` (PASS)
    - `--ember` on `--shell`: `6.08:1` (PASS) · on `--shell-2`: `5.72:1` (PASS)
    - `--nib` on `--carapace` (primary button): `4.71:1` (PASS)
    - `--shell` on `--ember` (primary button hover, fixed from `--nib` on `--ember` which failed at `2.41:1`): `6.08:1` (PASS)
    - `--carapace` on `--nib` (links and `--focus-ring` on paper bands, fixed from `--ember` which failed at `2.41:1`): `4.71:1` (PASS)
    - Tidepool code on `--tide-plate` (`#09212B`): text `15.34:1`, keyword `9.44:1`, type `10.29:1`, string `12.22:1`, number `7.28:1`, comment `5.20:1` (all PASS; up from `4.20:1` comment on `#12333C`).
  - **Spec refinements applied:** fixed footer license (`MIT` → `BSL-1.1`), accounted for all 9 current features (8 in *What it does* + *Open VSX* in *Extensions*), added Arch Linux AUR (`karkinos-bin`) to the Linux download card, removed non-sequential numbering on update alternatives (kept numbering only on Build from source), moved the monumental 64–168 px wordmark to full width above the hero columns, capped angled section cuts to `clamp(28px, 4.5vw, 72px)`, added mobile nav toggle (`< 768 px`), removed decorative emojis, and preserved `copyCommand` without hardcoded `#3fb950`.
- **L5 (2026-11-30, delegated implementation via OpenCode `opencode-go/deepseek-v4.1-flash` + T5 QA):**
  - **Delegated tasks completed:** T1 (fonts + tokens/base CSS), T2 (vector brand suite + favicons + OG image + `<head>`), T3 (nav + hero + Tidepool mockup + load motion + `main.js`), T4 (`#features`, `#benchmarks`, `#extensions`, `#downloads`, `<footer>`), T5 (CSS specificity fix on `.primary-nav a.nav-github`, sticky `.showcase` ≥ 900 px, clean horizontal scroll on `.build-steps code`).
  - **Measured asset budgets (S8):**
    - `docs/js/main.js`: `5,970 B` (< 6 KB, `node --check` PASS)
    - `docs/css/style.css`: `27,792 B` (< 30 KB, `csstree-validator` PASS)
    - `docs/index.html`: `23,572 B` (`html-validate` PASS)
    - `docs/assets/fonts/`: `124,272 B` (5 Latin `.woff2` files: Geist 400/600/800 + Geist Mono 400/700, all `wOF2` verified)
    - `docs/assets/brand/`: `mark.svg` `2,344 B`, `mark-small.svg` `886 B`, `mark-mono.svg` `1,440 B` (all < 6 KB, 0 gradients, ≤ 4 fills), `favicon.ico` `6,123 B` (16/32/48 px), `apple-touch-icon.png` `9,968 B` (180×180), `og-image.png` `57,354 B` (1200×630)
    - First-view total transfer (Playwright network log): `181,860 B` (`177.6 KiB`, < 400 KB), `0` external requests, `0` console/HTTP errors.
  - **Measured QA checks (S9):**
    - Screenshots inspected at `360`, `768`, `1024`, and `1440 px` (full page, hero, mobile nav open, and old-vs-new logo comparison sheet at 16/32/48/180 px on `--shell` and `--nib`). Zero horizontal overflow (`scrollWidth == clientWidth`) at all 4 widths.
    - Interactive checks passed: sticky nav `.is-scrolled` after 24 px scroll; mobile nav open + `Escape` close; showcase keyboard navigation (`ArrowRight`, `End`) updating focus, `aria-selected`, and `#showcase-img`; both copy buttons switching to `"Copied"` + `.is-copied`.
    - Reduced motion (`prefers-reduced-motion: reduce`): `.editor-ink` hidden (`display: none`), `.line-1..3` immediately visible (`opacity: 1`, `animation-name: none`).
    - Fast 3G mobile throttling (Playwright CDP, 412×823, 1.6 Mbps / 150 ms RTT): FCP `652 ms`, LCP `652 ms` (< 1.5 s), CLS `0.039`; 0 missing `alt`, 0 empty links/buttons, intact heading hierarchy and landmarks. (Note: standalone `lighthouse@12` CLI hit `PROTOCOL_TIMEOUT` against WSL2 Chromium 159 / Node 20.6.1, so run Lighthouse once in desktop Chrome DevTools or CI before merging PR if a formal HTML Lighthouse attachment is required.)
- **L6 (2026-11-30, post-merge polish on `main` — logo redraw & UX bug fixes):**
  - **Brand suite redrawn from scratch** to faithfully match `docs/assets/logo.png`: symmetric faceted crab crown with crisp dark eye mask and stern almond eyes, sweeping curved pincers with clean dark negative space, diagonal fountain pen well clear of the left eye, cream nib with breather hole and slit, three staggered ink lines exiting a broken crimson ring. Self-contained `#150A0A` emblem backing (4 flat fills total: `#150A0A`, `#B3301E`, `#F0642E`, `#EFDDC4`, 0 gradients) so it reads cleanly on both `--shell` and `--nib`. Regenerated `mark.svg` (`3,940 B`), `mark-small.svg` (`804 B`), `mark-mono.svg` (`1,663 B`), `favicon.ico` (`6,458 B`, 16/32/48 px), `apple-touch-icon.png` (`12,958 B`, 180×180), and `og-image.png` (`62,440 B`, 1200×630 rendered with real Geist 800/600/400).
  - **Design & UX fixes:** replaced the oversized floating red triangle under `"Karkinos"` with a clean 12° beveled `--ember` facet bar; balanced `.hero-columns` (`1.08fr / 0.92fr`) and CTA padding so all 3 hero buttons sit on one row on desktop; added `section[id] { scroll-margin-top: 5rem }` so anchor jumps clear the sticky nav; replaced the fragile 5% IntersectionObserver sliver with an rAF scroll spy (`top->null`, `#features`, `#benchmarks`, `#extensions`, `#downloads` all verified); fused sticky header background with open mobile menu (`.menu-open`) and added outside-click close; added right padding on `.showcase-nav` clear of the top-right chamfer and `onload` synchronization in `switchScreenshot`; spanned the 3rd download card full width on tablet (`768–1023 px`) and prevented mid-command wrapping on inline AUR commands.
  - **Final measured sizes:** `docs/index.html` `23,572 B`, `docs/css/style.css` `27,722 B` (< 30 KB), `docs/js/main.js` `5,854 B` (< 6 KB); `0` console/HTTP errors, `scrollWidth == clientWidth` across 360/768/1024/1440 px.
