# Karkinos Text Editor

An ultra-lightweight, high-performance modern text editor written in Rust with `eframe`/`egui`.
Engineered to start in under 50 ms with minimal system resource consumption, native multi-tab support, balanced B-Tree Rope text buffers (`ropey`), fuzzy file navigation, lightweight multi-language syntax highlighting, and modern editing ergonomics. Runs natively on Linux (Wayland & X11) and under Windows WSLg.

## 📦 Project Structure

```text
karkinos/                  # GUI crate (eframe/egui)
├── Cargo.toml
├── assets/
│   └── logo.png           # Embedded logo with adaptive transparency cutout
└── src/
    ├── main.rs            # Entry point, native window setup, persisted storage
    ├── app.rs             # EditorApp: state, tabs, commands, palette, watchers
    ├── ui.rs              # Layout: title bar, sidebar, editor, dock, modals
    ├── editor_widget.rs   # Editor rendering, input, gutter, folding, minimap
    ├── title_bar.rs       # Frameless title bar with vector icons
    ├── syntax.rs          # Language detection, tokenizers, layout cache, colorizer
    ├── syntax_table.rs    # Table-driven highlighter for 29 more languages (Python, Go, Shell, YAML, TOML…)
    ├── theme.rs           # Theme palettes (Tidepool, Dark, Monokai, Dracula, One Dark), tokens and opacity
    ├── quick_open.rs      # Async fuzzy file finder (Ctrl+P)
    ├── document_service.rs# Tabs, buffers, save/close orchestration
    ├── lsp_service.rs     # LSP bridge: hover, code actions, rename, diagnostics
    ├── cargo_service.rs   # Cargo pipeline panel
    ├── dap_service.rs     # Debug Adapter Protocol panel
    ├── extension_themes.rs# Installed .vsix catalog and VS Code theme mapping
    ├── terminal_service.rs# Multi-tab PTY dock
    ├── ast_worker.rs      # Background tree-sitter parser
    ├── git_status_worker.rs
    ├── git_diff_worker.rs
    └── util.rs            # Byte formatters, goto calculations, WSL detection

crates/karkinos-core/      # UI-agnostic engine
└── src/
    ├── buffer.rs          # Rope text buffer with O(1) COW snapshots
    ├── undo.rs            # Chunked undo stack
    ├── document.rs        # Document model
    ├── text_ops.rs        # Editing primitives
    ├── ending.rs          # Line-ending detection and serialization
    ├── syntax_ast.rs      # Tree-sitter highlighting, scopes, symbols
    ├── workspace_search.rs# Workspace search, filters, and multi-file replace
    ├── git_status.rs      # Git status, commit/stage, unified diffs
    ├── git_diff.rs        # Myers line diff for gutter marks
    ├── lsp.rs             # LSP JSON-RPC types and client
    ├── dap.rs             # DAP client
    ├── cargo.rs           # Cargo runner
    ├── terminal.rs        # PTY terminal emulator
    ├── plugin.rs          # Plugin trait and manager
    ├── open_vsx.rs        # Open VSX registry client
    ├── vsix.rs            # Bounded in-memory .vsix (ZIP) reader
    ├── extension_manifest.rs # Extension package.json and compatibility
    ├── vscode_theme.rs    # VS Code color theme parser (JSONC, include, scopes)
    └── platform.rs        # Platform helpers
```

## ⚙️ Requirements

- [Rust and Cargo](https://rustup.rs/) (2021 edition).
- **Native Linux** (Wayland or X11) or **Windows with WSL / WSLg**.

## 🚀 Building and Running

```bash
cd karkinos

# Development mode
cargo run

# Open a file directly
cargo run -- src/main.rs

# Build optimized production binary
cargo build --release
```

The resulting executable will be located at `target/release/karkinos`.

## 🐧 Install on Arch Linux (AUR)

Karkinos is packaged on the AUR as `karkinos-bin`: it installs the prebuilt Linux binary from the latest GitHub release, so a system update also updates Karkinos.

```bash
yay -S karkinos-bin      # or: paru -S karkinos-bin
```

The package `provides` and `conflicts` with `karkinos`, so it replaces a previous source build instead of living next to it. Once installed, `yay -Syu` / `paru -Syu` keeps it up to date with the rest of the system. When Karkinos was installed this way, its in-app update button does not replace `/usr/bin/karkinos`; it runs `yay -S karkinos-bin` (or `paru -S karkinos-bin`) in the integrated terminal.

### Maintaining `karkinos-bin`

Publishing is automatic. The `aur` job in `.github/workflows/release.yml` (`scripts/release-workflow.yml` is the same file) takes `packaging/aur/karkinos-bin/PKGBUILD`, sets `pkgver` from the tag, replaces `sha256sums` with the SHA-256 of the four release files, regenerates `.SRCINFO` with `makepkg --printsrcinfo` and pushes both to `ssh://aur@aur.archlinux.org/karkinos-bin.git`. It only runs when the `AUR_SSH_PRIVATE_KEY` secret exists; without it the job is skipped and the release still publishes.

In the repository the PKGBUILD is a template: `pkgver` is a local reference and `sha256sums` is `('SKIP' 'SKIP' 'SKIP' 'SKIP')` because the checksums can only be computed from the published assets. Never publish that `SKIP` version; the workflow always fills it in. To inspect the current metadata locally: `cd packaging/aur/karkinos-bin && makepkg --printsrcinfo`.

One-time setup, for the maintainer:

1. **Create the AUR account** at <https://aur.archlinux.org/register/>.
2. **Create a key pair used only by CI** (no passphrase, because the runner cannot type one):
   ```bash
   ssh-keygen -t ed25519 -C "karkinos release" -f ~/.ssh/karkinos_aur -N ""
   ```
3. **Register the public key**: AUR → *My Account* → *SSH Public Key*, paste the whole content of `~/.ssh/karkinos_aur.pub` and save. (An account can hold several keys, so this does not break your personal one.)
4. **Create the `karkinos-bin` package** once, if it does not exist yet: either push the first `PKGBUILD` + `.SRCINFO` yourself to `ssh://aur@aur.archlinux.org/karkinos-bin.git` (the `aur` job does exactly that on the first release), or upload a `PKGBUILD` at <https://aur.archlinux.org/submit/>. After the first push the workflow keeps it updated.
5. **Add the repository secret**: GitHub → *Settings* → *Secrets and variables* → *Actions* → *New repository secret*, name `AUR_SSH_PRIVATE_KEY`, value = the complete content of the private key file `~/.ssh/karkinos_aur`, including the `-----BEGIN` and `-----END` lines.
6. **Tag a release** (`git tag vX.Y.Z && git push origin vX.Y.Z`) and check that the *Publish karkinos-bin to the AUR* job is green.

Never commit the private key. The workflow passes it through an environment variable (never interpolated into a script, so it cannot leak into the log), writes it to a `0600` file inside the ephemeral runner and deletes that file when the step ends.

## 🎨 Appearance

Karkinos uses the **Carapace** design: the rail, sidebar, editor and bottom panel are rounded plates floating over the window background, separated by 6px seams. The status bar sits in the bottom seam.

- **Themes**: Tidepool (default for new installs), Dark (Graphite), Monokai, Dracula and One Dark. Change them in *File → Appearance* or with `Preferences: Theme: …` in the Command Palette.
- **Window opacity**: 55–100% in 5% steps, saved between sessions.
  - *File → Appearance → Window opacity* or the gear button at the bottom of the rail opens the slider.
  - The half-disc button on the rail cycles 100% → 85% → 70%.
  - The Command Palette has `Preferences: Increase window opacity`, `Decrease window opacity` and `Reset window opacity`.
  - The code area never drops below 88% so it stays readable. Transparency depends on your compositor and may have no effect on WSLg.
- **Reduce motion**: *File → Appearance → Reduce motion*, or `Preferences: Toggle reduce motion` in the Command Palette, turns off UI animations.
- **Fonts**: Geist for the interface and Geist Mono for code, both under the SIL Open Font License (`karkinos/assets/fonts/OFL.txt`).

## 🖍️ Syntax Highlighting

Karkinos detects the language from the file extension, from well-known file names (`Dockerfile`, `Makefile`, `CMakeLists.txt`, `PKGBUILD`, `.bashrc`, `Gemfile`, `Cargo.lock`…), and from the shebang or header of files without an extension (`#!/usr/bin/env python3`, `<?php`, `<?xml`).

Supported languages: Rust (with Tree-sitter), C, C++, Java, JavaScript / TypeScript, SQL, HTML, CSS, Markdown, JSON, Python, Go, Shell, TOML, YAML, Ruby, PHP, C#, Kotlin, Swift, Lua, Dockerfile, Makefile, XML, Scala, Dart, Haskell, Elixir, Perl, R, Zig, PowerShell, INI, Clojure, CMake, Protocol Buffers, Groovy, Julia and Nix.

Highlighting works line by line. A block comment or string that continues onto the next lines is colored only on the line where it starts.

## 🧩 Extensions

The Extensions sidebar downloads packages (`.vsix`) from [Open VSX](https://open-vsx.org) into `~/.karkinos/extensions`. Karkinos reads each package without unpacking it and shows on its card what it contributes.

- **Color themes work.** A package's themes appear in File → Appearance → Theme under "From extensions", in the command palette as `Preferences: Theme: <name>`, and as `Apply` buttons on the package card in Installed. Karkinos remembers your choice between sessions. Turn on **Themes only** in the Marketplace to search theme packages.
- **Everything else is marked as not supported.** Extensions that run JavaScript (language servers, formatters, debuggers) need VS Code's extension host, which Karkinos doesn't have. Grammars, snippets and icon themes aren't supported yet. The card in Installed says which case applies.

Deleting a package removes its themes. If one of them was active, Karkinos switches back to the default theme.

## ⌨️ Main Keyboard Shortcuts

### Files and Tabs
- `Ctrl+N` — New document (prompts to save unsaved changes)
- `Ctrl+T` — New tab
- `Ctrl+W` — Close active tab
- `Ctrl+Tab` / `Ctrl+Shift+Tab` — Cycle through open tabs
- `Ctrl+P` — Quick Open project file finder
- `Ctrl+Shift+P` / `F1` — Command Palette (fuzzy search over every registered action)
- `Ctrl+Shift+F` — Search across every file in the workspace (case sensitive, whole word, regex)
- `Ctrl+Shift+H` — Workspace search with the multi-file replace field expanded
- `Ctrl+Shift+G` — Git Source Control tab (status, stage all, commit, per-file diff)
- `Ctrl+Shift+O` — Jump to a symbol of the current document (functions, structs, enums, traits, methods, constants)
- `Ctrl+Shift+M` — Toggle the right-side minimap (off by default so the editor uses the full width)
- `Ctrl+S` — Save active document
- `Ctrl+Shift+S` — Save As...
- `Ctrl+Q` — Quit (with multi-tab unsaved changes protection)

### Editing and Navigation
- `Ctrl+Z` / `Ctrl+Y` — Undo / Redo
- `Ctrl+F` — Find & Replace bar
- `Ctrl+G` — Go to line number
- `Ctrl+/` — Toggle line or block comment
- `Ctrl+D` — Select the word under the caret; press again to add the next occurrence as an extra cursor
- `Alt+Click` — Add an extra cursor at the clicked position
- `Esc` — Collapse all extra cursors back to the primary one
- `Ctrl+Shift+D` — Duplicate line or selection downward
- `Tab` / `Shift+Tab` — Indent / dedent selected block or line
- `Ctrl+=` / `Ctrl+-` or `Ctrl+Wheel` — Editor font size zoom
- **Gutter click (line numbers)** — Selects the entire clicked line

### Layout and Panels
- `Ctrl+\` — Split the editor vertically (side by side); press again to close
- `Ctrl+Shift+\` — Split the editor horizontally (top / bottom)
- Drag the 6px divider to change the ratio
- Each pane keeps its own cursor and scroll over the same buffer
- `Ctrl+\`` — Toggle the Cargo console (moved from `Ctrl+\`)
- Terminal dock tabs: `＋` opens a new PTY, `✕` closes the active one; each tab keeps its own shell

## 📄 License

This project is distributed under the terms of the [Business Source License 1.1 (BSL 1.1)](LICENSE).
It grants free use, copying, modification, and compilation for personal, educational, development, and non-commercial evaluation purposes. For any commercial production use or distribution, a commercial license issued by the copyright holder is required.
