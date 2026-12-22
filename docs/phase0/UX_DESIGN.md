# ProcessLens — UX Design

> **Status:** Phase 0 draft. Defines navigation, interaction patterns, and visual direction. No UI code exists.

## 1. Design principles

1. **One selection, two views.** A process is selected once. Explorer and Roadmap show the same selection.
2. **Dense, but organized.** Show many useful columns; group secondary facts in the details panel and the Roadmap regions.
3. **Say what you know and how you know it.** Confidence and "unavailable" are visible in the normal flow, not hidden in a help page.
4. **No dead ends.** Every empty region explains why it is empty (none observed vs unavailable vs filtered).
5. **Modern developer tool, not a legacy utility.** Native-feeling typography, quiet chrome, clear hierarchy, dark and light themes, consistent spacing.
6. **Keyboard first, mouse friendly.** All main tasks work without a mouse.

## 2. Visual direction

| Token / aspect | Direction |
|---|---|
| Density | Compact rows (28–32 px) in Explorer; comfortable spacing in Roadmap and details |
| Typography | System UI font for chrome; monospaced font for paths, command lines, PIDs, hashes |
| Color | Neutral base (dark: near-black slate; light: soft off-white). One accent color for selection/focus. Semantic colors for confirmed (calm green/teal), inferred (amber), unavailable (grey), danger only for future actions |
| Non-color encoding | Icons, line patterns, and text labels for every state (NFR-302) |
| Surface | Flat panels with thin borders; subtle elevation only for popovers/dialogs; no gradients, no glass effects |
| Motion | Minimal: 120–160 ms fades for panel changes; no animated graph physics; respect "reduce motion" setting |
| Theme | Dark (default option), light, follow Windows. Both must meet WCAG AA contrast |

## 3. App shell and navigation

```
┌───────────────────────────────────────────────────────────────────────────────┐
│  ProcessLens      [ Explorer ] [ Roadmap ]        Live ● 1 s   Theme  Settings │
├───────────────────────────────────────────────────────────────────────────────┤
│  (View content)                                                               │
├───────────────────────────────────────────────────────────────────────────────┤
│  1,234 processes · Sampling 1/s · Paused? · v0.1.0 · Non-admin (read-only)    │
└───────────────────────────────────────────────────────────────────────────────┘
```

- **Two primary views:** Explorer and Roadmap. A single top bar switches between them. The Roadmap tab shows the selected process name, e.g., `Roadmap — pwsh.exe (1234)`; if nothing is selected, the Roadmap view offers a process picker.
- **Status bar (always visible):**
  - Monitoring state: `Live ● 1/s` or `Paused (snapshot 14:02:11)`.
  - Process count.
  - Privilege state: `Standard user — read-only` or `Administrator — read-only` (later).
  - Small "no network" shield icon with tooltip: "ProcessLens makes no network connections."
- **Settings** as a modal/panel (not a third main view): Appearance, Monitoring, Roadmap defaults, Privacy, About (version, licenses, data sources).
- **Command palette:** Ctrl+K → jump to process, switch view, switch theme, set refresh rate, open glossary.
- No sidebar by default. (A sidebar adds little for two views and reduces table width.)

## 4. Explorer view

### 4.1 Layout

```
┌───────────────────────────────────────────────────────────────────────────────┐
│ Search: [ name, PID, path…            ]   Filters: [Publisher ▾] [Service ▾]  │
│ Sort: CPU ▾      ☐ Tree view      Refresh: 1 s ▾      ⏸ Pause                │
├───────────────────────────────────────────────────────────────────────────────┤
│ ▸ Name            PID    PPID   CPU%   Memory    Status   Start     Publisher │
│ ▾ explorer.exe    4120   1204   0.4    98 MB     Running  09:12     Microsoft │
│    ▸ pwsh.exe     5512   4120   1.2    64 MB     Running  14:01     Microsoft │
│       git.exe     7820   5512   0.1    12 MB     Running  14:03     —         │
│ ▸ chrome.exe      9032   2210   7.8    1.2 GB    Running  13:40     Google    │
│ …                                                                             │
├───────────────────────────────────────┬───────────────────────────────────────┤
│ Selected: pwsh.exe (5512)             │  Overview  Origin  Modules  Network   │
│ Parent: explorer.exe (4120) ✔         │  Services   [Open Roadmap →]          │
│ … details scroll …                    │  …                                    │
└───────────────────────────────────────┴───────────────────────────────────────┘
```

- **Table columns (MVP):** Name, PID, PPID, CPU %, Memory (private working set, switchable to working set/commit), Status, Start time, Publisher, Path (optional, off by default), User (optional). Column chooser in a "Columns" menu.
- **Tree view toggle:** flat sorted table (default) or hierarchy grouped by confirmed parent. Orphan processes appear under "Parent exited or unknown". Tree mode disables column sort or applies sort within each sibling group (state clearly).
- **Row selection:** single click selects and fills the details panel. Double-click or Enter opens the Roadmap for that process. Selection is preserved across ticks by process key.
- **CPU/Memory display:** numbers with small inline bar underlay (non-color cue: the number itself). Live sparkline only in the details panel.
- **New/exited rows:** new rows briefly get a "new" dot; exited rows are removed from the live table and, if selected, replaced by a pinned "exited" state.
- **Virtualized list** for smooth scrolling with 1,000+ rows. Live updates patch changed cells only.

### 4.2 Details panel (right side of Explorer)

Tabs (lazy loaded):

1. **Overview** — identity, status, user, start time, parent link with confidence and "why", command line (with footnotes: "read from process memory; can be modified by the process"), executable, publisher/signature with separate file-metadata line, elevation.
2. **Origin** — ancestor chain as a compact vertical list with confidence badges; button "Open Roadmap".
3. **Modules** — table (name, path, company), search, count, "Refreshed at hh:mm:ss", refresh button.
4. **Network** — endpoints table; or "No endpoints observed (checked …)" / "Unavailable: …".
5. **Services** — hosted services.
6. **Activity (later)** — in-memory CPU/memory history since selection; event list when ETW is enabled.

Every tab that fails shows the reason and what would help. A tab never shows a blank table without a message.

### 4.3 Search and filters

- Search matches name, PID, path, command line (when available). Multiple terms = AND. Prefix filters supported: `pid:4120`, `user:alice`, `publisher:google`, `path:temp`.
- Filter menu: publisher (signed by / unsigned / unknown), elevation (elevated / standard / unknown), has children, has network endpoints, hosts services, user, session.
- Filters and search combine. Active filters appear as removable chips. "Clear all".
- Empty result: "No processes match. [Clear filters]" — never a blank table.

## 5. Roadmap view

### 5.1 Layout

- **Header:** breadcrumb (`explorer.exe › pwsh.exe › git.exe`), state pill (`Live` / `Historical snapshot — last seen 14:05:22`), search box, relation filters (Children, Modules, Network, Services), "List view" toggle, "Refresh details", "Center on focus", "Back".
- **Main area:** the map (see `PROCESS_ROADMAP_SPEC.md` §2 for the region diagram).
- **Side panel (right, collapsible):** selected node details; evidence ("Why is this here?": confidence, source API, time, note); actions (Recenter, Open in Explorer, Copy value).
- **Legend bar (bottom, always visible):** line style → state; icons → live / exited / inferred / unavailable.
- On first open, a one-time hint (dismissible): "Click a node to inspect it. Double-click a process to recenter. Press ? for shortcuts."

### 5.2 Interaction patterns

| User goal | Path | Feedback |
|---|---|---|
| Find which process is busy | Open app → table sorted by CPU → click row | Details panel fills; row highlighted |
| See where a process came from | Double-click row → Roadmap | Focus card + Origin region; inferred links labeled |
| See what a process started | Roadmap → Children band | Child nodes with live badges; click child for side panel |
| Understand an unknown DLL | Roadmap → Modules search → click result | Side panel shows path, company, signature info if cached |
| Check network use | Roadmap → Network band, or Explorer filter "has network endpoints" | Endpoints or explicit "none observed"/"unavailable" |
| Investigate a process that just exited | Selection stays as pinned snapshot | Banner "Historical snapshot"; values frozen with timestamp |
| Go deeper into a child | Double-click child node | Recenter; breadcrumb grows; Back returns |

### 5.3 Empty, error, and limit states

| State | Presentation |
|---|---|
| Access denied for a region | Grey ghost card with lock icon: "Not visible: access denied. This process runs at a higher privilege level." |
| Protected process | "Not visible: protected process (Windows restricts access even for administrators)." |
| If the system is Windows 10 and modules are unavailable for a specific reason | Reason shown from the API |
| No children observed | "No child processes observed since 14:01:02." |
| Modules still loading | Skeleton chips with "Reading modules…" (≤ 2 s typical) |
| Huge module list | "Showing 20 of 1,234 modules. [Search] [Show all]" |
| Process exits while viewing | Toast "pwsh.exe exited at 14:05:22"; map becomes historical snapshot; no auto-close |
| Backend error | Inline error card with "Retry"; never a blank window, never a raw stack trace |
| Monitoring paused | Header pill "Paused — data from 14:02:11" on every view |

### 5.4 Plain-language explanations

- Each `UnavailableReason` maps to one short sentence and (when known) one hint:
  - `AccessDenied` → "Windows denied access. The process may run as administrator or as another user."
  - `ProtectedProcess` → "This is a protected system process. Windows blocks access even for administrators."
  - `ProcessExited` → "The process ended before this data could be read."
  - `RequiresAdmin` → "This data needs administrator rights. ProcessLens runs as a standard user by default."
  - `NotCollectedInThisVersion` → "Not collected in this version of ProcessLens."
  - `NotSupportedOnThisSystem` → "This Windows version does not support this data."
  - `MonitoringDisabled` → "Monitoring was paused or not enabled when this happened."
  - `Timeout` → "The system did not answer in time. Try Refresh details."
- "Why is this here?" panel template:
  - **State:** Confirmed / Inferred / Not visible
  - **Why:** one sentence (e.g., "Parent PID match; parent started before this process.")
  - **Source:** API name (e.g., `GetExtendedTcpTable`, `WinVerifyTrust`, `EnumProcessModulesEx`)
  - **Observed:** local time (and "live" or "snapshot")
  - **Limit:** optional note (e.g., "Parent links cannot be confirmed after the parent exits.")

### 5.5 Glossary (MVP terms)

PID, PPID, parent PID reuse, process tree, module / DLL, working set, private working set, commit, handle, service, service host, endpoint (TCP/UDP), signature / Authenticode, publisher metadata, protected process, integrity level, elevation, ETW (event tracing), inferred vs confirmed, snapshot, live vs historical. Short entries (1–3 sentences each) in a slide-over panel, linked from help icons.

## 6. Settings

| Section | Controls |
|---|---|
| Appearance | Theme (Dark / Light / System), row density (Compact / Comfortable), reduce motion |
| Monitoring | Refresh interval (0.5 / 1 / 2 / 5 s / Manual), start paused (off by default), live network refresh (off, post-MVP) |
| Roadmap | Ancestor depth (3–10, default 5), default module view (top 20 / all), show exited children until refresh |
| Privacy | "Hide sensitive values" (replaces command lines and user names in UI and exports with `••••`), diagnostic logging (off by default; local file; redaction note), Clear local data |
| About | Version, license, source link, list of data sources used, "ProcessLens makes no network connections." |

## 7. Accessibility

- Full keyboard access: Explorer table (arrows, Home/End, PageUp/Down, Enter, type-to-search), details tabs, Roadmap (companion list and map focus), dialogs with focus trap and return.
- Shortcuts: Ctrl+K palette, Ctrl+F search, Ctrl+R pause/resume, Ctrl+Enter open Roadmap, Esc back/close, `?` shortcuts, `/` search in map, `W` why-popover.
- Screen readers: table with proper headers and row count announcements; Roadmap companion list with headings; `aria-live` for status changes such as "Process exited" (polite, not spammy).
- Map nodes have accessible names (e.g., "git.exe, PID 7820, child, confirmed; CPU 0.1 percent").
- Focus ring visible in both themes; minimum target size 24×24 px.
- No state conveyed by color alone; contrast AA; respects Windows high-contrast where the webview allows.

## 8. States and edge cases

| Case | UX behavior |
|---|---|
| No processes available (API failure) | Full-page error with reason and Retry |
| App started as admin | Status bar "Administrator — read-only"; explanatory tooltip |
| Selected process exits while Explorer is open | Pinned snapshot banner in details panel; Roadmap shows historical state |
| Two processes with same name | Always show PID and path in details; disambiguate in search results |
| Process name with unusual characters (Unicode, RTL, zero-width, long) | Rendered as plain text, truncated with tooltip; no bidi confusion in critical fields |
| Very long command line (10k+ chars) | Wrap in scrollable monospace box; "Copy" button; warning when hidden |
| Clock changes / time zone | Start times shown local; relative durations use monotonic elapsed while app runs |

## 9. Look-and-feel references (not copies)

- Modern developer tools: Zed, VS Code (density, command palette, status bar conventions).
- Map interaction: any map app (pan/zoom, recenter, breadcrumb, legend).
- Avoid: ribbon toolbars, nested modal dialogs, "classic Win32" gray bevels, tiny 11 px fonts, red/yellow/green only status encoding.

## 10. Prototype checklist for Phase 1/2

- [ ] Dark and light theme token sheet
- [ ] Explorer wireframe → working table with 1,000 synthetic rows
- [ ] Details panel with all unavailable states
- [ ] Roadmap regions with all confidence styles
- [ ] Companion list view
- [ ] Keyboard walkthrough of the three main tasks
- [ ] Screen-reader pass with Windows Narrator
- [ ] Contrast check in both themes
