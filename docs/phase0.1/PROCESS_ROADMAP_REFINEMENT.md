# ProcessLens — Process Roadmap Refinement (Phase 0.1)

> **Purpose:** Decide whether the Process Roadmap can be built as designed, and give a concrete, simpler MVP design.
> This replaces the *implementation detail* of `PROCESS_ROADMAP_SPEC.md` for v0.1. The original file stays as a historical record. Superseded points are listed in `DECISION_CHANGELOG.md`.
> Markers: **[V]** verified against a primary source; **[A]** assumption or design choice.

## 1. Feasibility verdict

The Roadmap is feasible as an **investigation interface** for a non-admin user on Windows 10/11 with the revisions below. It cannot be a complete or perfectly accurate map. That was true in Phase 0; this review makes the limits concrete:

| Relationship | Can we establish it? | State in v0.1 | Limit the UI must state |
|---|---|---|---|
| Origin: reported parent | Yes, from OS-reported PPID + creation times in one snapshot | Confirmed ("Reported by Windows") or Inferred | Windows lets a creator choose a different parent process; parent can exit before the child; PIDs are reused. [V] |
| Origin: ancestor chain | Same rule applied up the chain | Confirmed / Inferred per link | Stops at first missing/inferred parent; no history before monitoring start |
| Origin: executable path | Yes (`QueryFullProcessImageNameW`) | Confirmed field | Access denied for protected/elevated processes |
| Origin: command line | **Best effort only.** No supported fast API. [V] | Confirmed field when returned; Unavailable otherwise | Method is undocumented; may fail; process can alter its own command line; WMI fallback is Tier 2 |
| Origin: signature/publisher | Yes for **embedded** signatures, offline | Confirmed field | Catalog-signed files not checked in v0.1; file `CompanyName` is metadata, not proof of identity [V] |
| Children | Yes, reported PPID of live processes in current snapshot | Confirmed ("Reported child") or Inferred | Only processes alive while monitoring runs; short-lived children can be missed; not proof of being the actual creator |
| Loaded modules | Yes, on demand for the focus process | Confirmed snapshot at time T | Access denied for protected/higher-integrity processes; list changes over time; snapshot only |
| Network endpoints | Yes, system table filtered by PID, on demand | Confirmed snapshot at time T | Endpoint table is system-wide and PID-based; can be stale by seconds; UDP has no remote address |
| Services | Yes, SCM enumeration, on demand | Confirmed snapshot at time T | Shared host processes map many services to one PID |
| File handles | Not in v0.1 | Unavailable: "Not collected in this version" | Needs admin and undocumented system-wide table, or a targeted lookup (Restart Manager, Tier 3) |
| Activity / event timeline | Not in v0.1 | Hidden | ETW needs elevation and only sees events during capture (Tier 3) |

**Why this is still worth building:** for ordinary same-user processes (which is most of what people investigate), every Tier 1 region can show direct evidence, and the map makes relationships that are otherwise split across tabs visible in one place. For restricted processes the map is still useful as an honest "this is what Windows will and will not tell me" view.

## 2. Why the map is an investigation interface, not a decorative tree

The difference is in the operations the user can do:

1. **Ask "why is this here?"** on any node or edge → confidence, one-sentence reason, source API, observed time, limit.
2. **Recenter** on any process node (parent, child, or focus) and **go back**; a breadcrumb shows the path. This turns the map into a way to walk a process tree in any direction, with each step carrying its evidence.
3. **Search** for a node by name/PID/path; matches inside collapsed groups are listed and can be revealed.
4. **Filter relation types** (Children, Modules, Network, Services) to remove noise; hidden groups say "Hidden by filter".
5. **Expand/collapse** groups and **pin** a process as a reference.
6. **Inspect lists** (all modules, endpoints, services) in the side panel, where text is searchable and accessible.
7. **Compare live vs snapshot**: every expensive data group shows when it was observed and a "Refresh" button; live CPU/memory badges update without moving nodes.

Without these, it would be a pretty tree. With them, it answers "where did this come from, what did it start, what does it use" in one flow.

## 3. Revised design: fewer nodes, clearer regions

### 3.1 Layout

```
┌───────────────────────────────────────────────────────────────────────────────┐
│ ‹ Back   explorer.exe › pwsh.exe › git.exe        [Live ●]  [Search nodes]     │
│ Filters: ☑ Children ☑ Modules ☑ Network ☑ Services      [List view] [Refresh] │
├──────────────────────────────┬───────────────────────────┬────────────────────┤
│ ORIGIN                       │ FOCUS                     │ DEPENDENCIES       │
│                              │                           │                    │
│ [ghost: parent exited] ┄┄┄┄┄┄┼┄┄▶ ╔═══════════════════╗   │  ┌─ Children(3) ──┐ │
│        (inferred)            │    ║ git.exe     PID 7820║  │  │ [node][node]   │ │
│ [explorer.exe] ──────────────┼──▶ ║ user · started 14:03║  │  │  +1 more       │ │
│   (reported by Windows)      │    ║ CPU 1.2% · 64 MB   ║  │  └────────────────┘ │
│                              │    ╚═══════════════════╝   │  ┌─ Modules(47) ──┐ │
│ Launch facts:                │         │       │          │  │  47 items · ⊞  │ │
│  exe    C:\...\git.exe       │         │       └──────────┼─▶│  [expand hub]  │ │
│  cmd    git status           │         └──────────────────┼─▶└────────────────┘ │
│  user   alice                │                            │  ┌─ Network(2) ───┐ │
│  sig    Signed: Git           │                            │  │  2 endpoints ⊞ │ │
│  limits: ...                 │                            │  └────────────────┘ │
│                              │                            │  ┌─ Services(0) ──┐ │
│                              │                            │  │  none observed │ │
│                              │                            │  └────────────────┘ │
├──────────────────────────────┴───────────────────────────┴────────────────────┤
│ ⊆ SIDE PANEL (selected node / expanded hub list / Why is this here?)           │
├───────────────────────────────────────────────────────────────────────────────┤
│ ── Reported by Windows   ┄┄ Inferred   ·· Not visible   ◷ Exited   ?  Why?    │
└───────────────────────────────────────────────────────────────────────────────┘
```

### 3.2 Regions and node budget (ADR-016)

| Region | Default visible nodes | Cap | Overflow |
|---|---|---|---|
| Focus | 1 | 1 | — |
| Origin | Ancestors up to depth 5; ghost placeholder if inferred | 5 ancestors (+1 ghost) | "Show parent of …" (one level at a time) |
| Children | Up to 8 child nodes (process nodes) | 8 + "+N more" node | "+N more" opens full list in side panel |
| Modules hub | 1 hub node with count + status | 1 hub (+ up to 12 item nodes when expanded) | "Show all" in side panel |
| Network hub | 1 hub node with count + status | 1 hub (+ up to 12 item nodes when expanded) | "Show all" in side panel |
| Services hub | 1 hub node with count + status | 1 hub (+ up to 12 item nodes when expanded) | "Show all" in side panel |
| **Total canvas nodes** | **≤ ~18** | **≤ ~30** | Lists are in the side panel |

Why hubs: a process with 47 DLLs and 300 endpoints is normal. Drawing them as chips makes the map unreadable and adds no understanding. The hub node communicates "47 modules, checked at 14:05:22"; expanding shows the first items on the map, and the side panel holds the complete, searchable, virtualized table. Cytoscape compound nodes are available if a visual group box is wanted; at ≤30 nodes their documented extra cost is irrelevant. [V for compound node support; A for cost at this size]

### 3.3 Node and edge visual language (refined)

Use plain labels and more than color [V: no state is color-only]:

| State | Edge | Node style | Label text |
|---|---|---|---|
| Reported by Windows ("confirmed") | Solid line, arrow | Normal; check badge | "Reported by Windows" |
| Inferred | Dashed line | "?" badge; amber-neutral border | "Inferred — parent exited" / "Inferred — PID was reused" / "Inferred — timestamps too close" |
| Not visible (unavailable) | Dotted line to ghost node | Ghost node, lock/eye-slash icon | "Not visible — access denied", "Not visible — protected process", etc. |
| Not observed | No edge (no node) | Hub shows count 0 | "None observed (checked hh:mm:ss)" |
| Exited (pinned map) | Dimmed | Clock badge | "Exited at hh:mm:ss — last seen" |
| Live | — | Values update; "Live" pill in header | "Live ●" |

The legend stays visible at all zoom levels as a bottom bar (not inside the pannable canvas).

## 4. Relationship rules for v0.1 (normative)

All checks use **one process snapshot** per observation. A snapshot is a map keyed by PID for the pass; a parent lookup uses the parent's creation time from the same pass. This avoids races between separate enumerations. [V: PIDs are reused; parent may exit]

### 4.1 Origin / reported parent (ADR-020)

1. Child has OS-reported `PPID = P` and a valid creation time `T_c`.
2. Case A — `P` is in the same snapshot, `T_p < T_c` (by more than 1 s): **Reported by Windows** edge. Evidence: "Windows reports P as parent (PPID N); P started before this process (Δ = …)." Limit note in the why-panel: "Windows allows a creator to set a different parent process, so this is the reported parent."
3. Case B — `P` is missing from the snapshot: **Inferred** edge to a ghost node: "Parent (PID N) exited before this snapshot." No live node. The child appears under the orphan group in the tree.
4. Case C — `P` is in the snapshot but `T_p > T_c + 1 s`: **Inferred** ghost node: "PID N was reused by a newer process; the original parent exited." **No edge** to the newer process, and the newer process is never shown as the parent.
5. Case D — `|T_p − T_c| ≤ 1 s` or timestamps unavailable: **Inferred** edge with "timestamps too close to confirm order" (attach only when `P` is in snapshot and `T_p ≤ T_c`; otherwise treat as Case B/C).
6. Self-parent (PPID = own PID) or cycles: break; mark Inferred; never loop.
7. Ancestor chain: repeat the rule for each parent. Stop at the first Inferred/missing link and show the ghost; a max depth (default 5, hard limit 32) prevents loops.
8. Re-check on live ticks: if the reported parent exits, the link becomes Inferred (parent exited) and the node becomes a ghost; the map must not keep showing the parent as live. If a new process later gets the old PID, it must not appear as parent (Case C).

### 4.2 Children

1. A process `C` in the snapshot is a **Reported child** of focus `F` when `PPID(C) == F.pid` and `T_c ≥ T_f` (both from the same snapshot).
2. If timestamps are inconsistent or within tolerance, mark Inferred with reason; if `T_c < T_f` by more than 1 s, `F` cannot be the parent: show the child as orphan/unknown, not under F.
3. Live behavior: a new live child appears in a new slot in creation-time order (stable: existing nodes do not move). A child that exits changes to "Exited at hh:mm:ss", stays dimmed until the user refreshes the map or recenters, then is removed from the live map. The side panel keeps the last observed facts with the exit time.
4. "No children observed since hh:mm:ss" — never "no children" or "no children ever".
5. Children that started and exited between two ticks cannot be shown. The refresh interval is shown in the header. [V: sampling limit]

### 4.3 Modules (hub)

- Snapshot at open/refresh time from `EnumProcessModulesEx(LIST_MODULES_ALL)` on the focus (64-bit build); Tool Help module snapshot as fallback.
- State: Confirmed (source: API, time) for the list. Failure → Unavailable with `AccessDenied` / `ProtectedProcess` / `OsError`. Success with zero items → "None reported". [V for API caveats]
- Display: hub shows count and "checked at"; side panel table: name, path, company (from `GetFileVersionInfo`, metadata), search. Expanded map items show up to 12 chips (name only).
- Module sharing across processes is Tier 2/3 (requires a system-wide scan; not in v0.1).
- A suspended/new process may report no modules; do not label that as failure.

### 4.4 Network (hub)

- Snapshot at open/refresh from owner-PID TCP/UDP tables (IPv4 + IPv6). Each endpoint is **Confirmed** as "owned by PID N at hh:mm:ss". No module attribution in v0.1 (`GetOwnerModuleFromTcpEntry` returns empty for non-admins on system-folder apps [V]).
- Columns: protocol, local addr:port, remote addr:port (TCP connected only), state. UDP listeners have no remote or state. [V]
- Failure → Unavailable; success + zero rows → "No endpoints observed (checked hh:mm:ss)". Never merged.
- Because the table is system-wide and PID-keyed, the why-panel states: "Reported by the system endpoint table at hh:mm:ss; a PID can be reused after a process exits." The focus must still be alive at query time; if it exited, keep the last list and mark it stale.

### 4.5 Services (hub)

- Snapshot from SCM (`SC_ENUM_PROCESS_INFO`, `SERVICE_WIN32`), mapping `SERVICE_STATUS_PROCESS.dwProcessId == focus.pid`. Confirmed at time T.
- Shared hosts: list all services in the process, with a note "8 services share this process" when count > 1. [V]
- Failure → Unavailable; zero rows → "No service hosts in this process observed (checked hh:mm:ss)". `dwProcessId = 0` services are ignored (not running). [V]

### 4.6 Signature and publisher (launch facts card; not a hub)

- Verification: embedded Authenticode via `WinVerifyTrust` with offline flags; signer name via documented `WTHelper*` helpers (best effort); `CompanyName` from the version resource as separate "File metadata". [V]
- States: `Signed — <signer>` (chain valid) / `Untrusted certificate chain` / `Signature invalid` / `No embedded signature found (catalog signatures not checked in this version)` / `Could not verify offline: certificate chain not in local cache` / `Unavailable — file not readable`. [V for status codes]
- The why-panel: source `WinVerifyTrust` (embedded signature), observed time, cache-only note.

### 4.7 File handles and activity

- v0.1: not shown as a map region. A single line in the "Limits" part of the Origin card: "File handles and live activity: not collected in this version." This is honest and avoids ghost hubs for features that do not exist.
- Tier 3: targeted file-lock lookup (Restart Manager) and opt-in ETW activity strip (elevated); system-wide handle table only if it proves stable, and never required.

## 5. Interaction specification (v0.1)

| Action | Input | Result | Notes |
|---|---|---|---|
| Select node | Click / Tab+Enter | Side panel shows node facts + evidence + actions | Hover shows compact tooltip |
| Recenter on process node | Double-click / "Recenter" button / `R` | That process becomes focus; previous focus goes into Back stack; breadcrumb appends | Ancestors, children, focus only; hub items are not process nodes |
| Back | Back button / `Backspace` or Alt+Left | Return to previous focus | Breadcrumb remains consistent |
| Pan | Drag empty canvas | View moves | Arrow keys when canvas has focus |
| Zoom | Wheel / pinch / `+` `-` / Fit button | 0.25×–2.5× | Buttons for Fit and Center-on-focus |
| Expand/collapse hub | Click hub / Enter | Toggles up to 12 item chips on canvas; side panel opens the list | Collapsing keeps data, hides nodes; hub shows count |
| Expand/collapse children | "+N more" node / Enter | Full child list opens in side panel | Map shows ≤8 children |
| Search nodes | `/` or search box | Highlights/selects matches; matches inside collapsed hubs listed with "Reveal" | Search covers focus, ancestors, children, hub items |
| Filter relation types | Checkboxes in header | Hides/shows Children band or a hub; a hidden band states "Hidden by filter" | Filter state not persisted as "data missing" |
| Why is this here? | `W` / info icon / right-click | Evidence panel: state, reason, source API, observed time, limit | Every node/edge has it |
| List view toggle | Button / `Tab` to toggle | Accessible HTML rendering of the same model | Primary screen-reader path |
| Refresh details | Button on map header | Re-reads modules, network, services, signature for focus | Updates "checked at" timestamps |
| Pin | Button in focus card | Keeps focus reference while navigating | Optional convenience; does not freeze the map |
| Exit map | `Esc` | Back to Explorer with selection | Selection stays in sync |

### 5.1 Keyboard and accessibility

- The canvas gets keyboard focus; a visible focus ring surrounds the selected node. Arrow keys move between adjacent nodes in the map order (origin → focus → children → hubs). Enter selects/recenters; `W` opens evidence; Esc goes back.
- Because a canvas graph has limited screen-reader support [V: Cytoscape maintainers say the app must design its own accessibility], the **List view is the primary accessible interface**, not an afterthought. It mirrors every region, count, state, and evidence text as semantic HTML.
- Automated checks (axe-core) run on the list view and side panel; manual Narrator pass per release.
- No state relies on color alone. Contrast AA in both themes.

### 5.2 Empty, unavailable, and limit states (wording rules)

- "None observed (checked hh:mm:ss)" — call succeeded, zero results.
- "Not visible — access denied. This process runs at a higher privilege level." — access boundary.
- "Not visible — protected process. Windows restricts access even for administrators."
- "Not collected in this version" — feature absent (file handles, activity).
- "Hidden by filter" — user hid it; one click restores.
- "Historical snapshot — last seen hh:mm:ss" — process exited or app paused: whole map frozen, values marked.
- "Reading modules…" — loading from a background query; never freeze the UI.

## 6. Concrete MVP implementation plan (Phase 2)

Data flow (revised; see `REVISED_ARCHITECTURE.md` for component details):

1. UI calls `get_roadmap(key, options)` → `processlens-app` gathers the semantic pieces from `processlens-windows` (origin/live siblings from latest snapshot; on-demand modules, network, services, signature) and builds a `RoadmapModel` in `processlens-core` (regions, nodes, edges, confidence, evidence, counts, overflow, "checked at").
2. UI runs `layoutRoadmap(model)` (pure TS) → coordinates for visible nodes.
3. Cytoscape updates with `preset` positions; styles map model state → line pattern/icon/label.
4. Live tick (Channel) updates only: focus CPU/memory, child live badges, child added/exited state, parent-exited transition to ghost.
5. Interactions: recenter/back call `get_roadmap` for the new focus (cached LRU ~10); expand hub uses data already in the model; "Refresh details" calls `get_roadmap` with refresh flag (invalidates that key's caches); search and filters are pure UI.

Work breakdown (see `REVISED_ROADMAP.md` for dates/estimates):
- M2.0 Spike: `WinVerifyTrust` offline flags + signer extraction; class 60 success/failure; module enumeration rights (1 day) — resolves open API questions before UI work.
- M2.1 `processlens-windows` detail adapters, each returning `Field<T>` with reasons and evidence; fixture-based tests.
- M2.2 `core`: confidence rules (parent/child/PID reuse), roadmap semantic model + counts/overflow; unit + snapshot tests.
- M2.3 UI: pure TS layout + Cytoscape rendering/styles; focus card and launch facts.
- M2.4 Interactions: recenter/back/breadcrumb, pan/zoom/fit, hubs expand, search, filters, evidence panel.
- M2.5 Accessible list view + keyboard model + Narrator pass.
- M2.6 Live/pinned/paused states, loading/error states, 500-module and 300-endpoint fixtures, VM QA, performance check.

## 7. Acceptance criteria for the v0.1 Roadmap (revised)

1. Opening the Roadmap for an accessible process shows the map with origin, children, and three hubs in ≤ 500 ms; details (modules, network, services) may fill within ≤ 1.5 s (measured; adjust if targets are too strict).
2. The default canvas shows ≤ ~18 nodes; no region renders an unbounded list.
3. Every node and edge has "Why is this here?" with state, reason, source, time, and limit.
4. Parent exited → inferred ghost with explanation; PID reuse → newer process never drawn as parent; both covered by fixtures.
5. Restricted process → baseline identity visible; every unavailable region says "Not visible — <reason>"; no blank areas, no crash.
6. Zero results never look like failures, and failures never look like zero.
7. Live updates never move existing nodes; an exited child becomes an exited node until refresh; pinned/exited focus shows the historical banner and frozen values.
8. Command line unavailable (or class 60 removed) leaves every other Tier 1 feature working.
9. Keyboard-only flow works: search → select → recenter → why → back. List view matches the map's content.
10. Visual states are readable without color; contrast passes; Narrator pass recorded.
11. No network requests during any Roadmap flow (signature checks cache-only); verified with a monitor.
12. Module, network, services, and signature queries run only when the Roadmap or details requests them; a 1 Hz Explorer-only session makes none.

## 8. What is removed or deferred versus Phase 0

| Item | Phase 0 | Phase 0.1 |
|---|---|---|
| Visible module/endpoint/service chips on map | Up to 20 + "show all"; 300–500 node target | Hubs with ≤12 expanded items; lists in side panel; ≤ ~30 nodes |
| Layout location | Rust | TypeScript pure module |
| Per-tick network refresh | Optional | Not in v0.1; on demand only |
| File handles / activity regions | Specified placeholders | Not shown on map; one "not collected" line |
| Parents shown as "confirmed parent/creator" | Yes | "Reported by Windows"; spoofing caveat |
| Publisher "Signed/Unsigned" | Yes | "No embedded signature found; catalog signatures not checked in v0.1" |
| Parent chain depth "show more" one at a time | Yes | Keep (max 32) |
| Pin button | Yes | Keep (small) |

## 9. Open Roadmap questions

1. Should the default canvas show expanded previews (first 3 items) inside hub nodes, or only counts until the user expands? (Recommendation: counts only by default; fewer visual elements.)
2. Is the 8-child visible cap right, or should it be 6? Test with a typical `svchost`/`chrome` parent in Phase 2.
3. Should the "Limits" card be always visible in Origin or behind an info icon? (Recommendation: always show two lines: sampling time and "no history before monitoring started"; full limits in a popover.)
4. When a child is created while the Roadmap is open, should it appear immediately (live) or after the next refresh? (Recommendation: immediately in a new slot, marked "new" for 5 s.)

## 10. Sources

- Parent spoofing (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`): https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute ; PID reuse/parent exit: https://devblogs.microsoft.com/oldnewthing/20200122-00?p=103355/
- Module enumeration caveats: https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-enumprocessmodulesex ; suspended-process module note: https://devblogs.microsoft.com/oldnewthing/20250526-00?p=111218
- Network table and module attribution limits: https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable ; https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getownermodulefromtcpentry
- Services: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-enumservicesstatusexa ; `SERVICE_STATUS_PROCESS`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/ns-winsvc-service_status_process
- Signature: https://learn.microsoft.com/en-us/windows/win32/api/wintrust/ns-wintrust-wintrust_data ; https://learn.microsoft.com/en-us/windows/win32/api/mscat/nf-mscat-cryptcatadminacquirecontext2
- Command line: see `WINDOWS_API_VALIDATION.md` §2.5–2.6
- Cytoscape.js compound nodes and preset layout: https://js.cytoscape.org/ ; accessibility discussion: https://github.com/cytoscape/cytoscape.js/discussions/3125
- Phase 0 baseline spec: `PROCESS_ROADMAP_SPEC.md` (historical)
