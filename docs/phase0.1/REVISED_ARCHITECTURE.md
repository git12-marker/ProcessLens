# ProcessLens — Revised Architecture (Phase 0.1)

> **Status:** Phase 0.1 proposal for implementation. Supersedes the implementation details in `ARCHITECTURE.md` where they conflict. ADR references: Phase 0 ADRs 001–013 plus new ADRs 014–023 in `DECISION_CHANGELOG.md`.
> No application code exists. Type sketches below are architecture notation, not implementation.

## 1. Stack (revised)

| Layer | Choice | Change from Phase 0 |
|---|---|---|
| Core language | Rust (stable, edition 2024; MSRV ≥ 1.92 required by Tauri 2.13.x [V]) | Unchanged |
| Desktop shell | Tauri 2 (2.13.x line; pin at Phase 1) | Unchanged; CSP/IPC corrected (ADR-017) |
| Frontend | Svelte 5 + TypeScript + Vite | Unchanged; layout added in TS (ADR-015) |
| Graph rendering | Cytoscape.js 3.35.x, explicit preset positions | Unchanged |
| OS data | Microsoft `windows` crate only — **no `sysinfo`** | Changed (ADR-014) |
| Baseline data | Tool Help process snapshot + `GetProcessTimes` + `GetProcessMemoryInfo` (EX2) + `QueryFullProcessImageNameW` | New native baseline |
| Enrichment data | Class 60 command line (best effort, isolated), `EnumProcessModulesEx` (+ Tool Help fallback), `GetExtendedTcpTable`/`UdpTable`, SCM `EnumServicesStatusEx`, `WinVerifyTrust` (cache-only) + `WTHelper*`, version resource | Refined with offline flags and access rules |
| IPC | Typed pull commands + one ordered `tauri::ipc::Channel` for tick diffs | Changed (ADR-017) |
| Persistence | Local JSON settings only | Unchanged |

Removed dependencies: `sysinfo` (overlap, error reasons lost, CPU scale, unreliable status). Rejected: PEB reading, system-wide handle table, ETW, WMI in Tier 1.

## 2. Runtime view

```mermaid
flowchart LR
    User["User"] --> UI["Svelte 5 UI in WebView2<br/>(Explorer, Roadmap, List view)"]
    subgraph App["ProcessLens.exe (non-admin, single process)"]
        UI -->|"IPC commands (pull)"| API["Tauri command layer"]
        API --> SVC["App services<br/>sampler thread, roadmap service, caches, settings"]
        SVC --> CORE["processlens-core<br/>domain + rules + semantic model"]
        SVC --> WIN["processlens-windows<br/>SystemInspector impl"]
        SVC --> CH["Tauri Channel<br/>ordered tick diffs"]
        CH --> UI
    end
    WIN -->|"query rights only"| OS["Windows kernel/user APIs"]
    UI -. "connect-src ipc: http://ipc.localhost" .- API
    WIN x--x NET(("Internet<br/>not used")):::off
    classDef off stroke-dasharray:4 4,color:#888
```

No helper process, no service, no driver, no scheduled task, no HTTP client, no updater plugin.

## 3. Crates and dependency rules (ADR-023)

```
ProcessLens/
  Cargo.toml                     # workspace: 3 members
  crates/
    core/                        # processlens-core
      src/
        lib.rs
        identity.rs              # ProcessKey, process rows, diff rules
        availability.rs          # Field<T>, Confidence, UnavailableReason, Evidence
        tree.rs                  # reported-parent rules, orphans, PID reuse, cycles
        roadmap.rs               # semantic RoadmapModel, hubs, counts, summary sentence input
        testing/                 # fixture loader + scripted MockInspector (feature "fixtures")
    windows/                     # processlens-windows
      src/
        lib.rs                   # SystemInspector impl (WindowsInspector), capabilities
        baseline.rs              # Tool Help + GetProcessTimes + GetProcessMemoryInfo EX2 + path
        cmdline.rs               # class 60, isolated, feature-gated, best effort
        modules.rs               # EnumProcessModulesEx LIST_MODULES_ALL + Tool Help fallback
        network.rs               # GetExtendedTcpTable/UDPTable OWNER_PID, IPv4+IPv6
        services.rs              # OpenSCManager + EnumServicesStatusEx(SC_ENUM_PROCESS_INFO)
        signature.rs             # WinVerifyTrust cache-only, WTHelper*, file version metadata
        error.rs                 # Win32/NTSTATUS -> UnavailableReason
        cache.rs                 # bounded LRU: publisher by path+size+mtime, modules per key
    app/                         # processlens-app (Tauri binary)
      src/
        main.rs
        commands.rs              # the only IPC surface
        state.rs                 # sampler thread, pid->key map, selection pin, tick seq
        roadmap_service.rs       # gather -> core model -> DTO; LRU of 10 models
        settings.rs              # local JSON (theme, interval, depth, hide values)
        dto.rs                   # schema_version on every DTO
      capabilities/              # minimal Tauri capability files
      build.rs                   # custom-command allow-list via tauri_build::AppManifest
      tauri.conf.json            # CSP, withGlobalTauri:false, no plugins
  ui/
    src/lib/
      ipc.ts                     # typed command wrappers, Channel subscription
      stores/                    # processes, selection, settings, roadmap (Svelte runes)
      roadmap/layout.ts          # PURE geometry: model -> coordinates (Vitest-tested)
      roadmap/cyto.ts            # model -> Cytoscape elements/styles; preset layout
      roadmap/RoadmapView.svelte # canvas, header, legend, filters, search
      roadmap/ListView.svelte    # accessible peer view of the same model
      roadmap/WhyPanel.svelte    # evidence: state, reason, source, time, limit
      components/                # ProcessTable, DetailsPanel, SidePanel, StatusBar, Glossary
      glossary/terms.ts
```

| Crate | Allowed dependencies | Forbidden |
|---|---|---|
| `processlens-core` | serde, time, thiserror (optional petgraph) | `windows` crate, `unsafe`, Tauri, threads, I/O |
| `processlens-windows` | `windows` crate, `processlens-core` | Tauri, UI logic, settings |
| `processlens-app` | core, windows, tauri, serde | Direct `windows` calls (all through `processlens-windows`) |

Why three crates: core rules run in cross-platform CI with no Windows headers; the windows crate's real-API integration tests build without Tauri; the app stays a thin command/state layer. This is the minimum structure that keeps those three test scopes clean.

## 4. Domain model (revised)

```
ProcessKey { pid: u32, creation_time_utc: Timestamp }          // identity
Field<T> = Available(T) | Unavailable(UnavailableReason)
UnavailableReason = AccessDenied | ProtectedProcess | ProcessExited
                  | RequiresAdmin | NotCollectedInThisVersion | NotSupportedOnThisSystem
                  | MonitoringDisabled | Timeout | OsError(code) | ChainNotCached
Evidence { source: &'static str, observed_at: Timestamp, note: String }
Confidence = Confirmed | Inferred(InferenceReason) | Unavailable(UnavailableReason)
InferenceReason = ParentExited | PidReused | TimestampsTooClose | StaleObservation
```

Key changes:
- `ProcessSample` (tick row): key, pid, ppid, name, cpu_percent, private_working_set: Field<u64>, start_time: Field<Timestamp>, image_path: Option<String> (for display/search; failure reason only in details), is_alive. **No status enum, no publisher.**
- CPU: `100 × Δ(kernel+user) / (Δwall × logical_cpu_count)`; first observation of a process = CPU "—" (no previous sample); tooltip explains.
- `OriginInfo`: reported parent link (`Confidence` + `Evidence`), reported ancestors, launch facts (path, command line, user, start time, elevation, session each as `Field<T>` or a dedicated reason), signature result (on demand).
- `ModuleList`, `EndpointList`, `ServiceList`: each `Field<...>` plus `checked_at: Timestamp` and total count. "None observed" = `Available(empty)`; never confused with `Unavailable`.
- `SignatureInfo`: `EmbeddedVerified { signer: Field<String>, chain: TrustState }` | `NoEmbeddedSignature` | `Invalid` | `UntrustedChain` | `Unavailable(reason)`; `file_metadata: Field<String>` (CompanyName) kept separate.
- `RoadmapModel`: `mode (Live|Paused|Historical)`, `generated_at`, focus node, origin region, children region (visible up to 8 + overflow), three hubs (state + count + checked_at + preview items), edges with `Confidence` + `Evidence`, summary data (for the plain-language sentence). No coordinates.

## 5. `SystemInspector` trait (revised shape)

```
trait SystemInspector: Send + Sync {
    fn capabilities(&self) -> Capabilities;              // platform, elevated?, class60 enabled?
    fn sample_processes(&self) -> Vec<ProcessSample>;    // cheap, every tick
    fn quick_detail(&self, key) -> QuickDetail;          // path/cmdline/user/elevation/parent, lazy
    fn modules(&self, key, refresh: bool) -> Field<ModuleList>;
    fn network_endpoints(&self, key, refresh: bool) -> Field<EndpointList>;
    fn services(&self, key, refresh: bool) -> Field<ServiceList>;
    fn verify_signature(&self, key) -> Field<SignatureInfo>;  // path from key only, cached
}
```

Rules:
- Tick path calls **only** `sample_processes()`. Enrichment calls never run on ticks.
- `verify_signature` resolves the executable path inside Rust from the key. The frontend cannot pass a path.
- The `MockInspector` (driven by JSON fixtures) implements the same trait for tests and UI development on non-Windows machines.
- The app never sees raw handles; `processlens-windows` owns handle lifetime and caches.

### 5.1 Handle-rights contract

| Call | Access mask |
|---|---|
| Baseline tick (times, memory, path) | `PROCESS_QUERY_LIMITED_INFORMATION` |
| Quick detail, command line (class 60) | `PROCESS_QUERY_LIMITED_INFORMATION` |
| Modules | `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` (documented pair; only for the selected process; closed immediately) |
| Signature | none (file read by trust provider) |

Never requested: `PROCESS_TERMINATE`, `PROCESS_VM_WRITE`, `PROCESS_VM_OPERATION`, `PROCESS_CREATE_THREAD`, `PROCESS_CREATE_PROCESS`, `PROCESS_DUP_HANDLE`, `PROCESS_SET_INFORMATION`, `PROCESS_SUSPEND_RESUME`, `PROCESS_SET_QUOTA`, `SeDebugPrivilege`. Enforced by a wrapper that records masks; integration test checks the set.

## 6. Sampler and IPC

### 6.1 Sampler thread

- One OS thread with a `Condvar` timer; interval from settings (None = paused; min 0.5 s).
- Each tick:
  1. Take baseline snapshot (one Tool Help pass) and read times/memory for each PID.
  2. Build `ProcessKey` for each; compute CPU delta per key; `image_path` from cache (read once per key).
  3. Diff against previous map: `added`, `removed`, `changed` rows (changed = CPU/memory/ppid/name/alive changed beyond display precision).
  4. Update selection pin if the selected key disappeared.
  5. Send `TickDiff { seq, sampled_at, added, removed, changed }` to the Channel.
- Selecting a new focus or opening details calls pull commands; results are cached in the app/Windows layers with timestamps.
- Window close: set stop flag, wake timer, join thread; exit. No sampling after close.

### 6.2 IPC surface (Tier 1)

| Command | Input | Output | Notes |
|---|---|---|---|
| `get_snapshot` | — | `SnapshotDto` | Once at start; includes `schema_version`, rows, capabilities, monitoring state |
| `subscribe_ticks` | `Channel<TickDiffDto>` | — | Ordered stream; app sends on every tick; no events API needed |
| `set_refresh_interval` | `ms: Option<u32>` | monitoring state | `None` = paused; bounded 500–3_600_000 ms |
| `get_process_detail` | `key` | `QuickDetailDto` | Creates selection pin; lazy fields |
| `verify_signature` | `key` | `Field<SignatureDto>` | Cached; no path input |
| `get_roadmap` | `key`, `{ depth, refresh }` | `RoadmapModelDto` | Semantic model only; LRU of 10; `refresh` invalidates that key's caches |
| `get_settings` / `save_settings` | settings object (validated) | — | JSON file |

Rules: every DTO has `schema_version`; inputs validated (PID u32, creation time range, depth 1–32, enum options); removal of unknown commands; custom commands restricted via `AppManifest` allow-list; no shell/fs/http plugins; only minimal core permissions needed by the window.

Per-Tauri-2 guidance [V]: Windows IPC is a local `fetch` to `http://ipc.localhost`; ~2.2–2.6 ms fixed cost per call; ordered streaming via `Channel` is recommended over rapid events. At 1 Hz with ≤ ~25 KB diffs, IPC is not the bottleneck.

### 6.3 Content Security Policy (production)

```
default-src 'self';
script-src 'self';
style-src 'self' 'unsafe-inline';
connect-src ipc: http://ipc.localhost;
img-src 'self' data:;
object-src 'none';
frame-src 'none';
base-uri 'none';
form-action 'none'
```

- No `'unsafe-eval'`; no remote origins; `dangerousDisableAssetCspModification` not set; `withGlobalTauri: false`; UI imports `@tauri-apps/api`.
- `style-src 'unsafe-inline'` is allowed because runtime element styles (graph container sizing) need it; scripts remain strict. Tighten to hashed styles if a prototype shows no inline-style need.
- Test: enforced policy in the built app; verify IPC/Channel and Roadmap work with zero CSP console errors.

## 7. Roadmap pipeline (revised)

```mermaid
sequenceDiagram
    participant UI as Svelte UI
    participant CMD as Tauri commands
    participant SVC as Roadmap service
    participant W as WindowsInspector
    participant C as processlens-core
    UI->>CMD: get_roadmap(key, {depth, refresh})
    CMD->>SVC: build or reuse LRU entry
    SVC->>W: quick_detail(key), modules, network, services, verify_signature (on demand)
    W-->>SVC: Field<T> + Evidence + checked_at
    SVC->>C: build RoadmapModel (rules, hubs, counts, overflow, summary data)
    C-->>UI: RoadmapModelDto
    UI->>UI: layout.ts(model) -> preset positions
    UI->>UI: Cytoscape render + list view render
    Note over UI: Live tick updates values/states only; positions never change
```

Caching and refresh:
- `get_roadmap` first call loads all Tier 1 regions for the focus. A second call without `refresh` returns the cached model (plus new live states) for the same key; a changed snapshot re-evaluates only parent/child facts, not module/network/service/signature results.
- "Refresh details" calls `get_roadmap(key, {refresh: true})`: re-reads modules/network/services and re-verifies signature (cached if file unchanged); updates `checked_at`.
- On recenter, the previous focus stays in the LRU; Back reuses it when fresh.
- Live transitions: parent exit changes the parent edge to Inferred + ghost; a new child appends in a new slot in creation-time order; exited child is dimmed; no re-layout of existing nodes.

## 8. Frontend architecture

- `stores/processes.svelte.ts`: holds rows in a map keyed by stable string (`pid:creation_time`); applies each `TickDiffDto` in one batch per animation frame; exposes sorted/filtered arrays as derived state; table component virtualizes rows.
- `stores/selection.svelte.ts`: selected key, pinned state; on `removed`, keeps a frozen copy of the last known row/detail.
- `roadmap/layout.ts`: **pure** function `(model, viewOptions) -> Map<nodeId, {x,y,w,h}>`. Column layout: origin left, focus center, dependencies right (children band on top, hubs stacked), stable ordering (creation time, then PID/name); expanded hub items placed inside their band in fixed slots. No randomness, no time input. Unit tests: same input → same output; adding a child does not move existing children.
- `roadmap/cyto.ts`: converts `RoadmapModelDto` + layout to Cytoscape elements with style classes (`state-confirmed`, `state-inferred`, `state-unavailable`, `exited`, `hub`, `selected`). Uses `preset` layout, no physics, no animation on updates.
- `ListView.svelte`: same model rendered as headings/lists/tables with text states and evidence; primary accessible view.
- `WhyPanel.svelte`: evidence text templates from `REVISED_ROADMAP`/`UX_REVIEW` wording; "Limit" line always present.
- `Hide sensitive values` is a display transform applied before render (command line, user, paths); toggled in status bar and details header.
- UI never constructs HTML from OS strings; all rendering through Svelte text interpolation.

## 9. Windows data layer specifics

- **Baseline:** Tool Help process snapshot → per-PID `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`; on failure, keep the row with `Unavailable` values and reason cached for that key (avoid retry storms). Handle closed at end of loop.
- **Parent rules** live in `core::tree` and use only fields from the same snapshot; the windows crate never decides confidence.
- **Command line:** `cmdline.rs` attempts class 60 once per key on demand; maps NTSTATUS/Win32 error to reason; feature flag `class60` can disable it at build time; never in tick. WMI is Tier 2 (separate function, not compiled in v0.1).
- **Modules:** `EnumProcessModulesEx(LIST_MODULES_ALL)` with documented access pair; on unexpected failure retry once with Tool Help module snapshot; return `Field<ModuleList>`; normalize paths case-insensitively for dedupe; company names read lazily from version resource (metadata only).
- **Network:** fetch TCP IPv4 `TCP_TABLE_OWNER_PID_ALL`, TCP IPv6, UDP IPv4 `UDP_TABLE_OWNER_PID`, UDP IPv6; retry on `ERROR_INSUFFICIENT_BUFFER`; filter by focus PID; format IPv4/IPv6 addresses; include `checked_at`. No module attribution.
- **Services:** `OpenSCManager(NULL, NULL, SC_MANAGER_ENUMERATE_SERVICE)` (connect is implicit); enumerate `SERVICE_WIN32`, `SC_ENUM_PROCESS_INFO`, `SERVICE_STATE_ALL`; map PID → list of (service name, display name, state); handle `ERROR_MORE_DATA`; close handles. If open denied: `AccessDenied`.
- **Signature:** `WinVerifyTrust(WINTRUST_ACTION_GENERIC_VERIFY_V2)` with `WTD_CHOICE_FILE`, `WTD_UI_NONE`, `fdwRevocationChecks = WTD_REVOKE_NONE`, `dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`, `dwStateAction = WTD_STATEACTION_VERIFY`; extract signer via `WTHelperProvDataFromStateData` + `WTHelperGetProvSignerFromChain` (+ cert name) before close; always call `WTD_STATEACTION_CLOSE` in all paths; map status codes (`TRUST_E_NOSIGNATURE`, `CERT_E_UNTRUSTEDROOT`, `CERT_E_CHAINING`, `TRUST_E_BAD_DIGEST`, chain-not-cached detection) to `SignatureInfo`; no retry without cache-only. Version metadata via `GetFileVersionInfoW`/`VerQueryValueW`.
- **Cache bounds:** signature LRU 2,000 entries; modules per key 1 entry (refresh replaces); roadmap LRU 10; no unbounded maps (evict removed keys on tick).
- **Error type:** `UnavailableReason` mapping centralized in `error.rs`; errors carry code for the why-panel detail line, never shown raw in the main message.

## 10. Failure handling (revised)

| Failure | Behavior |
|---|---|
| `OpenProcess` denied in tick | Row shows name/PID/PPID; CPU/memory `Unavailable(AccessDenied)`; reason cached for key |
| Process exits during query | `Unavailable(ProcessExited)`; pin snapshot |
| Class 60 fails / disabled | `Unavailable(AccessDenied / NotSupportedOnThisSystem / NotCollectedInThisVersion)`; rest works |
| Module enumeration denied | `Unavailable(AccessDenied)` or `ProtectedProcess`; hub shows "Not visible" |
| SCM open denied | Services hub "Not visible — access denied" |
| Network table error | Network hub "Not visible — <reason>" |
| Signature chain not cached | `Could not verify offline` (never retries over network) |
| Locks on empty result | `Available(empty)` → "None observed (checked …)" |
| UI or WebView reload | `get_snapshot` + resubscribe restores state; backend keeps last snapshot |
| Window closed | Sampler stopped and joined; process exits; no residual work |

## 11. Security and privacy binding rules (reference)

Implemented per `SECURITY_REVIEW.md` §4 (SPR-01…SPR-14): minimal commands + build manifest allow-list; corrected CSP; text-only rendering; no path input from frontend; no data in logs/temp files; no background work after close; cache-only signatures; handle-rights contract; outbound test. The privacy claim is: "ProcessLens makes no network requests; signature checks use cached certificates only; no telemetry."

## 12. Linux extensibility (unchanged in shape)

- Add `crates/linux` implementing `SystemInspector` using `/proc` (`stat`, `status`, `cmdline`, `exe`, `maps`, `fd`, `/proc/net/tcp*`, `uname`), cgroups for container hints, systemd/D-Bus for services. Signature: no direct equivalent → `Unavailable(NotSupportedOnThisSystem)` for signer, or optional future package checks. Core confidence rules stay; `Capabilities` advertises the difference.
- No change to IPC or UI; the list view and hubs already tolerate missing regions.

## 13. ADR map for the revised architecture

| Topic | ADR |
|---|---|
| Shell, frontend, graph library, confidence model, non-admin, read-only, no telemetry, config, no AI | ADR-001, 002, 003, 005, 006, 007, 009, 011, 013 (kept) |
| Native baseline, drop sysinfo | ADR-014 |
| TS layout | ADR-015 |
| Hubs + node caps | ADR-016 |
| CSP + Channel IPC + command allow-list | ADR-017 |
| Command line best effort + WMI Tier 2 | ADR-018 |
| Signature offline, embedded-only | ADR-019 |
| Reported-parent semantics | ADR-020 |
| Table columns | ADR-021 |
| Tier 1 scope | ADR-022 |
| Three crates + rules | ADR-023 |

## 14. Open questions that affect this architecture

Q11 (Svelte vs React) must be settled before M1.1; Q1 (name) and Q2 (license) before repository/package creation; Q5 (signing) before public release; Q7/Q8 (minimum Windows, x64 only) before CI setup; Q15–Q23 (new) are listed in `DECISION_CHANGELOG.md` §4. None blocks writing this plan; all block Phase 1 start or release.
