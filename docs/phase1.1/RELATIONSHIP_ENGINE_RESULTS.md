# Phase 1.1 — Relationship Engine Results

Crate: `prototype/core` (`processlens-core`), pure safe Rust, no OS calls.
Reports on the engine only: see `ROADMAP_PROTOTYPE_RESULTS.md` for the UI.

## 1. States and evidence model

Every edge is a `Relationship`:

```json
{
  "kind": "parent_child",
  "state": "inferred",
  "inferenceReason": "timestamps_too_close",
  "evidence": {
    "source": "Process32FirstW (PPID) + GetProcessTimes (creation time), same snapshot",
    "observedAtMs": 1797931651786,
    "note": "conhost.exe and its reported parent PING.EXE (PID 17068) started within 21 ms of each other. Their order cannot be confirmed, so the link is inferred."
  }
}
```

- `reported_by_windows` — the reported PPID exists in the **same snapshot** and
  started more than 1000 ms earlier than the child. The note always states that
  Windows lets a creator set a different parent, so this is the reported parent
  and **not proof of the creator**.
- `inferred` — a link that is plausible but not verified, with an explicit
  reason: `parent_exited`, `pid_reused`, `timestamps_too_close`, or
  `timestamps_unavailable`. `inferenceReason` is `null` for reported links.
- `unavailable` — defined in the model and styled in the UI (dotted grey), but
  **no rule emits it in this spike**. All links are either reported or inferred.
  If Phase 1 needs a third display state for "cannot classify", the rule must be
  defined by the owner.

Evidence always carries the source string (APIs used), the snapshot time
(`observedAtMs`, the snapshot timestamp) and a plain-language note that states
the limit of the claim. Ghost placeholders and inferred links have no live
record.

## 2. Classification rules (one snapshot)

For a process `child` with reported parent PID `P` and snapshot record `parent`
for `P` (all timestamps from creation time, tolerance 1000 ms):

| Condition | Result | Edge drawn |
| --- | --- | --- |
| No process with PID `P` in the snapshot | ghost node `Parent exited (PID P)`, `inferred(parent_exited)` | ghost → child |
| `child.created − parent.created > 1000 ms` | `reported_by_windows` | parent → child |
| `parent.created − child.created > 1000 ms` (parent started clearly later) | ghost `Original parent exited (PID P reused)`, `inferred(pid_reused)` | ghost → child; **no edge to the newer process** |
| `abs(diff) ≤ 1000 ms` | `inferred(timestamps_too_close)` | parent → child |
| Either creation time is unknown (`None`) | `inferred(timestamps_unavailable)` | live parent → child |
| `P == 0` (no reported parent) | no parent edge | — |
| `P == child.pid` (self-parent) | ignored as a parent link | — |

Additional rules:

- **Children**: candidates are processes whose PPID equals the parent PID and
  whose key differs from the parent key, excluding any classified as
  `pid_reused`. A child candidate whose PID is already on the ancestor chain
  (cycle) is excluded from the child list. Sorted by creation time, then PID,
  then name.
- **Cycles**: the ancestor walk keeps a visited-PID set. If the next reported
  parent PID is already visited, the walk stops and a limit string
  "Parent chain stopped: a cycle was detected in the reported PPIDs." is added
  to the graph.
- **PID reuse leftovers**: when building a focus roadmap, processes that report
  the focus PID as parent but started before the focus are counted and reported
  in the limits list, not drawn.

## 3. Graph builders

### `build_roadmap(records, focus_key, options, observed_at_ms)`

Egocentric roadmap for one focus. `RoadmapOptions` defaults:
`ancestorDepth 5`, `maxChildren 12`, `includeGrandchildren true`,
`maxGrandchildrenPerChild 6`, `maxTotalNodes 60`. `sanitized()` clamps to
depth 1–8, children 1–24, grandchildren 0–12, total 4–120.

Node order and roles: focus, then ancestors nearest-first (each may be a ghost),
then children (visible subset), then their grandchildren. Each node carries its
full record when live, its key, pid, name, role (`focus`, `ancestor`, `child`,
`grandchild`), kind (`process`, `missing_parent`) and `knownChildrenTotal`
(children observed in the snapshot before display caps). Edge ids are
`e:{source}->{target}`; ghost ids are `ghost:{childNodeId}`. The graph also
carries `totalChildren`, `hiddenChildren` and a `limits` list (plain-language
statements of caps, cycle stops, PID-reuse leftovers, parent-child-only scope
and the "no history before monitoring" statement). `FocusNotFound` is returned
when the focus key is not in the snapshot.

### `build_snapshot_graph(records, observed_at_ms)`

Full-snapshot parent-child graph used by fixture tests: one node per record,
one ghost per process with a missing/reused parent, `roots` (process nodes
without a parent), `orphanCount`. It applies the same classification function.

## 4. Fixtures and tests

Fixtures are in `prototype/core/tests/fixtures/` (`events.py` regenerates
them). All 9 fixture tests and 6 unit tests pass.

| Fixture | Case | Test asserts |
| --- | --- | --- |
| `simple_chain` | 100 → 200 → 300 → 400 | reported links both directions, evidence note, ordering, focus role |
| `missing_parent` | PID 500 PPID 999 absent | ghost node, `inferred(parent_exited)`, snapshot graph orphan |
| `pid_reused` | PID 600 PPID 100; PID 100 now created later | no node/edge to newer PID 100, ghost `pid_reused`, note text |
| `timestamps_close` | parent 1000 ms, child 1500 ms | `inferred(timestamps_too_close)` |
| `inaccessible` | PID 31 access denied, creation unknown | all restricted fields `unavailable(accessDenied)`, key `31:unknown`, link `inferred(timestamps_unavailable)` in both directions |
| `terminated_prev/next` | child 702 exits, child 703 appears, parent unchanged | diff removed=702, added=703, changed empty; new child in roadmap; old key → `FocusNotFound` |
| `cycle` | 800 PPID 801, 801 PPID 800 | at most one edge, cycle limit string, only inferred |
| (generated in test) | 20 children × 8 grandchildren | `hiddenChildren = 8`, nodes capped at 60, limits strings, `sanitized()` clamping |

Identity tests in `model.rs` cover key ids, CPU first-sample behavior, CPU
formula, PID reuse diff semantics and tracker pruning.

## 5. Live results

Observed in the running app on real data:

- `explorer.exe` (PID 6744): reported parent PID 6680 was absent → ghost
  `Parent exited (PID 6680)` with `inferred(parent_exited)`. Children: some
  `reported_by_windows` (for example `RtkAudUService64.exe` reported parent
  started 24,446 ms earlier) and some `inferred(timestamps_too_close)` (for
  example `Antigravity.exe`, `GameBarPresenceWriter.exe`, `Photos.exe`).
- Spawned `PING.EXE` (PID 17068): ghost parent `PID 17388` exited; child
  `conhost.exe` linked with `inferred(timestamps_too_close)` ("started within
  21 ms"). Both edges rendered dashed/amber; the evidence notes were shown in
  the details panel.
- When `Photos.exe` exited, the next diff removed it and the explorer roadmap
  was refreshed (7 → 6 children).
- When the focused `PING.EXE` exited, `get_roadmap` was not called with a
  missing key by the normal path; the frontend pinned the last graph. A direct
  `get_roadmap` call for a non-existent key (the "Test error propagation"
  button) returned the typed `ApiError` with code `focus_not_found`.
- Live PPID-reuse was not observed (see `PROCESS_IDENTITY_VALIDATION.md`).
- Display caps (12 children / 60 nodes) were not reached by the live focus in
  this session; they are covered by the generated-cap test. The test found and
  fixed a real bug: after the total node cap was reached, further children were
  still added (63 instead of 60). The loop now stops at the cap.

## 6. Conclusion

The relationship engine meets the workstream B requirements: it builds the
parent-child graph, detects missing parents, handles terminated processes,
prevents stale PID relationships, separates reported from inferred links, gives
an explicit reason and evidence for every inference, never claims the reported
PPID proves the creator, and has fixtures for PID reuse, missing parents,
terminated processes and inaccessible processes. The `unavailable` state is
reserved but unused.
