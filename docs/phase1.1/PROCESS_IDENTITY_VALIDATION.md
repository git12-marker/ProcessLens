# Phase 1.1 — Process Identity Validation

## 1. Model

```
ProcessKey = { pid: u32, creation_time_ms: Option<i64> }
```

- `creation_time_ms` is the process creation time from `GetProcessTimes`,
  converted from FILETIME (100 ns ticks since 1601-01-01 UTC) to Unix
  milliseconds.
- String identity used by the UI, maps and edge ids:
  `"{pid}:{creation_time_ms}"`, or `"{pid}:unknown"` when the creation time is
  unavailable (normally `accessDenied`).
- Every map, diff, CPU tracker entry and graph edge is keyed by the full
  `ProcessKey`, never by the PID alone.

## 2. Why PID alone is insufficient

Windows assigns PIDs from a reusable pool. After a process exits, its PID can
be given to a new process. The Windows process list reports only a numeric
parent PID (`th32ParentProcessID`). If a parent exits and its PID is reused,
the number alone would point a child at an unrelated newer process.

In this model a reused PID is two different identities, for example
`100:1000` and `100:9000`. Consequences enforced in code and tests:

| Situation | PID-only behavior (wrong) | This model |
| --- | --- | --- |
| Process PID 100 exits, new process gets PID 100 | "same process, changed name/values" | one `removed` key `100:1000`, one `added` key `100:9000` |
| Child reports PPID 100, PID 100 now belongs to a newer process | newer process shown as parent | no parent edge; ghost placeholder `Original parent exited (PID 100 reused)` with reason `pid_reused` |
| CPU delta after reuse | huge or negative delta across two processes | tracker has no entry for the new key → `awaitingNextSample` until the next sample |
| Focus on the old instance after it exits | silently turns into the new process | `focus_not_found` / pinned last model; the new process is a different node |

### Fixture demonstration (`pid_reused`)

Records: `child.exe` PID 600, created 2000 ms, PPID 100; `newproc.exe` PID 100,
created 9000 ms (same PID later). Test
`pid_reuse_is_never_drawn_as_parent` asserts:

- no roadmap node or edge references `100:9000`;
- the parent is the ghost node with reason `pid_reused`, state `inferred`;
- the note says the newer process is not shown as the parent.

### Unit test (`pid_reuse_is_remove_plus_add_not_change`)

Diffing a snapshot with PID 100 created 1000 ms against one with PID 100 created
9000 ms yields exactly one `removed` entry and one `added` entry and no
`changed` entry. Test `tracker_prunes_removed_keys_and_restarts_after_reuse`
checks that the CPU tracker restarts for the new key.

## 3. Live validation

- In the running app every row, edge and details panel shows the identity string
  (e.g. `6744:1797902769155` for `explorer.exe`), and the process list key uses
  it, so two processes with the same PID can never share a row.
- A spawned `PING.EXE` (PID 17068) was focused and then terminated. The app
  detected that the exact key disappeared, kept the last roadmap pinned, showed
  `exited · last model`, and did not confuse it with any later process.
- A `conhost.exe` child created 21 ms after `PING.EXE` was classified as
  `inferred` with reason `timestamps_too_close`, which is the intended
  conservative result when the creation order is too close to call.
- Diff updates keep working while processes come and go: `explorer.exe` started
  the session with 7 children and later had 6; `Photos.exe` disappeared through
  a `removed` diff entry.

### Not observed live

A real PID reuse event (an exited PID being reused by a new process) did **not**
occur in the focus graph during this test session. PID-reuse handling is
therefore validated by fixtures and unit tests only, not by a live reuse event.
The logic is deterministic and covered by those tests, but a live reproduction
should be added to the Phase 1 test plan (for example with a PID-forcing test
harness or a long-running soak test).

## 4. Limits and risks

1. **Unknown creation time.** When `OpenProcess` with
   `PROCESS_QUERY_LIMITED_INFORMATION` is denied, the creation time is `None`
   and the identity is `pid:unknown`. PID-reuse detection is then impossible
   for that process:
   - links to/from it are never `reported_by_windows` (they are `inferred` with
     reason `timestamps_unavailable`);
   - if such a process exits and its PID is reused by another process that is
     also inaccessible, both map to the same `pid:unknown` key. The diff would
     treat them as the same row (or as changed) instead of remove + add.
     `RemovedRow` / details keep the last known name, so a name change would be
     visible as a changed row, but identity itself cannot be proven.
   This is a real limitation of a non-elevated read-only design. It affected
   ~49 % of processes in the test session (they may never appear as a parent in
   a reported link; they still appear as children with inferred links).
2. **Timestamps have 100 ns resolution, but creation order is still not proof
   of creation.** A creator can set a different parent process (for example
   service hosts, launchers, broker processes). The engine therefore says
   "Reported by Windows" and never "created by".
3. **Close timestamps.** Two processes created within `TIMESTAMP_TOLERANCE_MS`
   (1000 ms) of each other are classified `inferred(timestamps_too_close)`
   even if Windows reports the link. This happened live (`conhost.exe` 21 ms
   after `PING.EXE`). It reduces false claims but also marks some true
   parent-child links as inferred.
4. **Processes shorter than the sampling interval** can be missed completely
   (no history). The UI text states this.
5. **Clock source.** Creation time is wall-clock (UTC) from Windows; it is not
   adjusted for clock changes during a boot. Comparisons are inside one
   snapshot, so this is acceptable for ordering processes created seconds or
   minutes apart.

## 5. Conclusion

`ProcessIdentity = PID + CreationTime` is necessary: PID-only handling fails on
reuse in diffs, CPU tracking and parent links, and the spike shows each failure
mode in tests. The model is sufficient for the prototype and for Phase 1,
provided the `pid:unknown` limitation is accepted and shown to the user (it is
shown as explicit `unavailable` fields and inferred links), and provided a
live/long-running reuse test is added in Phase 1.
