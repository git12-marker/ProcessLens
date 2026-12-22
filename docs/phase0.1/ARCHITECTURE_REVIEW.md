# ProcessLens — Architecture Review (Phase 0.1)

> **Purpose:** Challenge the Phase 0 architecture with evidence. Find errors, unneeded complexity, and risks before implementation.
> **Method:** Review of the 11 Phase 0 documents plus independent checks of Microsoft Learn, official project docs, and source code. Facts marked **[V]** are verified against a primary source (listed at the end). Facts marked **[A]** are assumptions that need a prototype or measurement.
> Phase 0 documents are historical records. This review does not change them. Corrections are recorded in `DECISION_CHANGELOG.md` and applied in `REVISED_ARCHITECTURE.md`.

## 1. Verdict

The Phase 0 architecture is mostly sound: Rust, Tauri 2, Svelte, Cytoscape.js, the confidence model, the read-only non-admin design, and the three-layer split all survive review. **But five findings need correction before Phase 1:**

| # | Finding | Severity | Correction |
|---|---|---|---|
| F1 | **`sysinfo` overlaps with our own native calls and hides failure reasons.** It uses the same Windows APIs we planned to call. Its Windows status field is effectively always "Run". Its CPU value is not normalized to 0–100%. `cmd()` cannot tell "no command line" from "access denied". | High | Remove `sysinfo`. Write a thin native Windows baseline (ADR-014). |
| F2 | **The Phase 0 CSP would break the application.** `connect-src 'none'` blocks Tauri's IPC, which uses a local `fetch` to `http://ipc.localhost` on Windows. | High | Use `connect-src ipc: http://ipc.localhost` (ADR-017). |
| F3 | **`WinVerifyTrust` can use the network by default.** The Phase 0 "no network connections" promise conflicts with unconfigured signature verification. | High | Set cache-only + no-revocation flags, always close state, and correct the privacy wording (ADR-019). |
| F4 | **"Confirmed parent" overclaims.** Windows lets a creator set a different parent process. "Confirmed" must mean "reported by Windows and consistent", not "this process created that one". | Medium–High | Rename semantics to "reported parent"; update evidence text and tests (ADR-020). |
| F5 | **Roadmap layout in Rust and a 20–300 node canvas target are both misjudged.** Layout is presentation logic and changes with UX. The canvas should show few, meaningful nodes; long lists belong in a side panel. | Medium | Move geometry to a pure TypeScript module; use resource hub nodes with a visible-node cap (ADR-015, ADR-016). |

Smaller findings: the "Status" column is not reliable without extra undocumented calls (F6); IPC events can arrive out of order under load, so the tick stream should use a Tauri Channel (F7); the "Publisher" column needs a signature check per row and does not belong in the 1 Hz table (F8); custom Tauri commands are callable from app windows by default, so "the allow-list is the capability file" was not exact (F9); the Phase 0 time estimate is optimistic (F10, see `MVP_SCOPE_REVISION.md`).

## 2. What survives review (do not change without new evidence)

| Decision | Why it holds |
|---|---|
| Rust backend, Tauri 2 shell (ADR-001) | One process, small footprint, capability model, good Windows interop. No alternative in the review beats it for this team size. |
| Svelte 5 + TypeScript (ADR-002) | Fine; still dependent on owner choice Q11. Fewer dependencies than React. |
| Cytoscape.js (ADR-003) | With the revised node cap (≤ ~30 visible nodes), Cytoscape is more than sufficient. Canvas graph, explicit positions, pattern/line styles, compound nodes if needed. No reason to switch. |
| Process key = PID + creation time (ADR-005) | Correct and necessary. |
| Confidence model with three states + evidence (ADR-005) | Core of the product; keep. Only refine wording (F4). |
| Non-admin default; read-only MVP; no actions (ADR-006, ADR-007) | Correct; unchanged. |
| No telemetry, no accounts, no updater in v0.1 (ADR-009) | Correct; fix the exact network/CSP wording (F2, F3). |
| Local JSON config only (ADR-011) | Correct. |
| Three-layer Rust split (core / platform / app) | Justified for testability and isolation; keep with strict rules (see §4). |

## 3. Findings in detail

### F1 — `sysinfo` adds overlap and hides availability

**Verified facts [V]:**
- `sysinfo` on Windows enumerates processes with `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` and Process32First/Next; gets start/CPU times from `GetProcessTimes`; memory from `GetProcessMemoryInfo`; path from `GetModuleFileNameExW`; parent from `PROCESSENTRY32W.th32ParentProcessID` and `NtQueryInformationProcess(ProcessBasicInformation)`; command line from `NtQueryInformationProcess` class 60 on Windows 8.1+ (and PEB `ReadProcessMemory` on older Windows); user from the process token. Sources: sysinfo Windows source (`src/windows/process.rs`, `system.rs`), docs.rs 0.40.5.
- Its docs say `Process::cpu_usage()` **can exceed 100%** on multi-core machines and must be divided by the logical CPU count for a 0–100% value.
- The Windows implementation initializes status to "Run". The source excerpts do not show broader status detection. (Do not treat this as proof for every version; treat "status is unreliable on Windows" as the working conclusion.)
- `Process::cmd()` docs warn that administrator privileges may be needed on Windows. The API returns an empty slice on failure, so callers cannot distinguish "denied" from "process exited" from "empty command line".

**Problem:** Our own model (`Field<T>` + `UnavailableReason`) needs failure reasons. `sysinfo` removes them. Its CPU basis differs from our stated formula, its memory fields map to working set and private commit (not private working set), and its status is noise. We already call the Windows APIs for module/network/service/signature data, and we need per-call error codes for command line and image path. The only real benefit of `sysinfo` is a future Linux backend — and Linux is Phase 5 and would also read `/proc` directly or use a crate then.

**Correction (ADR-014):** Drop `sysinfo`. Implement a small Windows baseline in one module (`windows/inspect_baseline.rs`) using the `windows` crate:
1. `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` → PID, PPID, name, thread count.
2. For each PID, open with the least right (`PROCESS_QUERY_LIMITED_INFORMATION`) for `GetProcessTimes`, `GetProcessMemoryInfo` (EX2), `QueryFullProcessImageNameW`; compute CPU% ourselves from deltas over logical CPU count.
3. Parent consistency in the same pass using creation times from step 2.
4. Command line is separate and on-demand (not in the 1 Hz tick; see `WINDOWS_API_VALIDATION.md` §4).
5. Elevation/session only on demand for selected process (Tier 1 details) — not per tick.

**Cost:** about 300–500 lines of Rust plus tests, and one less dependency. Net gain: full control of availability reasons, one CPU definition, no MSRV bump to 1.95.

### F2 — CSP bug: `connect-src 'none'` blocks Tauri IPC

**Verified facts [V]:** Tauri 2 on Windows sends IPC as a `fetch` POST to the local custom protocol (`http://ipc.localhost`). The official CSP guide's example includes `connect-src: "ipc: http://ipc.localhost"`. Tauri adds nonces/hashes for bundled script/style assets, but the documentation does not say it adds the IPC connect source for you.

**Correction (ADR-017):** Set the production CSP explicitly to include `connect-src ipc: http://ipc.localhost`. Keep `default-src 'self'`, `script-src 'self'`, `object-src 'none'`, `frame-src 'none'`, `base-uri 'none'`, `form-action 'none'`; allow `style-src 'self' 'unsafe-inline'` (needed for runtime element styles such as graph containers); `img-src 'self' data:`. Do not enable `dangerousDisableAssetCspModification`. Test that real IPC works with the policy enforced, not only report-only. Note: "no network" now means "no internet/remote host requests"; the local IPC protocol is not a network connection, but it is a `fetch` URL and must be documented plainly so nobody confuses it with exfiltration.

### F3 — `WinVerifyTrust` can retrieve data from the network

**Verified facts [V]:** Microsoft's `WINTRUST_DATA` page says that to ensure `WinVerifyTrust` "does not attempt any network retrieval when verifying code signatures", `WTD_CACHE_ONLY_URL_RETRIEVAL` (0x1000) must be set in `dwProvFlags`. The separate `fdwRevocationChecks` field defaults to `WTD_REVOKE_NONE` (0), and `WTD_REVOCATION_CHECK_NONE` (0x10) is a provider flag. `WTD_STATEACTION_VERIFY` must be paired with `WTD_STATEACTION_CLOSE` for every verification call, also on failure. Microsoft's own docs do not promise that Windows itself makes no network calls (for example, root certificate auto-update is an OS function outside the app). Also: `WTD_CHOICE_FILE` verifies an **embedded** signature only; catalog-signed files need a different documented path (`CryptCATAdmin*` + `WTD_CHOICE_CATALOG`).

**Correction (ADR-019):** Configure all signature checks with: `dwUIChoice = WTD_UI_NONE`, `fdwRevocationChecks = WTD_REVOKE_NONE`, `dwProvFlags |= WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`, `dwStateAction = WTD_STATEACTION_VERIFY`, then always call `WTD_STATEACTION_CLOSE`. Never retry without cache-only on a chain failure. Label results honestly: "No embedded signature found (catalog signatures not checked in v0.1)", "Untrusted certificate chain", "Signature invalid", "Could not verify offline: certificate chain not in local cache". Revise the product privacy sentence from "zero network sockets" to: "ProcessLens makes no network requests. Signature checks use only cached certificates and do not check revocation online." Verify with a network monitor in tests.

### F4 — Parent links are "reported", not proven

**Verified facts [V]:** `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` (documented in `UpdateProcThreadAttribute`) lets a creator use a different process as the parent. Legitimate brokers, sandboxes, and debuggers use it; it can also disguise lineage. Windows recycles PIDs; a parent can exit before its children. Microsoft's own "Old New Thing" notes both the spoofing and recycling problems.

**Correction (ADR-020):** The evidence wording is "Windows reports X as parent (PPID N)". Confirmed means: the reported parent is live in the same snapshot and was created before the child. It does not mean "X called CreateProcess". The UI label for confirmed is "Reported by Windows", the tooltip explains the limit, and tests must not assert anything stronger. This also applies to the tree view.

### F5 — Layout belongs in the UI; the canvas should not carry long lists

**Verified facts [V]:** Cytoscape.js supports compound (grouped) nodes and explicit positions (`layout: {name: 'preset'}`). Its performance guide says compound nodes and complex edge selectors cost more, which matters at large scale but not at ~30 nodes. Its accessibility discussion says the app must design its own accessibility features; a canvas graph is not accessible by itself.

**Problem:** Phase 0 put layout in Rust and imagined 300–500 visible nodes. That mixes view concerns into the domain, adds a Rust→JS coordinate contract that will change with every UX tweak, and makes a cluttered map. A map that shows focus, origin chain, children, and three resource hubs needs few nodes; module paths, endpoints, and service names read better in a table.

**Correction (ADR-015, ADR-016):** Rust returns a semantic `RoadmapModel` (nodes, edges, groups, confidence, evidence, counts, overflow). TypeScript computes positions with a pure, unit-tested function. The canvas shows ≤ ~18 nodes by default (focus + ancestors + ≤8 children + 3 hubs); expanding a hub adds ≤12 item nodes. Full lists live in the side panel.

### F6 — The "Status" column is not trustworthy in v0.1

**Basis [V]/[A]:** The Windows process status value available from our baseline is not rich (sysinfo always "Run"; Task Manager uses additional data that is not part of our documented baseline). Showing "Running" for every row adds noise and implies knowledge we do not have.
**Correction:** Remove the Status column from the Tier 1 table. Keep "running / exited" state as an internal fact and show it only in details and on the Roadmap. Suspended detection is Tier 2+ and needs a separate decision with a documented method.

### F7 — Tick stream: use a Channel, not fire-and-forget events

**Verified facts [V]:** Tauri's docs warn that rapid event emission can reach listeners out of order and recommend Channels for ordered, high-throughput delivery. A Tauri performance PR reports roughly 2.2–2.6 ms fixed cost per Windows IPC `fetch`, and internal path thresholds around 64 KiB (JSON) / 16 KiB (raw) on Windows. There is no published benchmark for our exact workload.

**Assessment [A]:** A 1 Hz compact diff of 5–20 KB is far below those thresholds. Startup snapshot of ~150–250 KB JSON is a single one-time call; if measurement shows a visible delay, send it as one raw/JSON payload via Channel or compact arrays.
**Correction (ADR-017):** `subscribe_ticks` returns a Tauri `Channel`; the sampler sends one diff per tick in order. Commands stay pull-based for details. The frontend applies updates to the table in one batch per frame (e.g., `requestAnimationFrame`) and must not rebuild all rows.

### F8 — Publisher/signature belongs to details, not the live table

The Publisher column requires a signature check per process path, which is expensive and often fails silently. With a bounded cache it is acceptable on demand, not on every tick and not for every row at startup.
**Correction:** Tier 1 table columns: Name, PID, PPID, CPU %, Memory (private working set), Start time. Publisher/signature is shown in the details panel and Roadmap (focus + ancestors only), cached by path + size + mtime with an LRU. A "Signed/Unsigned" table column and filters are Tier 2 (ADR-021).

### F9 — Tauri custom commands are enabled for app windows by default

**Verified fact [V]:** Tauri's docs say capability permissions constrain core and plugin APIs; application-defined commands registered by the app are allowed to app windows by default unless the app restricts them through the build manifest's command list (`AppManifest::commands` in `tauri-build`). Capability files alone do not enumerate our custom commands.

**Correction:** Keep the command surface small and read-only; restrict custom commands through the build manifest where supported (or add a runtime check against a fixed command allow-list); do not grant `core:default` broadly; disable `withGlobalTauri`; include no shell/fs/http plugins. Record this in `SECURITY_REVIEW.md`.

### F10 — The Phase 0 estimate is optimistic

The 9–13 week part-time figure left out several real costs: native baseline and error-mapping work, CSP/IPC integration, signature edge cases, accessibility list view, Windows VM QA, packaging, and documentation. Revised estimate: **305–405 hours for Tier 1 (about 17–23 weeks at 18 h/week, or 9–12 weeks full-time)**. Details and a "lean cut" option are in `MVP_SCOPE_REVISION.md`.

## 4. Architecture challenge: specific questions

### 4.1 Do `sysinfo` and native APIs overlap unnecessarily?
**Yes.** Remove `sysinfo` (F1). One native Windows data layer; the `SystemInspector` trait stays for a future Linux implementation.

### 4.2 Should graph layout stay in Rust?
**No.** Move geometry to a pure TypeScript function. Keep classification (confirmed/inferred/unavailable), counts, overflow logic, and evidence in Rust because they are domain rules and must be tested without a browser. The interface between them is the semantic `RoadmapModel`.

### 4.3 Is Cytoscape.js appropriate?
**Yes**, for a canvas of ≤ ~30 visible nodes with explicit positions. If the map were to show 500 module chips, Cytoscape could still do it, but the map would be hard to read. The risk is readability, not rendering performance. Cytoscape is canvas-only, so the accessible companion list view remains mandatory (already planned).

### 4.4 Can Tauri IPC handle live process updates?
**Yes, with the Phase 0.1 rules:** one startup snapshot, one ordered Channel with compact diffs per tick, lazy detail commands, no large lists in ticks. The 2.2–2.6 ms per-call fixed cost is negligible at 1 Hz; the real risk is DOM work in the UI, so updates must be batched and virtualized. Measure in Phase 1 with 1,000 synthetic rows.

### 4.5 Is the three-crate Rust workspace justified?
**Yes**, but rename `platform` to `windows` and enforce rules (ADR-023):

| Crate | May depend on | Must not contain |
|---|---|---|
| `processlens-core` | serde, time, thiserror (optional petgraph) | `windows` crate, `unsafe`, Tauri, threads |
| `processlens-windows` | `windows`, `processlens-core` | Tauri, UI logic |
| `processlens-app` | `processlens-core`, `processlens-windows`, Tauri | Direct Windows API calls (all go through `processlens-windows`) |

Why not one crate? `core` tests must run on Linux CI without Windows headers; `windows` tests (real API integration) should build without the Tauri stack; the rules give contributors clear boundaries. This is minimal ceremony, not abstraction for its own sake.

### 4.6 What about an `async` runtime in the Rust core?
Not needed. One OS thread with a timer and an `mpsc` channel is simpler than async tasks. Tauri's async commands can receive results from that thread. Tauri already brings `tokio`, so use it only if the Tauri API requires it.

## 5. Findings on the Roadmap feasibility

Full analysis is in `PROCESS_ROADMAP_REFINEMENT.md`. Short answer: **the Roadmap is feasible as an investigation interface with the revised design.** Origin, children, modules, network endpoints, and services can all be labeled with direct evidence from documented APIs for same-user processes. Limits are real and must be shown: command line is undocumented best effort; parent links are "reported" and can be inferred only after exit; protected/elevated processes deny details; file handles are not in v0.1; no retrospective history exists. Nothing in the design needs a kernel driver, admin rights, or network access.

## 6. Documentation errors found in Phase 0 (to correct in Phase 1 docs)

The Phase 0 documents stay as historical records. These statements are superseded by this package:

| Phase 0 location | Superseded statement | Correction |
|---|---|---|
| `SECURITY_AND_PRIVACY.md` SPR-02 | `connect-src 'none'` | `connect-src ipc: http://ipc.localhost` |
| `SECURITY_AND_PRIVACY.md` §1, NFR-203 | "zero network sockets" absolute claim | "ProcessLens makes no network requests; signature checks are cache-only" |
| `ARCHITECTURE.md` §2, ADR-004 | `sysinfo` baseline + native extras | Native baseline only (ADR-014) |
| `ARCHITECTURE.md` §7, PROCESS_ROADMAP_SPEC §8 | Rust layout; 300–500 visible nodes | TS layout; ≤ ~18 (+12 expanded) visible nodes; full lists in side panel (ADR-015, ADR-016) |
| `PROCESS_ROADMAP_SPEC.md` §5.1 | "Confirmed" parent/child equality | "Reported by Windows" + consistency; spoofing caveat (ADR-020) |
| `PROCESS_ROADMAP_SPEC.md` §3.7 | "Unsigned" for no embedded signature | "No embedded signature found; catalog signatures not checked in v0.1" (ADR-019) |
| `PRODUCT_REQUIREMENTS.md` FR-101 | Status and Publisher columns; path column | Remove Status and Publisher from Tier 1 table (ADR-021) |
| `PRODUCT_REQUIREMENTS.md` FR-103, FR-111, FR-112 | Filters, export, command palette in MVP | Tier 2 (ADR-022) |
| `UX_DESIGN.md` §4.1 | Table with Status/Publisher columns | Revised columns |
| `ARCHITECTURE.md` §5 | Events for tick stream | Ordered Channel (ADR-017) |
| `README_DRAFT.md`, `ROADMAP.md` | 9–13 weeks; feature list | Revised estimate and tiers |

## 7. Sources (new or re-verified in Phase 0.1)

- sysinfo docs 0.40.5, `Process`: https://docs.rs/sysinfo/0.40.5/sysinfo/struct.Process.html
- sysinfo Windows source: https://docs.rs/sysinfo/latest/x86_64-pc-windows-msvc/src/sysinfo/windows/process.rs.html ; https://github.com/GuillaumeGomez/sysinfo/blob/main/src/windows/system.rs
- Tauri CSP guide: https://v2.tauri.app/security/csp/
- Tauri calling Rust (commands, raw payload, Channel): https://v2.tauri.app/develop/calling-rust/
- Tauri capabilities: https://v2.tauri.app/security/capabilities/
- Tauri IPC performance PR: https://github.com/tauri-apps/tauri/pull/16786
- Tauri Windows installer / WebView2 modes: https://v2.tauri.app/distribute/windows-installer/
- Microsoft `WINTRUST_DATA`: https://learn.microsoft.com/en-us/windows/win32/api/wintrust/ns-wintrust-wintrust_data
- Microsoft PE signature example: https://learn.microsoft.com/en-us/windows/win32/seccrypto/example-c-program--verifying-the-signature-of-a-pe-file
- `UpdateProcThreadAttribute` (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`): https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute
- Old New Thing on parent processes and PID recycling: https://devblogs.microsoft.com/oldnewthing/20200122-00?p=103355/
- Cytoscape.js docs (compound nodes, preset layout): https://js.cytoscape.org/ ; performance: https://github.com/cytoscape/cytoscape.js/blob/unstable/documentation/md/performance.md ; accessibility discussion: https://github.com/cytoscape/cytoscape.js/discussions/3125
- Phase 0 sources remain valid unless superseded above; see `TECHNICAL_RESEARCH.md` §8.
