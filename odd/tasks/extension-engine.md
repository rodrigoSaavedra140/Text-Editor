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

### S4 — Review follow-ups (from L5)
- R4-001: when the reader thread stops on a stream-fatal error or EOF, the client marks itself dead.
  - `is_running()` returns false.
  - The new `last_error() -> Option<String>` returns the reason.
  - `request` on a dead client returns its id but sends nothing, as today.
  - A test drives a fake host that writes garbage to stdout, using `spawn_command` with a shell script.
- R4-002: host stderr is captured by a thread into a bounded ring of the last 200 lines. `stderr_tail() -> Vec<String>` exposes it. No file logging yet.
- R3-001: while a new search is running, the Marketplace keeps showing `Checking compatibility…` for old cards, never `Couldn't check compatibility`. Dropped `Pending` and `Failed` entries of the old search read as `Pending` until the new results arrive.

### S5 — Phase 2: JavaScript runtime in the host
Spec: ADR-001 decisions 2, 5 (CommonJS part) and 6.
- The host crate depends on `rquickjs` with the features needed for modules, the loader and bytecode (the latest 0.x). It is the only crate with a C dependency (QuickJS-ng is built with the existing gcc). The editor binary must not link it: `karkinos` must not depend on the host crate.
- New protocol bodies (requests and responses):
  - `LoadExtension { id: String, dir: String, main: String }` → `ExtensionLoaded { id }` or `Error`;
  - `Activate { id }` → `Activated { id, millis: u32 }` or `Error`;
  - notification from the host `Log { level: u8, message: String }` (console output).
- Runtime: one `rquickjs::Runtime` with a memory limit (256 MiB, configurable) and an interrupt handler.
  - The handler stops any single macrotask running longer than 2 s and reports `Error { code: TIMEOUT }`.
  - There is one `Context`.
- CommonJS loader:
  - `require` resolves relative paths (`./x`, `../x`), with `.js`, `.json` and `/index.js` resolution, and `node_modules` lookup upward inside the extension directory.
  - It never resolves outside the extension directory (canonicalized paths).
  - `module.exports`, `exports`, `__dirname` and `__filename` are available. Modules are cached per resolved path. Cycles get the partial exports, as in Node.
  - A built-in that doesn't exist yet throws `Error("module not supported yet: <name>")`.
  - Built-ins in this phase: `path` (posix), `events` (EventEmitter), `util` (format, inherits, promisify), and `vscode` (a stub object whose missing members throw a clear error).
- `console.log`, `info`, `warn` and `error` become `Log` notifications.
- Bytecode cache: each module source is compiled to QuickJS bytecode and stored in `<cache_dir>/<sha256 of source>.qjsc`. Later loads read the bytecode instead of parsing. The cache directory is passed in `Hello` through the new optional field `cache_dir: String` (empty means no cache), or, if the protocol change is cleaner, in `LoadExtension`.
- `Activate` calls `activate(context)` on the main module, where context is `{ subscriptions: [], extensionPath }`. If it returns a promise, the microtask queue is drained until it settles, within the 2 s budget.
- Acceptance tests use fixture extensions in the host crate's `tests/fixtures`:
  - a nested `require` graph;
  - a `node_modules` package;
  - JSON require;
  - a cycle;
  - an escape attempt (`require('../../outside')`) that returns `Error`;
  - an infinite loop in `activate` that is stopped by the watchdog, after which the host keeps answering `Ping`;
  - `console.log` arrives as `Log`;
  - a second load of the same source is faster with the cache.
- Report the activation times measured with and without the cache.

## Tasks
| ID | Specs | Route | Status | Commit |
|---|---|---|---|---|
| T1 | S2 | delegated writer (Writer trigger (b): parent context backstop), worktree at HEAD | done: RED (compile and behavioral), GREEN `cargo test -p karkinos` 341 passed after integration, clippy clean; assessed medium, `under_budget` | `ac41d0e` |
| T2 | S3 | delegated writer (Writer trigger (a): parallel with T1, disjoint surfaces; (b) context backstop), separate worktree at HEAD | done: RED against stubs, GREEN 28 new tests, `cargo test --workspace` green, clippy 0; p50 29 µs, host ready ~2 ms | see L4 |
| T3 | S4 | delegated writer, worktree at HEAD (parallel with T4, disjoint surfaces) | done: RED 3 failing, GREEN; R3-001 fixed in the service (the UI shows a skeleton while searching) | `c144e37` |
| T4 | S5 | delegated writer, worktree at HEAD (Risk: items 4 and 5: new C dependency, interrupt handling) | done: RED 14/15 against a stub engine, GREEN 17 runtime + 8 end-to-end + 14 protocol tests; `cargo tree -p karkinos` has no rquickjs | `723ef8a` |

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
- **L6 (2026-11-30), phase 2:**
  - Integration: `huge_console_output_and_error_messages_are_bounded` failed under the parallel suite in debug because it hit the 2 s watchdog (it passes alone in 1.8 s). The test now runs with its own 30 s budget; it checks output caps, not the watchdog. Two full workspace runs were green and clippy is at 0.
  - Measured (2.3 MiB module, release): 247 ms without cache, 66 ms with a warm cache.
  - Native review of `c6556ba..723ef8a`: assessed high with an escalation of item 5. The user answered "Revisar este cambio". Lenses: risk, resilience, reliability. Approved and acknowledged with `authority: burned` (lineage `review-046bce025dc5cc84`). Boundary moved to `723ef8a`.
  - Informational advisories for the next phase:
    - **R4-001 / R3-003:** the bytecode cache key is the source hash only, while the bytecode embeds the first filename. Add the path to the key.
    - **R4-002:** no cache eviction.
    - **R1-001:** all extensions share one context, so one can monkey-patch shared built-ins. Freeze the built-ins or use a context per extension.
    - **R3-001 / R3-002:** wall-clock assertions are flaky under load.
    - **R3-004:** the rejected and never-settled activate promises have no tests.
    - **R3-005:** the `KARKINOS_EXTHOST_MEMORY_MB` variable is untested.
- **Next step:** fix R4-001/R3-003, R1-001 and R3-001/R3-002. Then phase 3: unpack the VSIX on install, timers, and the `vscode` API phase 1 (commands, configuration, documents and edits, formatting), with Prettier as the acceptance test.

