# Phase 1.1 — Tauri Communication Results

Crate: `prototype/src-tauri` (`processlens-spike`), Tauri 2.13.1
(`tauri-runtime-wry` 2.14.0, `wry` 0.58.2), `@tauri-apps/api` 2.13.0.
Frontend: Svelte 5.63.0 + TypeScript 5.9.3 + Vite 8.4.5, served from
`ui/dist` as the embedded frontend (`http://tauri.localhost/`).

## 1. Architecture

- One background Rust thread (`processlens-sampler`) runs `WindowsSampler`,
  waits on a `Condvar` for the configured interval, builds the diff against the
  previous sample and holds the latest full snapshot in `Arc<Mutex<Shared>>`.
- Startup: the frontend calls `get_snapshot` once to get the full list, and
  registers a `Channel<TickDiffDto>` with `subscribe_ticks`. Every later tick
  is sent as a diff only.
- All commands are read-only. There are no plugins, no shell/fs/http access, no
  events other than the one channel, and `withGlobalTauri: false`.

## 2. Command surface (complete list)

| Command | Arguments (JS) | Returns | Errors |
| --- | --- | --- | --- |
| `get_snapshot` | — | `SnapshotDto` (`rows`, `seq`, `sampledAtMs`, `monitoring`, `platform`, `logicalCpus`, `lastError`) | — |
| `subscribe_ticks` | `channel` | `()` | `internal` on poisoned lock |
| `set_interval` | `intervalMs: number \| null` (`null` pauses) | `MonitoringDto` | `invalid_interval` outside 250..10000 |
| `get_roadmap` | `key: ProcessKey`, `options: RoadmapOptions` | `RoadmapGraph` | `focus_not_found` |
| `ping` | `clientTimeMs` | echoes the value | — |
| `get_metrics` | — | `MetricsDto` | — |

DTOs are typed on both sides: Rust structs derive `Serialize` with
`#[serde(rename_all = "camelCase")]`; `prototype/ui/src/lib/types.ts` mirrors
them and `ipc.ts` wraps every command. `ApiError` is `{ code, message }`; the
frontend normalizer also accepts plain string errors.

`TickDiffDto`: `schemaVersion`, `seq`, `sampledAtMs`, `added: ProcessRecord[]`,
`changed: ProcessRecord[]`, `removed: RemovedRow[]`, `sampleDurationUs`,
`payloadBytes`.

## 3. Live update flow and ordering

- The sampler increments `seq` for every successful sample and sends exactly
  one `TickDiffDto` per tick to the registered channel while holding the control
  lock briefly. There is one producer and one consumer, so order is FIFO.
- The frontend checks every message:
  - `schemaVersion != 1` → resync;
  - `seq <= currentSeq` → ignored as duplicate/stale;
  - `seq != currentSeq + 1` → increments `gaps` and triggers a resync;
  - otherwise applies `added`/`changed`/`removed` to its map keyed by
    `keyId(key)` and sets `currentSeq = seq`.
- Resync (`attachChannel` → `get_snapshot` → replace rows/seq/monitoring →
  refresh roadmap) is shared by startup, manual **Resync**, schema mismatch and
  sequence gap. Manual resync calls `subscribe_ticks` again with a new channel;
  the backend replaces its stored channel and wakes the thread.
- While a tick is being awaited, `set_interval` wakes the condvar, so interval
  changes and pause/resume take effect immediately; pause means the thread waits
  without sampling.

### What was observed

| Observation | Value |
| --- | --- |
| Full snapshot initial diff after startup | 108.0 KB (`payload max`, includes all ~274 rows as `added`) |
| Steady-state diff payload | 7.1–24.9 KB across observed ticks (typical ~10 KB), most rows unchanged |
| Rows in a diff | added 0–3, removed 0–1, changed 17–49 per tick (CPU/memory changes) |
| `channel→UI` latency (`Date.now() − sampledAtMs` on receipt) | 2–11 ms at 1000 ms interval; 2–6 ms typical at 250 ms, one 89 ms sample while the UI was busy |
| `ping` round trip (`performance.now()` around `invoke`) | 13.20 ms (first), 8.30 ms (second) |
| Backend `sample` time (p50/p95 over recent ticks) | 28.7–32.0 ms / 38.9–78.0 ms |
| Backend `tick gap` | p50 295–303 ms / p95 1047–1101 ms (rolling window mixed the 1000 ms and 250 ms phases; not a single-rate distribution) |
| Roadmap build on backend (`get_roadmap` core call) | 156–289 µs |
| Channel send errors | 0 |
| Sequence gaps | 0 observed |
| Resyncs | 0 automatic; 1 manual, after which ticks continued (seq advanced), status showed `Resynced: manual refresh`, `gaps 0 · resyncs 1` |

The diff mechanism meets the "no repeated full list" requirement: steady-state
updates are ~10 KB instead of ~108 KB, and only changed rows carry values.

## 4. Error propagation

- Rust returns `Err(ApiError)`; the frontend receives the object and shows a
  banner with code and message.
- **Verified live**: the "Test error propagation" button calls
  `get_roadmap({ pid: 4294967294, creationTimeMs: 1 }, options)`. The app showed:
  `Error [focus_not_found] the focus process is not in the current snapshot (it
  exited) (typed ApiError propagated from Rust for a focus that does not exist)`.
  Dismissing the banner worked.
- `invalid_interval` is implemented (`set_interval` rejects values outside
  250..10000) but was not exercised from the UI, because the interval select
  only offers valid values. It is covered by code review only.
- A backend sample error is stored in `lastError` and shown from
  `get_snapshot`; no sample error occurred during the session (no error path
  was hit in `WindowsSampler` other than per-process errors, which are handled
  as data, not as sample errors).
- A `channel.send` failure increments `channel_send_errors`; it stayed 0. The
  send-failure path itself was not triggered.

## 5. Security configuration

`prototype/src-tauri/tauri.conf.json`:

```json
"app": {
  "withGlobalTauri": false,
  "windows": [{ "label": "main", "title": "ProcessLens Spike — Phase 1.1", "width": 1320, "height": 880, "minWidth": 960, "minHeight": 600 }],
  "security": {
    "csp": "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost; img-src 'self' data:; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'"
  }
},
"bundle": { "active": false }
```

- **CSP is not disabled.** `style-src 'self' 'unsafe-inline'` is required
  because Cytoscape injects a style element and Svelte writes some inline style
  attributes. `connect-src ipc: http://ipc.localhost` is the documented Tauri 2
  IPC origin. No remote script, connect, frame or object source is allowed.
- `capabilities/default.json` has `"windows": ["main"]` and
  `"permissions": []`. **An empty permission list is accepted by tauri-build
  and at runtime**; the app starts, the window loads the embedded frontend and
  all six app commands work (app commands are not gated by capability
  permissions; core/plugin commands would be, and none are needed).
- No plugins are registered (`tauri` features empty); no shell, fs, http,
  dialog, updater or tray. No network permission and no network code.
- `withGlobalTauri: false` — the frontend imports `invoke` and `Channel` from
  `@tauri-apps/api/core` as ES modules.

## 6. Build and packaging findings

- `bundle.active: false` + `tauri build --no-bundle` produces a single release
  exe (8,691,712 bytes) and avoids installer tooling.
- `tauri-build` requires `src-tauri/icons/icon.ico` (and the other standard
  icons) even with bundling disabled; a placeholder icon set was generated with
  the Tauri CLI.
- Build hooks were left out because the frontend lives in `../ui` (the hook
  working directory is ambiguous across layouts); the documented build order is
  `npm run build` in `ui/`, then `tauri build --no-bundle` from `prototype/`.
- The Tauri CLI builds from `prototype/` (where `src-tauri/` is found); release
  build time on this machine was about 2 min 37 s for the first full build and
  about 1 min 7 s for an incremental UI change rebuild (background runs).

## 7. Not verified in this workstream

- An induced sequence gap and automatic resync from a gap (the gap check code
  and the resync function are shared with the verified manual resync, but a
  real gap was never produced).
- `invalid_interval` error display in the UI, channel send failure handling,
  and backend sample error display.
- Multiple windows/clients subscribing at once (the backend stores one channel;
  a second subscriber would replace the first).
- `tauri dev` (Vite dev server at `http://localhost:1420`): only the embedded
  release build was exercised. The `devUrl` entry exists in the config.
- Startup time to first usable graph was not measured.
