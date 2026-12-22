# ProcessLens — Architecture

> **Status:** Phase 0 proposal. No code exists yet. Crate names are proposals.

## 1. Architecture goals

1. **OS access in one place.** All Windows calls live in one crate behind a trait. Core logic does not call the OS.
2. **Honest data model.** Every fact and relationship is `Available`, `Inferred`, or `Unavailable(reason)`. There is no implicit "null means zero".
3. **Lightweight and pull-based.** The backend samples the process table once per tick. Expensive details load only when the user asks.
4. **Small trust surface.** The frontend gets a small list of commands. It cannot call arbitrary OS functions.
5. **Extensible to Linux.** A second `SystemInspector` implementation can be added without touching core or UI.

## 2. Technology choices (summary)

| Layer | Choice | Reason | Full record |
|---|---|---|---|
| Core language | Rust (stable, edition 2024) | Safety, performance, one binary, good Windows bindings | ADR-001 |
| Desktop shell | Tauri 2 (2.13.x) | Rust backend + web UI, small footprint, capability security | ADR-001 |
| Frontend | Svelte 5 + TypeScript + Vite | Small bundle, simple reactive state, framework-agnostic graph use | ADR-002 |
| Graph rendering | Cytoscape.js (3.35.x) | Canvas graph with styling, updates, layers via our own layout | ADR-003 |
| OS data | `sysinfo` 0.40 baseline + `windows` crate for Windows extras | Less code for baseline, full control for extras | ADR-004 |
| Local storage | JSON config file only | No database needed | — |

## 3. System context

```mermaid
flowchart LR
    User["User"] --> UI["ProcessLens window<br/>(Svelte UI in WebView2)"]
    subgraph App["ProcessLens process (single .exe)"]
        UI -->|"IPC: commands + events"| API["Tauri backend API"]
        API --> SVC["Application services<br/>sampling scheduler, cache, roadmap builder"]
        SVC --> CORE["processlens-core<br/>domain + rules + layout model"]
        SVC --> TRAIT["SystemInspector trait"]
        TRAIT --> WIN["WindowsInspector<br/>sysinfo + windows crate"]
        TRAIT -.-> MOCK["MockInspector (tests)"]
    end
    WIN -->|"read-only query calls"| OS["Windows kernel / user-mode APIs"]
    WIN -.->|"opt-in, post-MVP"| ETW["ETW real-time session"]
    API -.->|"never in MVP"| NET["Network: NOT USED"]
```

- One executable. No service, no driver, no scheduled task, no background process after the window closes.
- No HTTP client in the frontend or backend in the MVP.

## 4. Component boundaries

### 4.1 Rust workspace layout (proposed)

```
ProcessLens/
  Cargo.toml                 # workspace
  crates/
    core/                    # processlens-core: no OS calls
      src/
        lib.rs
        identity.rs          # ProcessKey, process identity rules
        model.rs             # ProcessSample, ProcessDetail, OriginInfo, ModuleInfo, ...
        availability.rs      # Field<T>, Confidence, UnavailableReason
        tree.rs              # parent/child graph, cycle guards, orphan grouping
        confidence.rs        # relationship classification rules
        roadmap.rs           # RoadmapModel + deterministic layered layout
    platform/                # processlens-platform
      src/
        lib.rs               # SystemInspector trait, Capabilities
        mock.rs              # deterministic MockInspector (test fixtures)
        windows/
          mod.rs             # WindowsInspector: orchestration + caching
          enumerate.rs       # process baseline (sysinfo / Tool Help)
          identity_extra.rs  # creation time, session, integrity, command line
          modules.rs         # EnumProcessModulesEx
          network.rs         # GetExtendedTcpTable / GetExtendedUdpTable
          services.rs        # SCM enumeration
          signature.rs       # WinVerifyTrust + version resource
          handles.rs         # post-MVP, compiled but feature-gated
          etw.rs             # post-MVP, feature-gated, opt-in elevated
    app/                     # processlens-app: Tauri backend + binary
      src/
        main.rs
        commands.rs          # IPC commands listed in §5
        state.rs             # sampler thread, snapshot cache, selection pin
        ipc.rs               # DTOs and compact diff encoding
      capabilities/          # Tauri capability files (minimal)
      tauri.conf.json
  ui/                        # Svelte 5 + TS + Vite
    src/
      lib/components/        # ProcessTable, DetailPanel, RoadmapView, Legend, ...
      lib/stores/            # runes state: snapshot, selection, settings
      lib/graph/             # Cytoscape setup, style, interactions
      lib/glossary/          # term definitions
  docs/                      # Phase 0 package (can move here after approval)
```

Dependency direction: `app → platform → core`. `core` depends only on `serde`, `time`, and optionally `petgraph`. Tests can use `core` and `platform::mock` without Windows.

### 4.2 `processlens-core`

Pure, deterministic logic:

- **Identity.** `ProcessKey { pid: u32, creation_time_utc: Timestamp }`. Two samples belong to the same process only if both match. A PID with a different creation time is a different process.
- **Availability.** `Field<T> = Available(T) | Unavailable(UnavailableReason)`. `Confidence = Confirmed | Inferred(InferenceReason) | Unavailable(UnavailableReason)`.
- **Tree.** Build parent/child links from PPID + creation times. Rules:
  - Parent key exists and `parent.creation_time < child.creation_time` → **Confirmed** link (OS-reported PPID, consistent times).
  - Parent PID not present → **Inferred("parent exited before sampling")**; node goes to the orphan group.
  - Parent PID present but created later than the child → **Inferred("PID was reused by a newer process")**; no edge to the newer process in the tree; roadmap shows a "former parent exited" placeholder.
  - Values equal or clock skew → **Inferred("timestamps are too close to decide")**.
  - Cycle guard: traversal must never loop; break cycles at depth limit and mark the link inferred.
- **Confidence rules for non-tree links.** See `PROCESS_ROADMAP_SPEC.md` §5.
- **Roadmap builder.** Takes a `ProcessDetail` bundle and returns a `RoadmapModel`: nodes, edges, layers, groups, overflow counters, legend state. Layout is deterministic (no force simulation).

### 4.3 `processlens-platform`

```rust
pub trait SystemInspector: Send + Sync {
    fn capabilities(&self) -> Capabilities;
    /// Cheap: one sampling of the process table. No module, handle, or signature calls.
    fn sample_processes(&self) -> SampleResult;
    /// Expensive, lazy, user-triggered. All return Field<T>.
    fn origin_info(&self, key: &ProcessKey) -> OriginInfo;
    fn modules(&self, key: &ProcessKey) -> Field<Vec<ModuleInfo>>;
    fn network_endpoints(&self, key: &ProcessKey) -> Field<Vec<NetworkEndpoint>>;
    fn services(&self, key: &ProcessKey) -> Field<Vec<ServiceInfo>>;
    fn publisher(&self, image_path: &Path) -> Field<PublisherInfo>;
    /// Post-MVP; MVP implementation returns Unavailable(NotCollectedInThisVersion).
    fn file_handles(&self, key: &ProcessKey) -> Field<Vec<HandleInfo>>;
}
```

- `Capabilities` reports what this platform/run can do: `elevated: bool`, `module_enumeration_64bit: bool`, `etw_available: bool`, `command_line_native: bool`.
- The Windows implementation opens handles with the least rights needed:
  - `PROCESS_QUERY_LIMITED_INFORMATION` for image path, times, memory, command line (class 60).
  - `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` only for `EnumProcessModulesEx`, and only when the user opens the Roadmap. If it fails → `Unavailable(AccessDenied)` (or `ProtectedProcess`).
  - Never `PROCESS_TERMINATE`, `PROCESS_VM_WRITE`, `PROCESS_CREATE_THREAD`, or `PROCESS_DUP_HANDLE`.
- **Caches** (in memory, bounded):
  - Publisher/signature: key = (normalized path, size, mtime). TTL only changes when file changes. Max entries e.g. 2,000 (LRU).
  - Modules per `ProcessKey`: refreshed on user action ("Refresh modules"), not on every tick.
  - Network/SCM tables: built once per Roadmap open or on explicit refresh, not every tick.
  - Command line and image path: read once per `ProcessKey`, stored until exit.
- **Sampling baseline:** `sysinfo` for the process table (name, PID, PPID, CPU %, memory, exe, cmd, start time, status, user). Windows extras in the same tick: handle count, session ID via `windows` (optional). Do not call WMI.
- **Mock inspector:** reads fixture files (`tests/fixtures/*.json`) and returns scripted sequences (process start/exit, access denied, PID reuse) for unit/integration tests.

### 4.4 `processlens-app` (Tauri backend)

- **Sampler thread:** one OS thread with a `Condvar`/channel timer. Tick at `refresh_interval` (default 1,000 ms; manual = no timer). Tick work:
  1. `inspector.sample_processes()`
  2. Build diff against previous `ProcessKey` map: added, removed, changed rows (CPU, memory, status).
  3. Merge into snapshot; handle selection pin if selected key disappeared.
  4. Emit compact diff event to the window.
- **Pause:** stop the timer. No sampling while paused. Closing the window stops the thread.
- **Selection pin:** if the selected process exits, keep its last detail as a pinned snapshot with `exited_at`. No further live fields update.
- **Roadmap cache:** small LRU of recent `RoadmapModel`s (e.g., 10) so switching back is fast.

## 5. IPC surface

Commands (all `#[tauri::command]`, all read-only in MVP):

| Command | Input | Output | Notes |
|---|---|---|---|
| `get_snapshot` | — | `SnapshotDto` | Full current table; called once at startup and after manual refresh |
| `set_refresh_interval` | `ms: Option<u32>` | — | `None` = paused |
| `get_process_detail` | `key`, `sections: Vec<Section>` | `ProcessDetailDto` | Creates the selection pin; lazy sections |
| `get_roadmap` | `key`, `options: RoadmapOptions` | `RoadmapModelDto` | Options: ancestor depth, module mode (top/shared/all), include network/services |
| `get_publisher` | `image_path` | `Field<PublisherDto>` | Cached; user-triggered only |
| `export_table` / `export_selection` | `format`, `path` | result | User-chosen path only |
| `get_settings` / `save_settings` | — | `SettingsDto` | Local JSON file |

Events (backend → UI):

| Event | Payload | Frequency |
|---|---|---|
| `process://tick` | `{ seq, sampled_at, added: [...], removed: [keys], changed: [...], orphan_updates: [...] }` | Each tick, only changed rows |
| `process://exited` | `{ key, exited_at }` | When a tracked/pinned process exits |
| `process://capabilities` | `{ elevated, platform, version }` | Startup / change |

Rules:
- No generic "invoke arbitrary" command. No shell, fs, or http plugin in capabilities.
- DTOs are versioned by a `schema_version` field.
- Large payloads (module lists, roadmap) are requested on demand per `ProcessKey`; the tick event never contains them.

### 5.1 Tick sequence

```mermaid
sequenceDiagram
    participant UI as Svelte UI
    participant API as Tauri commands
    participant SMP as Sampler thread
    participant W as SystemInspector
    UI->>API: get_snapshot()
    API->>SMP: read current snapshot
    SMP-->>UI: SnapshotDto
    loop every refresh interval
        SMP->>W: sample_processes()
        W-->>SMP: Vec<ProcessSample>
        SMP->>SMP: diff by ProcessKey
        SMP-->>UI: process://tick (compact diff)
    end
    UI->>API: get_roadmap(key, options)
    API->>SMP: ensure cache / load
    SMP->>W: origin_info, modules, network, services, publisher
    W-->>SMP: Field<T> values
    SMP-->>UI: RoadmapModelDto (layout precomputed in Rust)
```

## 6. Data model (core types, illustrative)

```rust
pub struct ProcessKey { pub pid: u32, pub creation_time_utc: Timestamp }

pub enum UnavailableReason {
    AccessDenied, ProtectedProcess, ProcessExited, RequiresAdmin,
    NotCollectedInThisVersion, NotSupportedOnThisSystem,
    MonitoringDisabled, Timeout, OsError(u32),
}
pub enum Field<T> { Available(T), Unavailable(UnavailableReason) }
pub enum InferenceReason { ParentExited, PidReused, TimestampsTooClose, SharedImageNameOnly }
pub enum Confidence { Confirmed, Inferred(InferenceReason), Unavailable(UnavailableReason) }

pub struct ProcessSample {
    pub key: ProcessKey,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub cpu_percent: f32,          // 0..=100 * logical CPUs
    pub memory_private_bytes: Field<u64>,
    pub working_set_bytes: Field<u64>,
    pub status: ProcessStatus,     // Running, Sleeping, ... as reported
    pub user: Field<String>,
    pub executable: Field<PathBuf>,
    pub command_line: Field<Vec<String>>,
    pub publisher: PublisherSummary, // Unknown | Known(name, status) | Unavailable(reason) (cached)
    pub is_elevated: Field<bool>,
    pub handle_count: Field<u32>,
    pub session_id: Field<u32>,
}

pub struct Relationship {
    pub kind: RelationKind,        // ParentOf, LoadedModule, ListensOn, ConnectsTo, HostsService, SignedBy
    pub confidence: Confidence,
    pub evidence: Evidence,        // api, field, observed_at, note
}
```

`Evidence` always names the source (for example `QueryFullProcessImageNameW`, `GetExtendedTcpTable`, `WinVerifyTrust`, `sysinfo`) and the observation time, so the UI can show "Why is this here?" without guessing.

## 7. Roadmap rendering pipeline

```mermaid
flowchart LR
    A["get_roadmap(key, options)"] --> B["WindowsInspector gathers Field<T>"]
    B --> C["core: classify confidence, build graph"]
    C --> D["core: deterministic layered layout<br/>(computes x,y, groups, overflow)"]
    D --> E["RoadmapModelDto"]
    E --> F["UI: Cytoscape elements + styles"]
    F --> G["User interactions: pan, zoom, recenter,<br/>expand/collapse, why-popover"]
    G -->|"recenter / new process"| A
```

- Layout is computed in Rust so it is unit-testable without a browser and stable between runs.
- When a live update touches the Roadmap, only labels/indicators change (for example a child exits, CPU changes). Nodes do not jump. New children are added to free slots in their band; removed children stay as faded "exited at hh:mm:ss" nodes until the user refreshes.
- The roadmap never requests module/handle data for every process. Only the focus process, and only its own modules (ancestors show name/PID only unless the user recenters).

## 8. Extensibility for Linux (future)

- `SystemInspector` already abstracts all OS calls. A `LinuxInspector` would use `/proc` (`/proc/<pid>/stat`, `status`, `cmdline`, `exe`, `fd`, `/proc/<pid>/maps`, `/proc/net/tcp`, `systemctl`/D-Bus for services, `/proc/<pid>/cgroup` for containers).
- Core model already supports missing capabilities (`Capabilities` flags, `NotSupportedOnThisSystem`). Linux lacks a publisher-signature equivalent and has different module semantics (shared objects, mapped files); those map to existing `Field::Unavailable` / module types.
- Tauri 2 supports Linux via WebKitGTK 4.1. No architecture change is required; only a new platform crate and platform-specific glossary text.

## 9. Failure handling

| Failure | Behavior |
|---|---|
| `OpenProcess` denied | `Unavailable(AccessDenied)` or `ProtectedProcess`; row still shows baseline fields |
| Process exits mid-query | `Unavailable(ProcessExited)`; pin snapshot |
| Command line class 60 fails | `Unavailable(AccessDenied)` and note "WMI/PEB fallback not used in MVP" |
| Module enumeration fails for 32-bit/WOW64 | 64-bit app enumerates all; failure → `Unavailable` |
| Network table call fails | `Unavailable` with reason; services/modules still shown |
| Publisher file unreadable | `Unavailable(AccessDenied)` |
| Tauri window closed | Sampler thread stops; process exits; no residual work |
| Frontend crash | Backend keeps last snapshot; on reload, `get_snapshot` restores state |

## 10. Architectural decisions and open questions

Decisions are recorded in `DECISIONS.md` (ADR-001 to ADR-013). Unresolved items that affect this architecture: Q1 name, Q2 license, Q4 update mechanism, Q6 ETW scope/elevation UX, Q7 minimum Windows 10 build. No Phase 1 work should start before the owner approves ADR-001 to ADR-005.
