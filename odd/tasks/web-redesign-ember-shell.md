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
| `--tide-amber` | `#FFB53D` | the app's accent | Only inside code and editor mockups |

Rules:
- Text on dark is `--nib` (≥ 12:1 on `--shell`). Secondary text on dark is `--nib` at 72% opacity, and must stay ≥ 4.5:1.
- Text on paper is `--paper-ink` (≥ 12:1 on `--nib`).
- `--ember` on `--shell` is used for links and focus (≥ 4.5:1). `--carapace` is never used for small text on dark: it fails 4.5:1.
- Measure every pair with a contrast checker and record the values in this document's Log. If one fails, adjust only lightness.
- Code samples use the app's Tidepool syntax colors (keyword `#FFB53D`, type `#55DDF2`, string `#B6EE70`, comment `#6E979C`, number `#FF8C68` on `--tide`). The site then shows the real editor look.

### S4 — Typography
- One family, the same as the app: **Geist** for everything and **Geist Mono** for code only.
  - Self-host the woff2 files under `docs/assets/fonts/` (the app already ships Geist; reuse the files from `karkinos/assets/fonts/` when present, otherwise use the official Vercel release, which is under the OFL).
  - No Google Fonts request.
- Weights: 400 for body, 600 for UI, 800 for display.
- Scale (px, desktop / mobile): wordmark 168/64 · h2 56/34 · h3 24/20 · body 18/17 · small 15/14 · code 15/14.
- Line height: body 1.6, display 0.95.
- The display wordmark "Karkinos" in the hero is set in Geist 800 with tight tracking (−0.04em). Its letterforms are **cut by one diagonal facet**: a `clip-path` polygon removes a sliver along a 12° line, echoing the logo's facets. This is the type treatment that carries the personality.
- Sentence case everywhere. Line length ≤ 70ch.

### S5 — Layout and sections (left aligned; the editor mockup is the only centered object)
```
┌ dark: shell ──────────────────────────────────────────────────────────────┐
│ ◆ Karkinos            Features  Speed  Extensions  Download   [GitHub]     │  nav, transparent → shell-2 on scroll
│                                                                           │
│ KARKINOS ← huge wordmark, faceted cut     ┌─ tide frame, one chamfer ───┐ │
│ A text editor with a hard shell.          │ fn main() {   ← written     │ │
│ Native Rust. Starts in under 50 ms.       │   ...           by the nib  │ │
│ [Download for Windows] [Linux] [Build]    └─────────────────────────────┘ │
│ cargo install --git …  [Copy]                                             │
└──────────────── angled bottom edge (12°) ─────────────────────────────────┘
┌ paper: nib ───────────────────────────────────────────────────────────────┐
│ What it does                                                              │
│ ── Cargo, LSP, DAP built in        (text column)   [screenshot tabs]      │  features as a two-column "spec sheet",
│ ── Inlay hints and code actions                                           │  not a grid of identical cards
│ ...                                                                       │
└───────────────────────────────────────────────────────────────────────────┘
┌ dark: shell ── Speed ─────────────────────────────────────────────────────┐
│ Benchmark table, Karkinos column highlighted with an ember facet rail     │
└───────────────────────────────────────────────────────────────────────────┘
┌ paper ── Extensions ──────────────────────────────────────────────────────┐
│ Open VSX marketplace · color themes · "Works in Karkinos" badges (true)   │
│ Engine status: phase 2 of 3 (honest, no claims that Prettier runs yet)    │
└───────────────────────────────────────────────────────────────────────────┘
┌ dark ── Download ── three install steps (a real sequence, numbered) ──────┐
└ footer: small ring mark, license, links ──────────────────────────────────┘
```

Sections, keeping all current real content (`docs/index.html`):
1. **Nav.** The new mark (S7) plus the text links. The active item is underlined with the three-line nib motif. A sticky bar becomes `--shell-2` with a 1 px `--carapace` bottom edge after scrolling 24 px.
2. **Hero** (dark). Wordmark, one-line promise, three download buttons and the `cargo install` copy box (keep the `copyCargoCommand` behavior).
   - The right column is an editor mockup in the app's colors. It is built in HTML and CSS, not an image, so it stays sharp and themable.
   - The primary button is `--carapace` fill with `--nib` text; hover lights it to `--ember`. The secondary buttons are outlined `--nib` at 40%.
   - Copy: headline "Karkinos"; promise "A text editor with a hard shell." The subline must use the real numbers from the benchmarks section, no new claims.
3. **What it does** (paper). The 8 current features become a two-column spec sheet.
   - The left column is the feature title, and the right column holds one or two sentences. Rows are separated by `--paper-line` hairlines.
   - Each title is preceded by a short three-line nib glyph. Use a glyph, not a number, because features are not a sequence.
   - Beside it sits the existing screenshot switcher (`switchScreenshot`, 5 SVGs) in a `--tide` frame with one chamfered corner.
4. **Speed** (dark). Keep the benchmark table and its numbers exactly as today.
   - Restyle: no zebra stripes and no vertical borders. Rows have `--shell-2` hairlines.
   - The Karkinos column gets an `--ember` 3 px rail on its left edge, and its values are in `--nib` 600.
   - On mobile the table becomes stacked rows with the metric as the row title.
5. **Extensions** (paper). The marketplace, color themes from VS Code extensions, and "Works in Karkinos" compatibility before download.
   - One honest status line about the extension engine: "Running VS Code extensions is in progress: the engine runs extension JavaScript today; editor features come next."
6. **Download** (dark).
   - Windows `.zip`, Linux `.tar.gz` and build from source, as three cards with one chamfered corner each. These are the only "cards" on the page.
   - The update instructions follow as numbered steps; they are a real sequence.
7. **Footer** (shell). Small ring mark, MIT/license line, GitHub link and release link.

Section edges:
- The bottom edge of each dark band is cut at 12° with `clip-path`, alternating direction. That is the facet device; it is the only decoration.
- The angle tops out at 6 vw tall, so it never eats content on mobile.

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
  - landmarks;
  - one `h1`;
  - visible focus (a 2 px `--ember` ring with a 2 px offset) on every interactive element;
  - working keyboard support in the screenshot tabs (arrow keys, `aria-selected`);
  - `alt` text on every image;
  - every contrast as in S3.
- Responsive at 360, 768, 1024 and 1440 px. No horizontal scroll.
- Keep every existing link URL, the `copyCargoCommand` and `switchScreenshot` behavior, and the update instructions text, but restyle them.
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
