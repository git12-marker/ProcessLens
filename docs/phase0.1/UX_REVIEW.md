# ProcessLens — UX Review (Phase 0.1)

> **Purpose:** Check whether the Phase 0 interface communicates technical information without overwhelming ordinary users, and recommend improvements that do not expand the MVP.
> Markers: **[V]** verified fact; **[A]** design judgment. Phase 0 `UX_DESIGN.md` stays as a historical record; this file supersedes its table columns and map details for v0.1.

## 1. Verdict

The Phase 0 UX direction is right (two views, one selection, honest states, keyboard access, dark/light). But as designed it would overwhelm the ordinary user in three ways:

1. **The Explorer table carried too much.** Status is noise; Publisher invites per-row failures. A user scanning for "what is using my CPU" needs six clear columns.
2. **The Roadmap drew too much.** Up to 20 DLL chips, endpoint nodes, and service nodes in one map is a hairball for a 47-module process. Hubs plus a side panel keep the map readable.
3. **The vocabulary was the investigator's, not the user's.** "Confirmed / Inferred / Unavailable" are good internal states, but the map must first say in plain words what is known, and then show the formal state and evidence.

The fixes below are mostly removals and rewordings. They reduce build effort except for one small addition: a generated plain-language summary sentence.

## 2. Findings and recommendations

| ID | Finding | Recommendation | Scope impact |
|---|---|---|---|
| U1 | Explorer table had 10 columns including Status and Publisher; Status is unreliable in v0.1 and Publisher requires per-row verification. | Tier 1 columns: **Name, PID, PPID, CPU %, Memory, Start time**. Path, user, command line, parent link, signature in details. | Reduces work (F6/F8, ADR-021) |
| U2 | 300–500 visible map nodes would be unreadable. | Hubs (Modules/Network/Services) with counts + state; ≤8 children; ≤~18 default nodes; full lists in side panel. | Reduces work (ADR-016) |
| U3 | "Confirmed" sounds like proof. | Label edges **"Reported by Windows"**; keep "Inferred — <reason>" and "Not visible — <reason>". Why-panel explains the limit in one sentence. | Text change only (ADR-020) |
| U4 | A first-time or ordinary user sees PIDs and DLLs before understanding. | Add a **plain-language summary** at the top of the Roadmap, generated from the model: "git.exe was started by pwsh.exe (reported by Windows). It has no child processes. 47 modules are loaded. 2 network endpoints were observed. No services." One or two sentences; never claims more than the model knows. | Small (text template + tests) |
| U5 | Evidence/confidence shown as small badges may be missed. | State chip with icon + text on every node/edge; the legend is a fixed bar, not inside the canvas; "Why is this here?" is always one click away (`W`). | Already planned; clarify layout |
| U6 | "Unavailable" states could look like errors. | Use "Not visible", then the reason, then what would help if known ("Requires administrator"). Distinguish **"None observed (checked 14:05)"** from **"Not visible — access denied"** with different icons and placement. | Text/UI rule |
| U7 | Error messages risk sounding technical. | Error card: one plain sentence + "Try again" + expandable technical detail (error code). No raw NTSTATUS/HRESULT in the main line. |
| U8 | Command lines with tokens may leak on screen shares. | **"Hide sensitive values"** toggle in the status bar (masks command line, user names, paths). Off by default; first-run tip mentions it. Also masks Tier 2 exports. | Small, promoted to Tier 1 (S4) |
| U9 | Canvas keyboard access is weak for screen-reader users. | Treat the **List view as a first-class peer view**, not a hidden fallback. Keyboard map: Tab into map, arrows move selection, Enter selects/recenters, `W` why, Esc back. List view mirrors everything. | Already planned; strengthen |
| U10 | First-run confusion about the two views. | One dismissible hint on first Roadmap open: "Click a node to inspect. Double-click a process to recenter. Press ? for shortcuts." No multi-step tour. | Tiny |
| U11 | Tree mode with column sort can confuse ("why is this row here?"). | In tree mode, sort within sibling groups only; show a small note "Sorted inside each group"; default tree ordering = children by start time. | Small clarification |
| U12 | "No children observed" could be misread as "this process never created children". | Always include the observation window: "No child processes observed since 14:01:02 (monitoring started)." Add the general line in the Limits popover: no history before monitoring started. | Text change |
| U13 | Root-cause questions from ordinary users ("is this safe?", "why is this running?") cannot be answered by the app. | Do not pretend. The summary sentence says only what is observed. For unfamiliar processes, details show path, signer, parent, start time — facts that help the user decide. No reputation/AI in v0.1. | No scope change (keeps ADR-013) |

## 3. Revised Explorer wireframe

```
┌────────────────────────────────────────────────────────────────────────────────┐
│ ProcessLens        [ Explorer ]  Roadmap: git.exe (7820)        ⊘ No network   │
├────────────────────────────────────────────────────────────────────────────────┤
│ Search: [ name, PID, path…             ]   ☐ Tree mode    Refresh 1 s ▾  ⏸   │
├────────────────────────────────────────────────────────────────────────────────┤
│   Name            PID    PPID   CPU %    Memory     Start time                  │
│ ▾ explorer.exe    4120   1204    0.4     98 MB      09:12                      │
│    ▾ pwsh.exe     5512   4120    1.2     64 MB      14:01                      │
│       git.exe     7820   5512    0.1     12 MB      14:03   ← selected         │
│   chrome.exe      9032   2210    7.8      1.2 GB    13:40                      │
│   … (virtualized)                                                              │
├───────────────────────────────────────────────┬────────────────────────────────┤
│ git.exe (7820)  [Open Roadmap →]              │  Hide sensitive values [toggle] │
│ Started 14:03 (today) · user alice             │                                 │
│ Path      C:\Program Files\Git\cmd\git.exe     │                                 │
│ Parent    pwsh.exe (5512) — Reported by        │                                 │
│           Windows · Why?                       │                                 │
│ Command   git status                           │                                 │
│ Signature [Verify]  File metadata: Git         │                                 │
├───────────────────────────────────────────────┴────────────────────────────────┤
│ 1,204 processes · Live ● 1/s · Standard user — read-only · v0.1.0              │
└────────────────────────────────────────────────────────────────────────────────┘
```

Notes:
- The details panel is quick facts + Roadmap entry. Modules/network/services are **not** duplicated here; they live in the Roadmap side panel. This removes two parallel views of the same data.
- "Parent … Why?" opens the evidence panel, which works the same way in Explorer and Roadmap.
- CPU/memory numbers carry tooltips ("CPU is per total logical capacity; Task Manager's overall CPU uses a different counter basis.").

## 4. Revised Roadmap wireframe (view of the idea)

```
┌────────────────────────────────────────────────────────────────────────────────┐
│ ‹ Back   explorer.exe › pwsh.exe › git.exe       Live ●   [Search]  [List]     │
│ git.exe was started by pwsh.exe (reported by Windows). No child processes.     │
│ 47 modules are loaded. 2 network endpoints were observed. No services.         │
│ Filters: ☑ Children ☑ Modules ☑ Network ☑ Services      [Refresh details]     │
├─────────────────────────────┬────────────────────────────┬─────────────────────┤
│ ORIGIN                      │  FOCUS                     │ DEPENDENCIES        │
│                             │  ╔═══════════════════════╗ │   Children      0   │
│  [ghost: parent exited] ┄┄┄ │  ║ git.exe     PID 7820  ║ │   none observed     │
│  pwsh.exe ──────────────────┼─▶║ alice · 14:03 · 0.1%  ║ │   (since 14:01:02)  │
│  explorer.exe ─ Confirmed   │  ║ 12 MB                 ║ │                     │
│                             │  ╚═══════════════════════╝ │  ┌ Modules  47 ───┐ │
│  Launch facts               │         │         │        │  │  checked 14:05  │ │
│  exe  C:\...\git.exe        │         │         └────────┼─▶│  [Expand ⊞]    │ │
│  cmd  git status            │         └──────────────────┼─▶└─────────────────┘ │
│  sig  Reported by Windows…  │                            │  ┌ Network   2 ───┐ │
│  limits …                   │                            │  │  checked 14:05  │ │
│                             │                            │  └─────────────────┘ │
├─────────────────────────────┴────────────────────────────┴─────────────────────┤
│ SIDE PANEL: selected node facts · Why is this here? · full list when expanded  │
├────────────────────────────────────────────────────────────────────────────────┤
│ ── Reported by Windows   ┄┄ Inferred   ·· Not visible   ◷ Exited   [?] Why?    │
└────────────────────────────────────────────────────────────────────────────────┘
```

The summary sentence updates when the user recenters or refreshes. It is built only from the semantic model (counts and states), and uses "reported", "observed", "not visible" precisely as the map does.

## 5. Evidence and confidence wording (final for v0.1)

| Internal state | Map label | Plain sentence in "Why is this here?" |
|---|---|---|
| Confirmed (reported link) | **Reported by Windows** | "Windows reports pwsh.exe (PID 5512) as the parent of this process. It started before this process (14:01 vs 14:03). Windows allows a creator to set a different parent process, so this is the reported parent." |
| Inferred (parent exited) | **Inferred — parent exited** | "The reported parent PID 5512 is not running. It probably exited before this snapshot. The parent cannot be confirmed." |
| Inferred (PID reused) | **Inferred — PID was reused** | "PID 5512 now belongs to a process created at 15:20, after this process started at 14:03. The original parent exited. The newer process is not shown as parent." |
| Inferred (timestamps close) | **Inferred — timestamps too close** | "The parent and child start times are too close to confirm the order." |
| Unavailable | **Not visible — access denied** (etc.) | "Windows denied access. The process may run as administrator or as another user." |
| Unavailable (not collected) | **Not collected in this version** | "File handles and live activity are not collected in v0.1." |
| Zero results | **None observed (checked 14:05:22)** | "The check succeeded at 14:05:22 and found none since monitoring started (14:01:02)." |
| Historical | **Exited at 14:09:10 — last seen** | "This process exited. Values shown are from the last observation." |

Design rules:
- The state chip is a compact icon + text. It uses different shapes/patterns so it is readable without color. [V: no color-only encoding]
- The why-panel always ends with a "Limit" line. This is the honesty mechanism, not a disclaimer wall.

## 6. Error and empty-state copy (v0.1)

| Situation | Main message | Secondary |
|---|---|---|
| No processes available | "ProcessLens could not read the process list." | "Try again" + expandable error code |
| Verify signature fails unexpectedly | "Could not check the signature." | "Try again. The file may be in use or unreadable." + code |
| Certificate not cached offline | "Could not verify offline." | "The certificate chain is not in the local cache. ProcessLens does not use the network." |
| File not accessible | "Not visible — the file is not readable." | — |
| Process exits while viewing | "git.exe exited at 14:09:10." | "Showing the last known snapshot." + "Back to Explorer" |
| Monitoring paused | Header pill: "Paused — data from 14:02:11" | Resume button |
| No search results | "No processes match." | "Clear search" |
| Module list loading | "Reading modules…" | Skeleton rows (not a spinner-only screen) |

## 7. Keyboard and accessibility review

- **Three-click/three-key goal:** open app → type in search or sort by CPU → Ctrl+Enter opens Roadmap. Works with keyboard only.
- **Shortcuts (Tier 1):** `/` or Ctrl+F search; Ctrl+R pause/resume; Ctrl+Enter open Roadmap for selection; Esc back/close; `W` why-panel for selected node; `?` shortcuts; map: arrows/Tab move, Enter select, `R` recenter, `+`/`-` zoom.
- **Lists first:** the companion list view is a peer tab and the default surface for screen readers. It must include counts, states, checked-at times, and actionable items (recenter, reveal).
- **Announcements:** polite `aria-live` for "Process exited", "Details refreshed", "Monitoring paused" — not for each tick.
- **Focus:** visible 2 px ring in both themes; focus is restored when the side panel or why-panel closes.
- **Zoom/scale:** layouts work at 1024×720 and 4K @150–200%; text scales with Windows settings; tables use a minimum 28 px row.
- **Reduced motion:** honors the OS setting; cancels the only animation (hub expand fade).
- **Contrast:** AA in both themes; legend chips and "Not visible" states must pass, not only body text.

Verification: automated axe-core checks on Explorer, details, list view, side panel; one manual Narrator pass per release on the three main tasks; one 200% zoom pass.

## 8. What was removed from the UX to protect simplicity

| Removed/deferred | Why |
|---|---|
| Status column | Unreliable in v0.1; "Running" on every row teaches nothing |
| Publisher column in table | Needs slow per-row check; errors on ordinary systems would dominate |
| Explorer duplicate tabs for modules/network/services | Same data in Roadmap side panel; one place to maintain |
| Filters menu, command palette, export UI | Tier 2; not needed to prove the identity |
| Per-process sparklines on the map | Tier 2; live numbers are enough in v0.1 |
| Animated node motion | Never; stability rule |
| Tutorial tour | One-line hint instead |

## 9. Open UX questions for the owner

1. **Hide-sensitive-values default** (Q22): off (recommended) or on for first run?
2. **Summary sentence tone:** keep it factual and short (recommended) or make it slightly more conversational ("This process was started by…")?
3. **Root view:** should Explorer default to the flat table sorted by CPU (recommended) or to tree mode on first launch?
4. **Hub preview:** counts only until expanded (recommended), or show the first 2–3 item names inside the hub?
5. **Ancestor chain:** with depth 5, does the left column fit at 1024 px? If not, default depth 3 at narrow widths (recommendation: responsive default 3 under 1200 px, 5 above).

## 10. Sources

- Phase 0 UX: `UX_DESIGN.md` (historical)
- No-color-only rule and companion list rationale: Cytoscape.js accessibility discussion https://github.com/cytoscape/cytoscape.js/discussions/3125 (maintainers note the app must design its own accessibility); WCAG 2.1 AA contrast.
- Process table facts come from `WINDOWS_API_VALIDATION.md` (Status reliability, signature cost, access limits).
- Roadmap design rules: `PROCESS_ROADMAP_REFINEMENT.md`.
