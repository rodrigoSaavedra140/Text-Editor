# Extension engine: compatibility before download and the extension host
Objective: show in the Marketplace whether an extension works before downloading it, then build the extension host that will run VS Code extensions, starting with its architecture.
Branch: `feat/vsix-extension-themes` (continues after `6e4cf30`) · Delivery: `ask-on-risk`, chain strategy `stacked-to-main` · Test runner: `cargo test --workspace`.

## Specs

### S1 — User requests (verbatim)
> "que se vea antes de descargar si esta soportado y hacer que esten soportados las extenciones tipo prettier y demas, quiero que se puedan usar"

> "se puede hacer la opcion 3 pero creando un motor nuevo en rust?"

> "haz lo de compatibilidad primero y luego empieza a hacer el motor pero para todas las apps, empieza creando la arquitectura, pensado en el mejor rendimeinto posible"

### S2 — Compatibility before download
- `OpenVsxExtension` gets `manifest_url`, read from `files.manifest` in the search response. It is empty when absent.
- `OpenVsxClient::fetch_manifest(url)` downloads a `package.json` over the existing https-only agent. It applies `is_safe_download_url`, a 10 s timeout and a 2 MiB limit.
- After every search, the service fetches the manifests of the results in the background, with at most 6 at a time.
  - Each result's compatibility is stored under `namespace.name@version`.
  - Results that arrive from an older search are ignored.
  - Nothing is fetched per frame.
- Every Marketplace card shows one line under its description, from `extension_themes::compatibility_label`:
  - `Themes { partial: false }` → `Works in Karkinos: N color theme(s)`
  - `Themes { partial: true }` → `Partly works: N color theme(s); other features need VS Code`
  - `NeedsExtensionHost` → `Not supported yet: needs the VS Code extension host (JavaScript)`
  - `UnsupportedContributions(list)` → `Not supported yet: contributes <list>`
  - `Empty` → `Nothing Karkinos can use`
  - while it is loading → `Checking compatibility…`
  - when it fails or there is no manifest URL → `Couldn't check compatibility`
- Lines that say it works use `success`, `Partly works` uses `warning`, and the rest use `text_muted`.

### S3 — Extension host architecture (phase 1)
Spec: `odd/adr/ADR-001-extension-host.md`, decisions 1, 3 and 8, and its performance budgets. This phase builds no JavaScript engine yet.

`crates/karkinos-exthost-protocol` is a new crate with no dependencies. It provides:
- frames: `u32` little-endian length plus payload, with a maximum frame of 64 MiB;
- `Message`: `Request { id: u32, body }`, `Response { id: u32, body }` and `Notification { body }`;
- bodies for phase 1:
  - `Hello { protocol_version: u32, client: String }` and `HelloOk { protocol_version: u32, host_pid: u32 }`;
  - `Ping { nonce: u64 }` and `Pong { nonce: u64 }`;
  - `Shutdown` and `ShutdownOk`;
  - `Error { code: u32, message: String }`;
- an encoder and decoder that allocate no intermediate JSON. Every malformed, truncated or oversized input returns `Err` and never panics. A round trip of every message is tested, plus fuzz-like truncation tests.

`crates/karkinos-exthost` is the host binary `karkinos-exthost`.
- It reads frames from stdin and writes frames to stdout.
- It answers `Hello` (rejecting an unknown protocol version with `Error`), `Ping` and `Shutdown`, then exits 0. It exits on EOF.
- It writes nothing else to stdout. Logs go to stderr.

The editor-side client is `karkinos-core/src/exthost_client.rs`.
- `ExtensionHostClient::spawn(host_path)` starts the process.
- A reader thread decodes frames into a channel.
- `request(body) -> u32` sends without blocking, and `poll() -> Vec<(id, body)>` drains without blocking.
- `shutdown()` sends `Shutdown` and waits at most 1 s, then kills the process.
- A test spawns the real host binary, performs the handshake, measures 1,000 ping round trips and reports p50 and p99. The ADR budget is p50 < 1 ms. The test asserts p50 < 5 ms so that slow CI machines don't fail it.

## Tasks
| ID | Specs | Route | Status | Commit |
|---|---|---|---|---|
| T1 | S2 | delegated writer (Writer trigger (b): parent context backstop), worktree at HEAD | done: RED (compile and behavioral), GREEN `cargo test -p karkinos` 341 passed after integration, clippy clean; assessed medium, `under_budget` | `ac41d0e` |
| T2 | S3 | delegated writer (Writer trigger (a): parallel with T1, disjoint surfaces; (b) context backstop), separate worktree at HEAD | done: RED against stubs, GREEN 28 new tests, `cargo test --workspace` green, clippy 0; p50 29 µs, host ready ~2 ms | see L4 |

## Log
- **L1 (2026-11-30, user, verbatim):** the three requests in S1.
- **L2, evidence:**
  - Open VSX exposes `files.manifest` per extension. For example, `https://open-vsx.org/api/esbenp/prettier-vscode/12.4.0/file/package.json` (it redirects) declares `main: ./dist/extension.js`.
  - The workspace has no ADRs yet, so ADR-001 lives in `odd/adr/`.
  - gcc is available, which phase 2 needs to build QuickJS.
- **L3, routing:**
  - Both units are delegated to writers in separate git worktrees created at HEAD, which isolates the builds.
  - The parent integrates, reviews and makes the commits.
  - The uncommitted redesign and syntax work stays untouched in the main checkout.
- **L4 (2026-11-30), results:**
  - T1 was committed as `ac41d0e` (medium, `under_budget`).
  - T2 was integrated: 28 new tests, with RED observed against stubs.
    - Measured: ping round trip p50 29 µs and p99 ~1–2.5 ms on WSL2 in debug; host ready ~2 ms median, 7.3 ms max.
  - Deviations accepted:
    - `request` hands frames to a writer thread, so the UI never blocks on a full pipe.
    - `spawn_command` exists for tests and for phase 2.
    - The end-to-end tests live in `crates/karkinos-exthost/tests/` and use `CARGO_BIN_EXE_karkinos-exthost`.
  - Risk of T2: item 4 (concurrency: threads and child processes), limited to the new code.
- **L5 (2026-11-30), native review:**
  - The slice `5550893..c6556ba` (21 files, 2,671 lines) was assessed high with an escalation of item 4. The consent was relayed and the user answered "Revisar este cambio".
  - Lenses: risk, resilience, reliability. Approved and acknowledged with `authority: burned` (lineage `review-67c3e41079feb03f`). Boundary moved to `c6556ba`.
  - Informational advisories, to fix first in phase 2:
    - **R4-001:** after a stream-fatal error the reader thread exits but `is_running()` stays true; the client should mark itself dead and surface the error.
    - **R4-002:** host stderr goes to null; route it to a log.
    - **R3-001:** old Marketplace cards show `Couldn't check compatibility` while a new search runs.
    - **R3-002:** `mark_superseded_packages` should compare versions.
    - **R3-003:** wall-clock assertions in tests may be tight on loaded CI.
    - **R1-001:** manifest fetches go to registry-supplied URLs without a click; consider restricting them to the Open VSX host.
- **Next step:** fix R4-001, R4-002 and R3-001; then phase 2 (QuickJS runtime, CommonJS loader, bytecode cache: ADR action items 4–5).
