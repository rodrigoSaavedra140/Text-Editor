# Downloaded extensions that work: color themes and honest compatibility
Objective: make packages downloaded from Open VSX do something real in Karkinos. Their color themes become selectable and are applied, and every package says what it contributes and whether Karkinos can use it.
Branch: `feat/vsix-extension-themes` (stacked on `feat/gui-redesign-carapace` at `b50b2a6`) · Delivery: `ask-on-risk`, chain strategy `stacked-to-main` · Test runner: `cargo test -p karkinos-core` and `cargo test -p karkinos`.

## Specs

### S1 — User request (verbatim)
> "fijate que cuando se descarguen las extenciones se implementen bien en la app y que funcionen"

### S2 — Chosen scope (verbatim answer to the scope question)
> "Temas + compatibilidad (Recomendado)": "Al descargar, Karkinos lee el paquete: sus temas de color aparecen en el menú de temas y en la paleta de comandos y se aplican al instante. En Installed cada paquete muestra qué aporta, y los que necesitan JavaScript se marcan como no compatibles en vez de aparentar que funcionan. Se suma un filtro de temas en el Marketplace."

Out of scope (the options not chosen): snippets, running JavaScript extensions, TextMate grammars, icon themes.

### S3 — Read packages safely (core: `crates/karkinos-core/src/vsix.rs`)
A `.vsix` is a ZIP archive. Karkinos reads it in memory and never extracts it to disk. It only reads the central directory and the entries it needs.

API:
```rust
pub const MAX_ARCHIVE_BYTES: u64 = 100 * 1024 * 1024;   // same limit as the download
pub const MAX_ENTRY_BYTES: u64 = 16 * 1024 * 1024;      // per entry, uncompressed
pub enum VsixError { Io(String), NotZip, Unsupported(String), Corrupt(String), TooLarge(String), MissingEntry(String) } // + Display, Debug, Clone, PartialEq
pub struct VsixArchive<R: Read + Seek> { .. }
impl VsixArchive<std::fs::File> { pub fn open(path: &Path) -> Result<Self, VsixError> }
impl VsixArchive<std::io::Cursor<Vec<u8>>> { pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, VsixError> }
impl<R: Read + Seek> VsixArchive<R> {
    pub fn entry_names(&self) -> Vec<String>;      // sorted
    pub fn contains(&self, name: &str) -> bool;
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, VsixError>;
    pub fn read_to_string(&mut self, name: &str) -> Result<String, VsixError>; // strips a UTF-8 BOM
}
```

Acceptance:
- End of central directory: signature `0x06054b50`, searched in the last `min(len, 22 + 65535)` bytes. No signature → `NotZip`.
- Multi-disk archives and ZIP64 markers (`0xFFFF` entry counts, `0xFFFFFFFF` sizes or offsets) → `Unsupported`.
- Archive larger than `MAX_ARCHIVE_BYTES` → `TooLarge`. Central directory larger than 16 MiB → `TooLarge`.
- Entry names must be valid UTF-8. An invalid name, or a duplicate name, makes the archive `Corrupt`.
- `read`: the local header (`0x04034b50`) gives the data offset (`offset + 30 + name_len + extra_len`, taken from the local header). Every range is bounds-checked against the file length.
- Encrypted entries (flag bit 0) → `Unsupported`. Flag bit 3 (data descriptor) is fine, because sizes come from the central directory.
- Methods: 0 (stored: compressed size must equal uncompressed size) and 8 (raw deflate through `miniz_oxide::inflate::decompress_to_vec_with_limit`). Any other method → `Unsupported`.
- Declared or real uncompressed size above `MAX_ENTRY_BYTES` → `TooLarge`, without allocating it. An inflated length different from the declared size → `Corrupt`.
- CRC-32 (IEEE, reflected polynomial `0xEDB88320`) is checked. A mismatch → `Corrupt`. It is implemented in the module, with no new dependency.
- An unknown entry → `MissingEntry(name)`. Invalid UTF-8 in `read_to_string` → `Corrupt`.
- It never panics on any input. Every prefix of a valid archive and random bytes return `Err`.
- The only new dependency allowed is `miniz_oxide = "0.8"` in `crates/karkinos-core/Cargo.toml` (0.8.9 is already in `Cargo.lock`).

### S4 — Package manifest and compatibility (core: `crates/karkinos-core/src/extension_manifest.rs`)
API:
```rust
pub struct ThemeContribution { pub label: String, pub ui_theme: String, pub path: String }
pub struct ExtensionManifest {
    pub publisher: String, pub name: String, pub display_name: String, pub version: String, pub description: String,
    pub themes: Vec<ThemeContribution>, pub has_code: bool,
    pub grammars: usize, pub snippets: usize, pub icon_themes: usize, pub languages: usize,
}
pub enum Compatibility { Themes { count: usize, partial: bool }, NeedsExtensionHost, UnsupportedContributions(Vec<&'static str>), Empty }
impl ExtensionManifest {
    pub fn parse(package_json: &str, nls_json: Option<&str>) -> Result<Self, String>;
    pub fn id(&self) -> String;                    // "publisher.name"
    pub fn compatibility(&self) -> Compatibility;
}
pub fn resolve_package_path(from_dir: &str, relative: &str) -> Option<String>;
```

Acceptance:
- `parse` accepts JSON with comments and trailing commas (through `vscode_theme::strip_jsonc`). A missing `name` → `Err`. `displayName` falls back to `name`.
- `%key%` placeholders in `displayName`, `description` and theme labels are resolved from `package.nls.json`. Values can be `"key": "text"` or `"key": {"message": "text"}`. An unresolved placeholder keeps its text without the `%` signs.
- `contributes.themes[]`: `path` is required (an entry without it is skipped). `label` falls back to the file stem of `path`. `uiTheme` defaults to `"vs-dark"`.
- `has_code` is true when `main` or `browser` is a non-empty string.
- `grammars`, `snippets`, `languages` are the lengths of those `contributes` arrays. `icon_themes` counts `iconThemes` plus `productIconThemes`.
- `compatibility()`:
  - themes > 0 → `Themes { count, partial }`, where `partial` is `has_code || grammars + snippets + icon_themes > 0`;
  - else `has_code` → `NeedsExtensionHost`;
  - else, if any of grammars, snippets, icon themes or languages are present → `UnsupportedContributions` with names in this fixed order: `"grammars"`, `"snippets"`, `"icon themes"`, `"language settings"`;
  - else `Empty`.
- `resolve_package_path("extension", "./themes/dark.json")` → `Some("extension/themes/dark.json")`.
  - It handles `./`, `../`, repeated `/`, and `\` (read as `/`).
  - It returns `None` for absolute paths (`/x`, `C:...`) and for any path that escapes the first segment of `from_dir` (`resolve_package_path("extension/themes", "../../x")` → `None`).

### S5 — VS Code color themes (core: `crates/karkinos-core/src/vscode_theme.rs`)
API:
```rust
pub type Rgba = [u8; 4];
pub enum ThemeKind { Dark, Light, HighContrastDark, HighContrastLight }   // + is_light()
pub struct TokenColorRule { pub scopes: Vec<String>, pub foreground: Option<Rgba> }
pub struct VsCodeTheme { pub name: Option<String>, pub kind: Option<ThemeKind>, pub colors: HashMap<String, Rgba>, pub token_colors: Vec<TokenColorRule>, pub default_foreground: Option<Rgba> }
impl VsCodeTheme {
    pub fn parse(entry_path: &str, load: &mut dyn FnMut(&str) -> Result<String, String>) -> Result<Self, String>;
    pub fn color(&self, key: &str) -> Option<Rgba>;
    pub fn first_color(&self, keys: &[&str]) -> Option<Rgba>;
    pub fn token_foreground(&self, scope: &str) -> Option<Rgba>;
}
pub fn parse_hex_color(s: &str) -> Option<Rgba>;
pub fn strip_jsonc(s: &str) -> String;
pub fn kind_from_ui_theme(ui_theme: &str) -> ThemeKind;
```

Acceptance:
- `strip_jsonc` removes `//` and `/* */` comments outside strings and trailing commas before `}` or `]`. Strings stay byte-for-byte equal, escapes included.
- `include` (a string) is resolved relative to the directory of `entry_path` with `resolve_package_path`.
  - The included theme is parsed first. The current file then overrides its `colors` keys, appends its `tokenColors` after the included rules, and wins for `name` and `type`.
  - Depth above 5 → `Err("theme include depth exceeded")`. A cycle → `Err("theme include cycle")`.
- `colors`: string values go through `parse_hex_color`. Invalid or null values are skipped.
- `tokenColors`:
  - An array of `{ scope?, settings: { foreground?, fontStyle? } }`. `scope` is a string (comma-separated selectors) or an array of strings.
  - A rule without `scope` sets `default_foreground`.
  - A string value (a path to a `.tmTheme`) is ignored and gives no rules.
- `type`: `"dark"` → Dark, `"light"` → Light, `"hc"`/`"hcDark"` → HighContrastDark, `"hcLight"` → HighContrastLight.
- `token_foreground(scope)`:
  - For each selector, only its last whitespace-separated segment counts. Selectors that contain `-`-prefixed exclusions, `|` or `(` are skipped.
  - A selector matches when `scope == selector` or `scope` starts with `selector + "."`.
  - The score is the number of dot segments in the selector. The highest score wins, and on a tie the later rule wins. Only rules with a foreground count.
- `parse_hex_color` accepts `#rgb`, `#rgba`, `#rrggbb` and `#rrggbbaa`, in any case. Anything else → `None`.
- `kind_from_ui_theme`: `"vs"` → Light, `"vs-dark"` → Dark, `"hc-black"` → HighContrastDark, `"hc-light"` → HighContrastLight, anything else → Dark.

### S6 — Mapping a VS Code theme onto Karkinos tokens (GUI: `karkinos/src/extension_themes.rs`)
The first key present wins. A color with alpha below 255 is composited over the color it is drawn on (`bg` for most tokens, `accent` for `on_accent`, `gutter_bg` for `gutter_text`), except `selection` and `active_line`, which keep their alpha.

A "raised" secondary text moves toward `text` in 10% steps until it reaches its threshold. If `text` itself can't reach it, it tries black and then white, and otherwise keeps the candidate with the best minimum contrast.

| Karkinos token | VS Code keys or scopes | Fallback |
|---|---|---|
| `bg` | `editor.background` | `#1E1E1E` for dark kinds, `#FFFFFF` for light kinds |
| `gutter_bg` | `editorGutter.background` | `bg` |
| `text` | `editor.foreground`, `foreground`, `default_foreground` | `#D4D4D4` dark, `#1F1F1F` light |
| `surface_bg` | `sideBar.background`, `activityBar.background`, `panel.background` | `bg` 15% toward black (dark) or 4% (light) |
| `substrate` | `editorGroupHeader.tabsBackground`, `titleBar.activeBackground` | `surface_bg` 25% toward black (dark) or 6% (light) |
| `title_bar_bg` | `titleBar.activeBackground` | `surface_bg` |
| `elevated_bg` | `editorWidget.background`, `menu.background`, `quickInput.background`, `dropdown.background` | `surface_bg` 8% toward `text` |
| `text_muted` | `descriptionForeground` | `text` 40% toward `bg`; then raised toward `text` until ≥ 4.5:1 on `bg`, `surface_bg` and `elevated_bg` |
| `gutter_text` | `editorLineNumber.foreground` | `text_muted`; raised until ≥ 3:1 on `gutter_bg` |
| `seam_text` | (derived) | `text_muted` raised until ≥ 4.5:1 on `substrate` |
| `accent`, `border_focus` | `focusBorder`, `button.background`, `activityBarBadge.background`, `textLink.foreground`, `editorCursor.foreground` (only colors with alpha ≥ 128 and at least 2:1 on `bg`) | keyword color, else `#3794FF` |
| `on_accent` | `button.foreground` when ≥ 4.5:1 on `accent` | black or white, whichever contrasts more |
| `caret` | `editorCursor.foreground` | `accent` |
| `selection` | `editor.selectionBackground` | `bg` 35% toward `accent` |
| `active_line` | `editor.lineHighlightBackground` | `text` at alpha 10 |
| `badge_bg` / `border_subtle` | (derived) | `text` at alpha 26 / 22 |
| `danger` / `warning` / `info` / `success` | `editorError.foreground`, `errorForeground` / `editorWarning.foreground` / `editorInfo.foreground` / `gitDecoration.addedResourceForeground`, `terminal.ansiGreen` | `#F14C4C` / `#CCA700` / `#3794FF` / `#73C991` |
| `syntax_keyword` | scopes `keyword.control`, `keyword`, `storage.modifier`, `storage` | `accent` |
| `syntax_type` | `entity.name.type`, `support.type`, `entity.name.class`, `storage.type`, `support.class` | `info` |
| `syntax_string` | `string` | `success` |
| `syntax_comment` | `comment` | `text_muted`; raised until ≥ 3:1 on `bg` |
| `syntax_number` | `constant.numeric`, `constant.language`, `constant` | `warning` |

- The theme kind comes from the theme's `type`, else from the contribution's `uiTheme`.
- Light kinds render with egui's light visuals. Karkinos decides this by the relative luminance of `bg` (≥ 0.4 means light), so builtins keep dark visuals.

### S7 — Choosing, applying and remembering an extension theme
- `ThemeMode` gets `Extension(u64)`, where the value is a stable FNV-1a hash of the theme key `"<publisher>.<name>/<label>"`. It is distinct per theme, so the line layout cache never reuses colors from another theme. `ThemeMode::ALL` keeps only the builtins.
- Every place that resolves the palette goes through the app (`EditorApp::base_theme()`), which looks up installed extension themes. An unknown hash falls back to the default builtin.
- File → Appearance → Theme lists the builtins, then a "From extensions" label and one radio per installed theme, labeled with the theme label.
- The command palette has one entry per installed theme: title `Preferences: Theme: <label>`, category `Theme`.
- Selecting applies the theme at once and sets the status to `Theme: <label>`. If the theme file can't be read, the status says `Couldn't read theme <label>: <error>` and the current theme stays.
- Startup reads only the package manifests and checks that each theme file exists in its package. A theme file is parsed the first time the theme is used, and the result is cached.
- A theme file above 2 MiB, or a theme plus its includes above 4 MiB, is not parsed. The read error says `theme file too large` or `theme files too large`.
- Two themes with the same label in one package: the second is skipped with the theme error `<label>: duplicate label in this package`.
- Reloading the catalog while an extension theme is active clears the line layout cache. If the active theme can no longer be read (a newer version ships it broken), Karkinos switches to the default builtin and sets the status to `Couldn't read theme <label>: <error>`.
- Persistence:
  - The new storage key `editor_extension_theme` holds the theme key while an extension theme is active, and is empty otherwise.
  - `editor_theme` always holds a builtin (the default while an extension theme is active).
  - At startup the stored extension theme is restored if it is still installed. If it is not, Karkinos uses the builtin and sets the status to `Extension theme not found: <key>`.
- Deleting the package of the active theme switches to the default builtin and sets the status to `Theme <label> was removed with its package`.

### S8 — Installed list shows what each package does
- Each downloaded package card shows its display name (the file name if it can't be read), publisher, version, and one line about what it contributes:
  - `N color theme(s)`; when `partial`, followed by `Its other features need VS Code.`;
  - `Not supported: needs the VS Code extension host (JavaScript).`;
  - `Not supported yet: contributes <list>.`;
  - `Nothing Karkinos can use.` for `Empty`;
  - `Couldn't read this package: <error>`.
  - A declared theme whose file is missing from the package adds `Couldn't read <label>: missing <entry>.`
  - An older version of a theme package whose themes come from a newer installed version says `N color theme(s). Version <newer> is installed and used instead.` and is not marked as not supported.
- A theme package shows one `Apply <label>` pill per theme; the active theme's pill uses the primary style. Deleting still works.
- The "N installed" counter and the Marketplace "downloaded" state use a cached catalog.
  - The catalog is loaded at startup, after a download finishes, after a delete, and when the Installed segment is opened. It is never reloaded per frame.
- When a theme package finishes downloading, the status says `Downloaded <name>: N color theme(s). Apply from Installed or File → Appearance → Theme.`

### S9 — Marketplace themes filter
- A `Themes only` toggle sits next to the Search button. When it is on, the search adds `category=Themes` and allows an empty query.
- When it is off, nothing changes: an empty query still searches `rust`.

### S10 — Documentation
- The README explains what downloaded extensions can do in Karkinos (color themes), what they can't (JavaScript extensions, grammars, snippets, icon themes), and where to apply themes.

### S11 — Test isolation (assumption needed for testability)
- `ExtensionsService` keeps its directory in a field (default `~/.karkinos/extensions`), so tests use temporary directories.
- The existing tests that wrote into the real `~/.karkinos/extensions` and into `~/algo` (`extensions_service.rs:256`, `:288`) move to temporary directories, and keep asserting the same behavior.

## Tasks
| ID | Specs | Route | Status | Commit |
|---|---|---|---|---|
| T1 | S3 | delegated writer A, isolated worktree (Writer trigger (a): independent unit, disjoint surface, ~350 lines) | done: RED 29 failing against stubs, GREEN 29 tests, integrated; core suite 255 | `dc42c31` |
| T2 | S4, S5 | delegated writer B, isolated worktree (Writer trigger (a)) | done: RED 20/22 and 23/25 failing against stubs, GREEN 22 + 25 tests, core suite 226 after integration, clippy clean | `a1dea3d` |
| T3 | S6, S7 | inline (depends on T1 and T2) | RED 8 failing against the mapping stub, GREEN after the mapping; app suite 330 passed | `5550893`, `939d5fb` |
| T4 | S8, S9, S10, S11 | inline | done: `search_url` RED then GREEN; Installed UI test green; README updated; HOME-writing tests moved to temp dirs | `690fdd3` (S9 core), `5550893`, `939d5fb` |
| T5 | S3–S11 | independent verifier (whole feature, focus on T1, Risk item 2), parent spot check, real package check | done: S3–S11 PASS, no blockers; advisories A1, A3–A6 fixed (RED 4 failing, GREEN 335 passed), A2 accepted | fixes in `5550893` |

## Log
- **L1 (2026-11-29, user, verbatim):** "fijate que cuando se descarguen las extenciones se implementen bien en la app y que funcionen"
- **L2 (2026-11-29, user choice, verbatim):** "Temas + compatibilidad (Recomendado)"
- **L3, findings before writing:**
  - A download only writes `~/.karkinos/extensions/<name>-<version>.vsix` (`extensions_service.rs:139-167`), and nothing reads it again. Installed lists the file name and size (`ui_extensions.rs:160-176`).
  - Plugins are compiled Rust (`crates/karkinos-core/src/plugin.rs`). There is no JavaScript host, so VS Code code extensions can't run.
  - `flate2` and `miniz_oxide 0.8.9` are already in `Cargo.lock`.
  - The line layout cache is keyed by `ThemeMode` (`syntax.rs`, `LineLayoutCache::get_or_insert`), so an extension theme needs its own `ThemeMode` identity.
  - `ui.rs` reads `self.theme_mode.theme()` directly at 5 sites (`ui.rs:40, 607, 689, 2044, 2803`).
  - Palette commands are a static `&'static str` table (`app.rs:585`).
  - Existing tests write into the real HOME (`extensions_service.rs:256`, `:288`).
- **L4, routing:**
  - T1 and T2 are delegated in parallel to two writers in isolated worktrees, because they compile in the same crate.
  - T3 and T4 are inline.
  - The unrelated uncommitted work from earlier requests (theme redesign, syntax languages) stays uncommitted. Work-unit commits stage only this feature's hunks.
- **L5 (2026-11-29, user choice, verbatim):** "PRs apilados a main (Recomendado)". Planned slices: (1) T1 `vsix.rs`; (2) T2 manifest and theme parsers; (3) T3 themes in the app; (4) T4 Installed and Marketplace UI plus docs.
- **L6, evidence and refinements:**
  - The real Open VSX API accepts `category=Themes` with `sortBy=downloadCount&sortOrder=desc` (`totalSize` 2162). The category also returns icon themes (`PKief.material-icon-theme`, `vscode-icons`), which Installed marks as not supported.
  - S6 refinement: an accent candidate also needs at least 2:1 contrast on `bg`, so an almost invisible `focusBorder` is skipped.
  - The old `compact_card` component lost its only caller (the Installed list) and was removed together with its test. `is_vsix_installed` was removed: the Marketplace checks the cached catalog.
  - S8 refinement: the active theme's `Apply` pill uses the primary style.
- **L7, T2 integrated:** writer B worked from `44d2d24`, an ancestor of HEAD; `karkinos-core` is identical between the two. Its two files were copied and `lib.rs` got its two `pub mod` lines. Choices where S4 and S5 were silent: an empty `name` counts as missing; empty values fall back like missing ones; only a whole-value `%key%` is a placeholder; a malformed `package.nls.json` is ignored; an include resolves from the directory of the file that declares it; `ThemeKind` is `Copy`. Parent spot check: `resolve_package_path` keeps the first segment as a floor and rejects absolute and drive paths.
- **Next step:** integrate T1, observe RED for the S6 mapping tests against the stub, implement the mapping, then run the full suites.
- **L8 (usage limit reached, work paused):**
  - T1 was integrated by hand: the `lib.rs` patch hit the T2 lines, so `pub mod vsix;` and `miniz_oxide = "0.8"` were added directly. The `Cargo.lock` diff only adds `miniz_oxide 0.8.9` to karkinos-core.
  - Verification so far: `cargo test -p karkinos-core` ok, 255 passed. `cargo test -p karkinos` ok, 330 passed, 2 ignored.
  - Pending, in order:
    1. Fix the clippy findings: `cargo clippy -p karkinos -p karkinos-core --all-targets` prints 4 warning or error lines, not reviewed yet.
    2. Remove `#[allow(dead_code)]` from `theme::contrast_ratio`, which is now used at runtime.
    3. Run the T5 independent verifier on T1 (Risk item 2).
    4. Check with real packages (Night Owl, One Dark Pro, Catppuccin, material-icon-theme) and take screenshots.
    5. Make the work-unit commits with `stage_feature_hunks.sh` (scratchpad), which leaves the pending redesign and syntax hunks unstaged.
    6. Update the Engram mirror (`odd/vsix-extension-themes/tasks`), which is stale since L5.
    7. Remove the two agent worktrees under `.claude/worktrees/` and the writer's scratch dirs (`miniz-probe`, `vsix-check`, `fixture`, `infozip.zip` in the session scratchpad).
- **L9 (2026-11-30), real packages and startup cost:**
  - Five real Open VSX packages were downloaded into a scratch HOME: Night Owl 2.1.1, One Dark Pro 3.20.7, Catppuccin 3.19.0, Material Icon Theme 5.40.0 and Prettier 12.4.0.
  - Night Owl, One Dark Pro and Catppuccin give 4, 5 and 4 themes, with their real colors (One Dark Pro: bg `#282C34`, keyword `#C678DD`, string `#98C379`). Their light variants are detected as light.
  - Prettier and Material Icon Theme both get `Not supported: needs the VS Code extension host (JavaScript).` (Material Icon Theme also has a `main`).
  - Parsing every theme at startup took 20 ms for the five packages; opening an archive and reading its manifest takes under 0.6 ms. Decision: parse a theme the first time it is used (`ExtensionTheme::palette`, cached). Measured after the change: the catalog loads in 2.0 ms, the first palette takes 1.75 ms and a cached one 100 ns.
  - New test `un_tema_roto_se_lista_pero_avisa_al_aplicarlo`. It was written together with the lazy refactor, so no separate RED was observed for it.
  - End to end: the real binary with the scratch HOME and `editor_extension_theme = "sdras.night-owl/Night Owl"` in `app.ron` starts with Night Owl. The sampled editor pixel is `#011627`, Night Owl's `editor.background`.
  - Clippy findings fixed: `InstalledPackage.size` removed (the new card does not show it); `with_dir` and `list_installed_vsix` are `#[cfg(test)]`; `contrast_ratio` lost its `#[allow(dead_code)]`.
  - `cargo test -p karkinos`: 331 passed, 2 ignored. Clippy on both crates is clean.
  - The writers' worktrees and branches were removed after a byte comparison with the integrated files (0 commits of their own).
- **Next step:** wait for the T5 verifier, then make the work-unit commits and run `gentle-ai review assess` on each.
- **L10 (2026-11-30), independent verification (T5):**
  - Verdict: S3–S11 PASS, no blockers.
  - Evidence:
    - Byte-for-byte reads of archives written by Python `zipfile` and Info-ZIP `zip`.
    - Every hostile archive returned the specified error kind.
    - 20,000 random buffers and 60,000 mutations, with no panic.
    - 40,000 random themes against an independent implementation of S6.
    - A full `cargo test -p karkinos` with an empty `HOME` left it empty.
    - The baseline differential shows the builtin themes, the palette ids and the `query=rust` URL unchanged.
  - Advisories fixed in one batch (RED: 4 new tests failing; GREEN: `cargo test -p karkinos` 335 passed, clippy clean):
    - **A1:** a hostile 16 MiB theme JSON peaked at 288 MiB (1.6 GiB through an include chain). Theme files are now capped at 2 MiB each and 4 MiB with includes, before parsing.
    - **A3:** the S6 compositing sentence now matches the code: a color is composited over what it is drawn on.
    - **A4:** secondary text can move toward black or white when `text` itself can't reach the threshold.
    - **A5:** a repeated label in one package becomes a theme error instead of being silently dropped.
    - **A6:** reloading the catalog with an extension theme active clears the line layout cache.
  - Accepted:
    - **A2:** the inflate buffer of `decompress_to_vec_with_limit` can reach up to about 2× `MAX_ENTRY_BYTES` (33 MB) before `TooLarge`. It stays bounded, and the over-limit size is never allocated.
    - **A7:** notes only. The four karkinos-core `ipc` tests that fail with a long `TMPDIR` are pre-existing and unrelated.
- **L11 (2026-11-30), commits and native review (RDD on, default):**
  - `dc42c31` feat(core): read .vsix packages in memory with strict limits.
    - Assessed high (Cargo.lock change plus escalation of item 2). The consent was relayed and the user answered "Revisar este cambio" (granted).
    - Lenses: risk, resilience, reliability. Approved: risk and resilience reported no findings; reliability gave one informational advisory (inflate at the exact limit).
    - Acknowledged with `authority: burned` (lineage `review-a3bf2830124b7252`). Boundary moved to `dc42c31`.
  - `a1dea3d` feat(core): parse VS Code extension manifests and color themes. Assessed medium, `under_budget` (pending in the slice).
  - `690fdd3` feat(core): search Open VSX by category. Assessed medium, `under_budget`.
  - `5550893` feat(ui): apply color themes from downloaded extensions.
    - The slice `dc42c31..5550893` (13 files, 3,252 lines) was assessed high (`process_boundary` in `main.rs`). The user answered "Revisar este cambio" (granted).
    - Lenses: risk, resilience, readability, reliability. Approved with 6 informational advisories, then acknowledged with `authority: burned` (lineage `review-3b2bb32ca166e5d7`). Boundary moved to `5550893`.
    - Its tree was also built in isolation (without the pending redesign and syntax hunks): `cargo test -p karkinos` 326 passed, and clippy was clean.
  - `939d5fb` fix(ui): follow-up for the review advisories.
    - R3-001: an older version of a theme package says which version is used instead, not "Not supported".
    - R3-002: reloading with an unreadable active theme falls back to the default with a status.
    - R2: two doc comments corrected and the duplicated mode check merged.
    - RED: 3 failing; GREEN: 336 passed, clippy clean. Assessed medium, `under_budget` (pending).
  - Not done, as separate later work: R4, moving catalog loading off the UI thread. It measures 2 ms with five real packages.
  - Work-unit commits staged only this feature's hunks. The pending redesign and syntax changes stay uncommitted in the working tree.
- **L12, delivery plan (stacked-to-main, nothing pushed):**
  - PR 1: `dc42c31` (1,387 lines).
  - PR 2: `a1dea3d` + `690fdd3` (1,459 lines).
  - PR 3: `5550893` + `939d5fb` + this document.
  - Every PR is above 400 lines. One slicing pass found no cohesive split: each unit is one module with its tests (more than half of the lines are tests), and the UI unit is coupled to the service API change. Recommendation: `size:exception` for all three.
  - The branch sits on `feat/gui-redesign-carapace` (unmerged), so PR 1 targets that branch until it lands on `main`.
- **Next step:** the user decides push and PRs. Pending outside this feature: the uncommitted redesign (theme and buttons) and syntax-highlighter changes.

