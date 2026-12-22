# ProcessLens — Process Roadmap Specification

> **Status:** Phase 0 draft. This is the defining feature. It is the reference for Phase 2 implementation and tests.

## 1. Concept

The Process Roadmap is an interactive, egocentric map of **one process** (the **focus**) and its known relationships. "Egocentric" means the focus process is at the center and everything else is placed by its relation to the focus.

Mental model: a map application. The focus is "you are here". Related items are placed in clear regions. The user can pan, zoom, click, and recenter on any process node.

The Roadmap is **not**:
- a force-directed hairball,
- a full system graph,
- a live animation of guesses,
- a claim that every relationship is known.

## 2. Layout: the map

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ Origin (left)            │ Focus (center)        │ Dependencies & resources   │
│                          │                       │ (right)                    │
│  [grandparent]           │                       │  ┌─ Children ────────────┐ │
│        │ parent (ancestor │                       │  │ [child] [child] [+]   │ │
│        ▼ chain, up to N) │   ╔═══════════════╗   │  └───────────────────────┘ │
│  [parent] ───────────────┼──▶║  FOCUS        ║   │  ┌─ Modules (DLLs) ──────┐ │
│                          │   ║  name, PID    ║───┼─▶│ grouped, searchable   │ │
│  Launch card:            │   ║  user, start  ║   │  └───────────────────────┘ │
│  • exe path              │   ╚═══════════════╝   │  ┌─ Network ─────────────┐ │
│  • command line          │         │ │           │  │ endpoints / none / n/a│ │
│  • signature / publisher │         │ └───────────┼──▶└───────────────────────┘ │
│  • elevated?             │         └─────────────┼──▶ ┌─ Services ────────────┐ │
│  • "former parent exited"│                       │  │ service names         │ │
│    placeholder when PID  │                       │  └───────────────────────┘ │
│    reuse is suspected    │                       │                            │
└──────────────────────────────────────────────────────────────────────────────┘
  Legend (always visible): ── confirmed  ┄┄ inferred  ··?? unavailable/not visible
```

### 2.1 Regions

| Region | Position | Content | Edge direction |
|---|---|---|---|
| **Focus** | Center | Process card: name, PID, user, start time, status, CPU/memory (live or last-known) | — |
| **Origin** | Left | Ancestor chain (max depth configurable, default 5), launch facts card, parent-exited placeholder | Ancestor → descendant |
| **Children** | Right top | All known child processes, grouped; overflow shown as "+N more" | Focus → child |
| **Modules** | Right middle | Loaded DLLs/modules, grouped by signed/unsigned or company, searchable list, show top N with "show all" | Focus → module |
| **Network** | Right lower | Endpoints owned by the focus (`proto`, local, remote, state) | Focus → endpoint |
| **Services** | Right lower | Windows services hosted by the focus | Focus → service |
| **Resources (post-MVP)** | Right lower | File handles / locked files, disk activity | Focus → handle |
| **Activity (post-MVP)** | Left lower strip | Recent start/stop of children and image loads from an enabled ETW session | Focus ↔ event |

### 2.2 Stability rules

- Position is a function of (focus key, relation type, stable sort key such as name + PID + create time). It does **not** depend on elapsed time or arrival order alone.
- No layout animation on live updates. New children take the next free slot in the Children band. Exited children remain visible, dimmed, with "exited at hh:mm:ss", until the user refreshes or recenters.
- The user can pan and zoom. Zoom range 0.2× to 2.5×. "Fit" and "Center on focus" buttons. Mouse wheel = zoom, drag empty space = pan, drag node = no position change (dragging does not move meaning).
- When the focus changes ("Recenter"), the previously focused process stays reachable via a "Back" control. A small breadcrumb shows the recenter path, e.g., `explorer.exe › pwsh.exe › git.exe`.

## 3. Content per region and interaction

### 3.1 Focus card

Shows:
- Name, PID, PPID, status, user.
- Start time (local + relative "3 h 12 min ago").
- CPU % and memory (private working set, commit) while live; a small sparkline of values since the Roadmap opened (in memory only, no disk history).
- Elevation badge if the process token is elevated (e.g., "Elevated").
- Actions: "Open Explorer row", "Details", "Pin/Unpin" (keep this process as reference when navigating), "Refresh details".
- Never shows terminate/kill in the MVP. (Post-MVP, actions live in a separate "Actions" menu with confirmation, not on the map card.)

### 3.2 Origin region

**Ancestor chain:** parent → grandparent → … up to depth N (default 5, "show more" extends one level at a time). Each ancestor node shows name, PID, and status (running / exited). Edge label states the relation and confidence.

**Launch facts card (for the focus):**

| Fact | Source (MVP) | When unavailable |
|---|---|---|
| Executable path | `QueryFullProcessImageNameW` / `sysinfo` | "Unavailable: access denied" |
| Command line | `NtQueryInformationProcess` class 60 | "Unavailable: access denied (often for elevated or other-user processes)" |
| Full image path (device path) | optional | hidden if not available |
| User account | process token / `sysinfo` | "Unavailable: access denied" |
| Session ID | `windows` API | "Unavailable" |
| Publisher / signature | `WinVerifyTrust` + version resource | "Unsigned" / "Verification failed" / "Unavailable" are distinct |
| Elevated token | token elevation query | "Unknown" |
| Start time | creation time | "Unavailable" |

**Parent-exit and PID-reuse cases:**

1. Parent PID is not in the current snapshot → placeholder node: "Parent (PID 4120) exited before monitoring started". Edge: **inferred**. Node is not clickable as a live process; the user can still see its PID and the explanation.
2. Parent PID exists but its creation time is **later** than the child → the PID was reused. Show two separate things: a placeholder "Original parent exited; PID 4120 was reused" (**inferred**) and **no edge** to the newer process. The newer process is not shown as parent.
3. A live parent exists with an earlier creation time → **confirmed** edge (source: OS-reported PPID + creation-time check).
4. Creation times within a small tolerance (e.g., < 1 s) and order unclear → **inferred** ("timestamps too close to confirm order").

### 3.3 Children region

- Each child node: name, PID, start time, live CPU/memory badge, status (running/exited).
- Child groups:
  - **Confirmed children** — PPID = focus PID and child creation time ≥ focus creation time.
  - **Possible children (inferred)** — child's PPID equals the focus PID but timestamps are inconsistent or the parent was unobservable. Must say why.
- Child actions: click → select (details in side panel); "Recenter" button or double-click → becomes focus; Ctrl+Enter → open in a second tab (post-MVP).
- Overflow: show up to 12 child nodes in the band; the rest are represented by a "+N more" node that expands the full list in the detail panel. A child that exits changes to "exited at hh:mm:ss" and stays until refresh.
- If the focus has no children: show "No child processes observed since monitoring started (hh:mm:ss)" — not an empty space. Note: children created and exited before monitoring started cannot be known; the text must not imply total history.

### 3.4 Modules region

- Source: `EnumProcessModulesEx(LIST_MODULES_ALL)` on the focus only.
- Each module node: file name, full path (tooltip/side panel), and, when available from version info: product/company.
- Default view: group into "Application" (under the executable's folder) and "System/Other", and collapse to at most 20 module chips with "show all 143 modules". Search field filters by name.
- Modules that appear in multiple loaded processes are not computed in MVP (no system-wide scan). Do not imply sharing.
- Failure: "Unavailable: access denied (protected or higher-integrity process)" or "Unavailable: requires the 64-bit build / process is protected". If the list is empty and the call succeeded: "None reported".
- The module list is a snapshot at open time. A "Refresh modules" button re-reads it; the timestamp is shown.

### 3.5 Network region

- Source: system TCP/UDP owner-PID tables filtered by focus PID; IPv4 and IPv6.
- Each endpoint node: protocol, local `addr:port`, remote `addr:port` (for connected TCP), state (LISTEN, ESTABLISHED, etc.).
- Show "No endpoints observed (checked hh:mm:ss)" when the tables succeeded and no row matches. Show "Unavailable: <reason>" when the call failed. These must never look the same.
- Refreshed on open and by user action; background ticks do not re-query the full table unless the user enables "live network refresh" (post-MVP).

### 3.6 Services region

- Source: SCM enumeration with `SERVICE_STATUS_PROCESS.dwProcessId`.
- Each service node: service name, display name, state (RUNNING/STOPPED/...). Note when several services share the process (svchost).
- "No service hosts in this process observed" when enumeration succeeds and none matches.
- Unavailable if SCM enum fails.

### 3.7 Publisher/signature (shown on focus and ancestors)

States, in order of certainty:
- `Signed — <signer common name>` and chain status (valid / untrusted / expired) — **confirmed** fact from `WinVerifyTrust`.
- `Unsigned` — file has no signature.
- `Signature invalid or untrusted` — verification failed; show reason code briefly.
- `Unavailable: <reason>` — file not readable or check failed.
- `CompanyName` from the version resource, when present: shown as "File metadata: <CompanyName>", clearly separate from signature. Metadata is **not** proof of identity.

## 4. Edge and node visual language

| State | Edge style | Node badge | Text requirement |
|---|---|---|---|
| Confirmed | Solid line, full opacity | Check icon | "Confirmed: <one-line source>" |
| Inferred | Dashed line (long dash), 80% opacity | "?"-in-circle icon, amber-neutral tone | "Inferred: <reason>" |
| Unavailable / not visible | Dotted line to a grey ghost node, "??" badge | Ghost node with lock or eye-slash icon | "Not visible: <reason>" and what would unlock it if known |
| Exited (pinned) | Dimmed solid/dashed | Clock icon | "Exited at hh:mm:ss (last seen)" |
| Live | Animated pulse is **not** used on the map; live state is shown by a "Live" pill in the header and by changing values | — | "Live" header pill |

Rules:
- No state relies on color alone. Every state has a shape/pattern/icon and a text label (accessibility NFR-302).
- Ghost nodes are not clickable as processes; hovering/selecting shows the explanation panel.
- Edge labels appear on hover/focus and in the side panel; at low zoom, a compact legend remains.

## 5. Confidence model (normative)

Every node that represents a fact or relationship carries a confidence state and an evidence record. The evidence record has: `source_api`, `observed_at`, `note`.

### 5.1 Confirmed

Use only when an OS API reports the link directly **and** a consistency check passes:

| Relationship | Confirmed when |
|---|---|
| Focus has parent P | P is in the snapshot, P's creation time < focus creation time, PPID == P.pid |
| Focus has child C | PPID(C) == focus.pid and creation(C) ≥ creation(focus) and both are live in same snapshot |
| Module M loaded in focus | `EnumProcessModulesEx` on the live focus returned M's base address/path at time T |
| Endpoint E owned by focus | OS owner-PID table returned E with owning PID = focus.pid at time T |
| Service S hosted by focus | SCM status returned `dwProcessId` = focus.pid at time T |
| Signed by X | `WinVerifyTrust` returned valid signature and signer X, for the file at the path at time T |
| Exe path, user, start time | Directly returned by the API for the live process |

### 5.2 Inferred

Use when the link is plausible from indirect data and name the reason:

| Situation | Inference reason (enum) | UI text |
|---|---|---|
| PPID points to no live process | `ParentExited` | "Parent PID N is not running; it likely exited before sampling" |
| PPID points to a process created after the child | `PidReused` | "PID N was reused by a newer process; the original parent exited" |
| Creation times too close or clock anomaly | `TimestampsTooClose` | "Cannot confirm parent order from timestamps" |
| Service/endpoint tables stale or failed but cached data exists | `StaleCache` | "Last observed at hh:mm:ss; current state unknown" |
| ETW event (post-MVP) with parent PID but parent record missing | `EventOnly` | "Parent recorded in start event; parent process record not available" |

Never use "inferred" as an excuse for a guess about identity. If the user would not accept the reason as evidence, do not draw the link.

### 5.3 Unavailable

Use for missing data or unobservable relations, with a reason from this list:

`AccessDenied`, `ProtectedProcess`, `ProcessExited`, `RequiresAdmin`, `NotCollectedInThisVersion`, `NotSupportedOnThisSystem`, `MonitoringDisabled`, `Timeout`, `OsError(code)`.

Also include what would help, when known, e.g., "Requires administrator: run ProcessLens as administrator to try again" (post-MVP elevation) — but never imply a guarantee.

### 5.4 Retrospective limits (must be stated in UI)

- The Roadmap describes processes seen **since monitoring started** (or since the app opened), not the full boot history.
- A process that started and exited between two samples (faster than the refresh interval) may never appear. The refresh interval is shown in the header.
- Parent links after a parent exits can only be inferred.
- A process created by a non-parent mechanism (e.g., a service manager, broker, or COM activation) shows the OS-reported creator. The Roadmap must not claim "these are all the causes" — it shows the reported creator and observed children.
- Module enumeration reports currently loaded modules; unloaded DLLs are not shown.

## 6. Interactions

| Action | Mouse | Keyboard | Result |
|---|---|---|---|
| Pan | Drag empty area | Arrow keys when map has focus (or WASD) | View moves |
| Zoom | Wheel / pinch | `+` / `-` | 0.2×–2.5× |
| Select node | Click | Tab / arrows to node, Enter/Space | Side panel shows details and evidence |
| Recenter on process node | Double-click or "Recenter" button | `R` on selected | Focus becomes that process; breadcrumb updates |
| Expand/collapse group | Click group header / chevron | Enter on group | Toggles visibility only |
| Search in map | `/` or search box | `/` | Filters/highlights nodes; Enter selects first match |
| Why is this here? | Right-click → "Why?" or info icon in side panel | `W` on selected | Shows confidence, source API, time, note |
| Toggle legend | Always visible; `L` focuses it | `L` | n/a |
| Toggle list view (accessible companion) | Button in header | `Tab` to toggle | Shows the same relationships as nested lists/tables |
| Exit Roadmap | Back to Explorer | Esc (when no selection popover) | Returns to Explorer with same selection |
| Filter relation types | Checkboxes in header (Children, Modules, Network, Services) | Accessible checkboxes | Hides/shows bands; hidden bands say "Hidden by filter" |

## 7. Live vs historical separation

- Header shows one of: **Live** (green dot + text), **Paused** (last snapshot time), **Historical snapshot** (pinned exited process, with "last seen hh:mm:ss").
- Live values (CPU, memory) are visually marked with a live indicator; historical values are prefixed "last:" or shown greyed with timestamp.
- On live tick: numeric badges update; node positions do not change; new children appear as "new" until the user acknowledges them or for 5 seconds; exited children change to exited style.
- Pinned snapshot: the whole map is historical; no values change; a banner explains why (process exited, or user pinned).

## 8. Limits and scale

| Case | Handling |
|---|---|
| Process has 1,000+ modules (e.g., Chromium-based app) | Group + truncate to 20 chips initially, search, "show all" renders up to 500 chips; full list available in side panel table; warn "Large module list (1,234) — showing first 500" |
| Process has 200+ children | Band shows first 12 + "+N more"; side panel lists all with virtualized rows |
| Process has 300+ network endpoints | Band shows first 10 + "+N more"; side panel lists all |
| Ancestor depth > N | "Show parent of <parent>" button extends one level; max 32 for safety |
| Focus has 0 visible relationships | Show an explicit "Nothing observed" state with reasons and timestamps; never a blank canvas |
| Cytoscape node budget | Target ≤ 300 visible nodes in MVP (focus + ancestors + children + grouped module chips + endpoints). Full lists live in the side panel. Benchmark at 500 nodes. |

## 9. Accessibility companion (mandatory)

A "List view" renders the same `RoadmapModel` as accessible HTML: headings and lists by region, with confidence as text ("Confirmed", "Inferred: parent exited", "Not visible: access denied"). It is not a fallback developed later; Phase 2 ships it with the map.

## 10. Acceptance criteria for MVP Roadmap

1. Selecting any accessible process and opening the Roadmap shows a focused map with origin, children, modules, network, services, and publisher in ≤ 1 s for typical processes.
2. For a protected or elevated process, the map shows baseline identity and explicit "Unavailable: access denied / protected process" states for restricted regions; nothing is blank and nothing crashes.
3. For a process whose parent exited (common: launched from a terminal that closed), the map shows the parent-exited placeholder, an **inferred** edge, and the explanation; no unrelated process is drawn as the parent.
4. For a PID-reuse test fixture, the newer process is never shown as parent.
5. Every node/edge has a "Why is this here?" explanation with source and time.
6. The map works with keyboard only and with the companion list view.
7. Live updates never move node positions.
8. A pinned exited process shows a clear "Historical snapshot" state; no value continues to update.
9. Visual state does not rely on color alone.
10. No network calls, no disk writes from browsing the Roadmap (except user-exported files).

## 11. Post-MVP roadmap features (not in v0.1)

- **File handles / locked-file lookup** (v0.2): targeted Restart Manager lookup from a file path; optionally elevated handle table with clear "requires admin" labeling.
- **Activity strip** (v0.2, opt-in elevated): ETW `Microsoft-Windows-Kernel-Process` events 1 (ProcessStart), 2 (ProcessStop), 5 (ImageLoad), 6 (ImageUnload). Clearly labeled "Event data (live capture since hh:mm:ss; requires administrator)". Not retrospective.
- **Session timeline** (v0.3): local, opt-in recording of snapshots and observed events for the current session; user can save/export; no automatic upload.
- **Shared module view** (v0.3): shows which other processes map the same DLL path, computed from current snapshot.
- **Call stack / threads** (not planned; leave to System Informer).
