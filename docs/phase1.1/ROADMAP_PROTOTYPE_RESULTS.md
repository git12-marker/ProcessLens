# Phase 1.1 — Roadmap Prototype Results

Frontend: Svelte 5.63.0 (runes), TypeScript 5.9.3, Cytoscape.js 3.35.1,
Vite 8.4.5, `@sveltejs/vite-plugin-svelte` 7.4.0, svelte-check 4.8.2,
vitest 5.1.2. Directory: `prototype/ui/`.

## 1. Structure

| File | Role |
| --- | --- |
| `src/App.svelte` | state (`rowsById`, `seq`, `focusKey`, `selectedId`, `graph`, `collapsed`, banners), diff application, gap/resync logic, roadmap refresh policy |
| `src/lib/ipc.ts` | typed wrappers for the six commands and the `Channel` |
| `src/lib/types.ts` | TypeScript mirrors of all Rust DTOs + helpers (`keyId`, `reasonText`, labels) |
| `src/lib/roadmap/layout.ts` | deterministic preset layout in TypeScript (ADR-015) |
| `src/lib/roadmap/layout.test.ts` | 5 vitest tests |
| `src/components/RoadmapView.svelte` | Cytoscape instance, element/style mapping, selection highlighting, collapse handling, zoom/fit/recenter controls, legend |
| `src/components/DetailsPanel.svelte` | process details, live values from the row map, relationship/evidence cards, limits list, "Make focus" / branch buttons |
| `src/components/ProcessList.svelte` | searchable process picker (name or PID), `locked` / `exited` badges |
| `src/components/StatusBar.svelte` | live/paused indicator, seq, rows, diff counts, payload, sample time, channel→UI latency, ping RTT, gaps/resyncs, interval select, Pause/Resume, Ping, Resync, Test error propagation, backend metrics |

All graph content comes from real Windows data through `get_roadmap`. Mock
fixtures are **not** used in the UI; the fixture JSON files exist only for core
tests.

## 2. Layout

`computeLayout(nodes, edges, focusId, hidden)` assigns columns from the edges:
origin chain to the left of the focus (−1, −2, …), focus at 0, children at +1,
grandchildren at +2. Each column is stacked with 68-unit row spacing and
centred vertically around the focus; column spacing is 240 units. Nodes that
cannot be reached from the focus fall back to a column by role. Edges keep the
backend order, so children appear in creation-time order. The backend sends no
coordinates. New nodes are positioned with Cytoscape's `preset` layout; the
view then fits the graph (`fit` with 56 padding, zoom capped at 1.15).

Tests verify columns, vertical centring, non-overlap, ghost ancestor placement,
hidden nodes on collapsed branches, and the missing-focus fallback.

## 3. Visual encoding

- **Nodes**: rounded rectangles with name, PID, and (for non-focus process
  nodes with children) the known child count. Focus: blue border, larger.
  Ancestor: darker fill. Grandchild: smaller. Ghost placeholder: dashed grey
  border, darker fill, `◌ Parent exited (PID N)` or
  `◌ Original parent exited (PID N reused)`.
- **Edges** (parent-child only):
  - `reported_by_windows`: solid green line and arrow;
  - `inferred`: dashed amber line (dash pattern 7,5) and amber arrow; hover/
    selection shows the reason in the label (`Inferred: timestamps too close`,
    `Inferred: parent exited`, …);
  - `unavailable`: dotted grey style is defined but no edge has this state.
- **Module associations and other resource relationships are not implemented
  and none are shown.** The legend and details panel state "Only parent-child
  links exist in this spike."
- **Selection**: selected node gets a white border; its parent and direct
  children get a green border; incident edges get the state label; everything
  else is dimmed (opacity 0.3 nodes / 0.15 edges).
- **Collapsed branches**: a collapsed node stays visible and shows
  `▸ collapsed`; only its descendants are hidden; an overlay reports how many
  nodes are hidden.
- **Exited focus**: the last roadmap stays on screen with an overlay "The focus
  process exited. Showing the last roadmap built for it." and the details panel
  badge `exited · last model`.

## 4. Interactions — what was exercised live

The release exe was driven through real mouse and keyboard input and the window
was inspected after each action (accessibility tree + screenshots).

| Interaction | Result |
| --- | --- |
| Real data displayed | 274–286 real processes; initial focus auto-selected `explorer.exe` (PID 6744) with 7 children (later 6 after a child exited) and a ghost parent (PID 6680) |
| Click a process node | Selected `explorer.exe`; parent ghost and all children outlined green, other nodes dimmed, incident edges labeled with state/reason; details panel showed the node |
| Highlight parent and children | Verified in the same step (ghost parent + 7 children highlighted) |
| Click "Collapse children branches" | Collapsed the 4 children that had grandchildren; all 7 children stayed visible (4 marked `▸ collapsed N children`, 3 plain); overlay "Collapsed branches hide 19 nodes." |
| Click "Expand all branches" | Restored the full graph (26 nodes, 25 edges for explorer at 6 children / 18 grandchildren), overlay removed |
| Collapse a single branch | "Collapse this branch" in the details panel was verified on the first build; after the fix that keeps the collapsed node visible, the toolbar collapse/expand path was verified on the final build (same code path, `toggleBranch`) |
| Zoom in (`+` ×2) | Graph zoomed in on the focus area; screenshot confirmed larger nodes/edges |
| Recenter (`◎`) | Centred the view on the selected/focus node keeping zoom ≥ 1.0; screenshot confirmed |
| Fit (`⤢`) and drag-pan / wheel-zoom | Fit is applied automatically on every rebuild. The wheel-zoom and drag-pan gestures were **not** separately exercised; Cytoscape's built-in user zooming is enabled and user panning is left at its default (enabled). |
| Click background to clear selection | Implemented (`tap` on the canvas clears `selectedId`); not separately exercised |
| Process picker | Filtered by PID `17068` to find a spawned `PING.EXE`, clicked it, and its real roadmap was shown (ghost parent PID 17388, `conhost.exe` child inferred at 21 ms) |
| "Make focus" button | Implemented for non-focus nodes; the focus change path was exercised through the picker, not through this button |
| Process start | A spawned `ping` appeared in the list after one tick (rows 285) and its parent/child links were resolvable |
| Process exit | Terminating the focused `PING.EXE` removed it (and its conhost child) from the list; roadmap pinned with overlay and `exited · last model` badge while live ticks continued |
| Test error propagation | Showed `Error [focus_not_found] … (typed ApiError propagated from Rust …)` banner; Dismiss worked |
| Pause / Resume | Status showed `Paused` and stopped advancing seq; Resume continued live updates |
| Interval select | Switched 1000 ms → 250 ms → 1000 ms; ComboBox value and tick rate changed |
| Manual Resync | Banner `Resynced: manual refresh`, status `gaps 0 · resyncs 1`, live ticks continued afterwards |
| Ping | `ping RTT 13.20 ms` then `8.30 ms` in the status bar |
| Details panel | Showed identity, PID, PPID, creation time, access status, private working set, working set, CPU, threads, executable path, known children count; relationship cards with state badge, reason, evidence note, evidence source and observed time; "What this view does not claim" limits list |

## 5. Readability and density

- A typical focus (`explorer.exe`) produces 26 nodes / 25 edges with the default
  options (1 focus, 1 ghost, 6 children, 18 grandchildren; caps: 12 children,
  6 grandchildren each, 60 nodes total). In the default 1320×880 window the
  auto-fit makes the node labels small but legible; zoom controls and branch
  collapse make it readable. Collapsing the children with grandchildren reduces
  the visible graph to focus + ghost + 6 children and gives much larger labels.
- The session had 274–286 processes; the picker lists at most 300 rows after
  filtering and shows a "Showing N of M. Use the filter." hint otherwise.
- The legend and the identity markers (colour plus line style plus text label
  plus ghost shape) mean states are not distinguished by colour alone.

## 6. Not implemented / not exercised (UI)

- No module, service, handle or network relationships, so none are drawn or
  colour-coded.
- No keyboard navigation, no context menu, no search inside the graph, no
  minimap, no saved views/exports.
- The `unavailable` edge style is untested with real data because the engine
  never emits that state.
- Wheel zoom, drag panning, background-click clear, "Make focus", and
  `toggleBranch` on the final build were not individually exercised (see
  table); they are implemented and type-checked but not all were clicked.
- The frontend was not run in Vite dev mode (`tauri dev`), only as the embedded
  release build.
- Screenshots were inspected during the live session but are not committed to
  `phase1.1/`; the steps in the table can be repeated with the built exe.

## 7. Conclusion

Workstream D is met on real data: the roadmap shows real parent-child
relationships from the Rust backend, supports node selection with parent/child
highlighting, recenter, zoom/fit, branch collapse/expand, basic process details
and clear visual distinction of relationship states, and it invents no
module or resource edges.
