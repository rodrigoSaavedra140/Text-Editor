# ADR-001: Extension host for VS Code extensions

**Status:** Accepted (architecture phase)
**Date:** 2026-11-30
**Deciders:** project owner

## Context
- Karkinos downloads VS Code extensions from Open VSX. Only their declarative color themes work today (`odd/tasks/vsix-extension-themes.md`).
- Most extensions (Prettier, ESLint, language tools) are JavaScript programs. They run inside VS Code's extension host: Node.js plus the `vscode` API.
- The user asked for an engine "para todas las apps", built in Rust, "pensado en el mejor rendimiento posible".
- Running JavaScript always needs a JavaScript engine. What we own in Rust is everything around it: the host, the `vscode` API, the Node built-ins and the bridge to the editor.

Constraints:
- The editor must keep its cold start under 50 ms (README promise). It must never block a frame on an extension.
- A misbehaving extension (infinite loop, crash, leak) must not freeze or crash the editor.
- The editor binary should not grow by tens of MB for users who never run an extension.

## Decision
1. **Out-of-process host.** A separate binary, `karkinos-exthost`, runs every extension. The editor starts it lazily, on the first activation event, never at startup. One host process serves all extensions, as in VS Code.
2. **QuickJS as the JavaScript engine,** through `rquickjs` (QuickJS-ng), and only inside the host binary.
   - Each extension's code is compiled once to QuickJS bytecode and cached on disk (keyed by SHA-256), so later activations skip parsing.
   - A runtime memory limit and an interrupt handler (watchdog) stop runaway code.
3. **Binary framed protocol over stdin/stdout,** in a dependency-free crate, `karkinos-exthost-protocol`.
   - Each frame is a length-prefixed, little-endian record. Messages are requests and responses (with `u32` ids) plus notifications.
   - There is no JSON on hot paths. A document is sent in full once on open, then only as incremental edits.
4. **A layered `vscode` API.**
   - Value types (Position, Range, Uri, EventEmitter, Disposable…) live in a JavaScript shim inside the engine, with no IPC.
   - Side effects (register providers, apply edits, show messages, read configuration) are Rust "ops" that become protocol messages.
   - The API grows in phases, ranked by how often real extensions use it.
5. **Node compatibility layer.**
   - A CommonJS `require` resolves modules inside the extension directory. The extension is unpacked once on install with `VsixArchive`, under the existing path guards.
   - Built-ins are implemented in Rust ops plus JS: `path`, `events`, `util`, `fs`, `os`, `child_process`, `timers`, `buffer`, `url`, and a `crypto` subset.
6. **Host event loop.** One JavaScript thread runs a macrotask queue (IPC messages, timers, completions from fs and process worker threads). The QuickJS job queue (microtasks) is drained after each macrotask.
7. **Activation events from the manifest** (`onLanguage:*`, `onCommand:*`, `workspaceContains:*`, `onStartupFinished`, `*`) decide when the editor starts the host. `*` and `onStartupFinished` wait for the first idle frame after startup.
8. **Editor side.** A non-blocking client in `karkinos-core` owns the child process. A reader thread decodes frames into a channel that the UI polls each frame, like the LSP and terminal services.

## Options considered

### Process model
| Option | Isolation | Latency | Editor impact |
|---|---|---|---|
| **Separate host process (chosen)** | A crash or hang can't take the editor down; the process can be killed and restarted | One IPC hop per call (~tens of µs with binary frames) | None until first activation |
| In-process JS thread | A panic or hang in the engine can take the editor down | Zero-copy | The engine links into the editor binary and its startup |

### JavaScript engine
| Option | Size | Startup | Throughput | Notes |
|---|---|---|---|---|
| **QuickJS-ng / rquickjs (chosen)** | ~1 MB | < 1 ms per context | Interpreter; enough for formatters and linters | Bytecode caching; memory limits; interrupt handler |
| V8 / deno_core | +30–50 MB | ~10–30 ms (snapshots help) | JIT, fastest | Heavy build; a Node compat layer is available via Deno |
| Boa (pure Rust) | ~3 MB | Fast | Slow; incomplete for real-world code | Not ready for large bundles |

V8 stays as the fallback if real extensions prove too slow on QuickJS. The engine sits behind one internal trait, so it can be swapped without touching the protocol or the API.

### Protocol encoding
| Option | Speed | Dependencies |
|---|---|---|
| **Hand-written binary frames (chosen)** | Fastest, no allocations for small messages | None |
| JSON-RPC (like LSP) | Slower, extra copies | serde_json (already present) |
| MessagePack / postcard | Fast | New dependencies |

## Trade-off analysis
- A separate process costs one IPC hop per call. In exchange, the editor stays responsive and crash-proof no matter what an extension does, which matters more than microseconds for formatters and linters.
- QuickJS trades peak speed for a small footprint and instant startup. Bytecode caching removes most of the parse cost, which dominates activation time for bundled extensions.
- "Every extension" is a direction, not a single delivery. The API is implemented by usage rank, and each phase ships with real extensions as acceptance tests.

## Performance budgets
- Editor cold start: +0 ms (the host is lazy).
- Host process ready (spawn plus handshake): < 30 ms.
- Activation of an extension with cached bytecode: < 50 ms.
- Round-trip overhead of one request (editor → host → editor), excluding extension work: < 1 ms at p50.
- Document sync: proportional to the edit, not to the document size.

## Consequences
- Easier: adding API surface without touching the editor; killing or restarting misbehaving extensions; measuring each layer on its own.
- Harder: every `vscode` API call with side effects needs a protocol message and an editor-side handler. Node built-ins must be reimplemented.
- Revisit: the engine choice, once real extensions such as Prettier have been benchmarked; whether heavy extensions need separate processes.

## Action items
1. [ ] Protocol crate with frames, messages, codec and tests (phase 1).
2. [ ] Host binary: handshake, ping, shutdown, event loop skeleton (phase 1).
3. [ ] Editor-side client in `karkinos-core`: lazy spawn, request ids, non-blocking poll, a measured round trip (phase 1).
4. [ ] QuickJS runtime, CommonJS loader, bytecode cache (phase 2).
5. [ ] `vscode` API phase 1 (commands, configuration, documents, edits, formatting, diagnostics), with Prettier as the acceptance test (phase 3).
