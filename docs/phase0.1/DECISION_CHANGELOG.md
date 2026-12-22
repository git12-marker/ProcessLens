# ProcessLens — Decision Changelog (Phase 0 → Phase 0.1)

> **Purpose:** Record every change to Phase 0 decisions. Nothing in Phase 0 is silently overwritten: old ADRs stay in `DECISIONS.md`, the Phase 0 documents stay as historical records, and this file states what is confirmed, amended, or superseded.
> **Status note:** All new and amended ADRs are **Proposed** and need owner approval. Reviewers do not approve on the owner's behalf.

## Part A — Status of Phase 0 ADRs after review

| ADR | Phase 0 subject | Phase 0.1 status | Note |
|---|---|---|---|
| ADR-001 | Tauri 2 shell | **Confirmed by review** (await owner approval) | No change. CSP/IPC corrections are in ADR-017. |
| ADR-002 | Svelte 5 + TS + Vite | **Confirmed by review**, conditional on Q11 | Owner may still choose React; nothing in the architecture depends on Svelte except component syntax. |
| ADR-003 | Cytoscape.js + app-owned layout | **Amended** by ADR-015 (layout in TS) and ADR-016 (hubs/node cap) | Cytoscape choice stands. |
| ADR-004 | `sysinfo` baseline + `windows` extras | **Superseded** by ADR-014 | Drop `sysinfo`; native baseline only. |
| ADR-005 | Process identity + confidence model | **Amended** by ADR-018, ADR-019, ADR-020 | Identity stands; command-line policy, signature policy, and parent wording refined. |
| ADR-006 | Non-admin default; elevation later | **Confirmed** | No change. |
| ADR-007 | Read-only MVP; actions separate | **Confirmed** | No change; actions remain Tier 3. |
| ADR-008 | ETW and file handles post-MVP | **Confirmed**, clarified | ETW and handles are Tier 3; Restart Manager targeted lookup considered first. |
| ADR-009 | No telemetry/accounts/network | **Amended** by ADR-017 and ADR-019 | CSP corrected (`connect-src ipc: http://ipc.localhost`); signature checks cache-only; privacy wording made precise. |
| ADR-010 | License MIT OR Apache-2.0 | **Pending owner** (Q2) | Not reviewed as a technical decision; dependency compatibility checked again (all proposed deps compatible). |
| ADR-011 | Config storage: local JSON | **Confirmed** | No change. |
| ADR-012 | Typed commands + compact tick diffs | **Amended** by ADR-017 | Tick stream uses one ordered Tauri Channel; snapshot via pull; custom-command allow-list via build manifest. |
| ADR-013 | No AI or online enrichment | **Confirmed** | No change. |

## Part B — New ADRs (all Proposed)

### ADR-014 — Remove `sysinfo`; use a native Windows baseline

- **Status:** Proposed (supersedes ADR-004)
- **Context:** `sysinfo` uses the same APIs we need (Tool Help, `GetProcessTimes`, `GetProcessMemoryInfo`, `GetModuleFileNameExW`, class 60/PEB), hides failure reasons behind `None`/empty, returns CPU values that can exceed 100% (not normalized), and its Windows status is effectively always "Run" (source/docs review). It also raises the MSRV to 1.95 and adds a second data source whose key semantics must be reconciled.
- **Decision:** Implement the baseline in `processlens-windows` with the `windows` crate: Tool Help process snapshot; `PROCESS_QUERY_LIMITED_INFORMATION` handle per PID; `GetProcessTimes`; `GetProcessMemoryInfo` EX2 (private working set as the table memory value); `QueryFullProcessImageNameW`; own CPU delta formula; centralized error mapping to `UnavailableReason`. Linux later implements `SystemInspector` from `/proc`.
- **Alternatives:** Keep `sysinfo` (less code, but error reasons and status/CPU issues remain); use `NtQuerySystemInformation` (fewer calls, but stability warning and undocumented structure fields — not needed for v0.1).
- **Consequences:** (+) one data source, full error reasons, one CPU definition, one dependency fewer. (−) ~300–500 lines of Rust + tests; must measure tick cost with per-PID handles (risk noted in `REVISED_ROADMAP.md` §8).

### ADR-015 — Roadmap geometry in TypeScript; semantic model in Rust

- **Status:** Proposed (amends ADR-003)
- **Context:** Layout is presentation logic that changes with UX; coordinates in Rust create a cross-language contract and untestable visual iteration. Classification, counts, overflow, and evidence belong in the domain and must run in cross-platform tests.
- **Decision:** `processlens-core` returns a semantic `RoadmapModel` (nodes, edges, regions, hubs, confidence, evidence, counts, checked-at, summary data) with no coordinates. `ui/lib/roadmap/layout.ts` is a pure function (model + view options → coordinates), unit-tested with Vitest; Cytoscape uses `preset` positions.
- **Alternatives:** Layout in Rust (testable on Linux, but view logic in domain); Cytoscape auto-layout (non-deterministic, moves on updates, hides meaning).
- **Consequences:** (+) simpler iteration, fewer IPC fields, deterministic tests in the right language. (−) stability tests live in TS/Vitest instead of `cargo test` (acceptable; CI runs both).

### ADR-016 — Roadmap resource hubs and visible-node caps

- **Status:** Proposed (amends ADR-003 / supersedes `PROCESS_ROADMAP_SPEC.md` §8 limits)
- **Context:** A 47-module process drawn as chips is unreadable; long lists read better in a table. Phase 0 targeted 300–500 visible nodes and 20-chip previews.
- **Decision:** Modules, Network, and Services are **hub nodes** (count + state + "checked at"). Expanding a hub shows ≤12 item chips on the canvas; full lists live in the searchable side panel. Children cap: 8 visible + "+N more". Default canvas ≤ ~18 nodes; hard practical cap ≤ ~30. File handles/activity are not map regions in v0.1 (one "not collected" line).
- **Alternatives:** All items as map nodes (noisy, slow to read); no hubs at all (loses the "dependencies on the map" idea); expandable compound boxes on canvas (partially kept as an option).
- **Consequences:** (+) readable map, less rendering risk, clear place for long lists and accessibility. (−) the map shows counts rather than every DLL; explained in the UI ("Expand for more, full list in panel").

### ADR-017 — Corrected CSP, ordered Channel IPC, command allow-list

- **Status:** Proposed (amends ADR-009 and ADR-012; fixes SPR-02)
- **Context:** Tauri IPC on Windows is a local `fetch` to `http://ipc.localhost`; the Phase 0 `connect-src 'none'` would block it. Rapid events can arrive out of order; Tauri recommends Channels for ordered streams. Custom commands are callable from app windows by default; capability files constrain core/plugin APIs.
- **Decision:** Production CSP: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost; img-src 'self' data:; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'`; no `unsafe-eval`; `dangerousDisableAssetCspModification` unset; `withGlobalTauri: false`. Tick diffs flow over one `tauri::ipc::Channel` from `subscribe_ticks`; snapshot and details are pull commands. Custom commands restricted via `tauri_build::AppManifest` allow-list; minimal core permissions; no shell/fs/http/updater plugins. `verify_signature(key)` takes a ProcessKey only (no path from frontend).
- **Alternatives:** Tauri events for ticks (ordering risk); JSON-only snapshot polling (wasteful at 1 Hz); broad `core:default` capability (bigger surface).
- **Consequences:** (+) IPC works under enforced CSP, ordered stream, small trust surface. (−) one CSP exception for inline styles (visual styles); revisit if hashing is enough. Test must prove real IPC works with the policy enforced.

### ADR-018 — Command line: best-effort, isolated, never core

- **Status:** Proposed (amends ADR-005 / extends ADR-008)
- **Context:** There is no documented, fast, supported user-mode API for another process's command line (Microsoft's own statements; WMI is the supported indirect route but slow and also PEB-based). Class 60 (`ProcessCommandLineInformation`) is undocumented but widely used (psutil, System Informer), works for same-user processes with limited-info access, and fails for elevated/protected/other-user processes. sysinfo's wrapper hides why it failed.
- **Decision:** One isolated function in `processlens-windows` calls class 60 once per selected process on demand (not in ticks), behind a compile-time feature flag. Failure maps to a specific `UnavailableReason`; the UI always has a working fallback. Tier 1 has no WMI. Tier 2 adds an explicit "Try supported method (slower)" button that queries `Win32_Process.CommandLine` for the single PID (documented, may return null/denied). PEB reading via `ReadProcessMemory` is rejected.
- **Alternatives:** Make command line a core field (rejected: violates the special requirement); WMI for all rows (too slow, still privileged-limited); PEB read (fragile, more invasive).
- **Consequences:** (+) core works with class 60 removed; honest labeling ("reported command line; process can alter it"). (−) some users will not see a command line; the UI explains why and offers the Tier 2 path later.

### ADR-019 — Signature: offline, embedded-only in v0.1, honest labels

- **Status:** Proposed (amends ADR-005 and ADR-009)
- **Context:** `WinVerifyTrust` can attempt network retrieval unless `WTD_CACHE_ONLY_URL_RETRIEVAL` is set; `WTD_CHOICE_FILE` verifies embedded signatures only, while many system files are catalog-signed; state must be closed after every verify; `WTHelper*` signer helpers are documented with a change warning; file metadata `CompanyName` is not proof of identity.
- **Decision:** Verify embedded Authenticode with `WTD_UI_NONE`, `fdwRevocationChecks = WTD_REVOKE_NONE`, `dwProvFlags |= WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`; always call `WTD_STATEACTION_CLOSE`; never retry without cache-only; extract signer via `WTHelperProvDataFromStateData` + `WTHelperGetProvSignerFromChain` (best effort). Map status codes to distinct labels: "No embedded signature found (catalog signatures not checked in v0.1)", "Untrusted certificate chain", "Signature invalid", "Could not verify offline: certificate chain not in local cache", "Signed — <signer>". Show `CompanyName` separately as "File metadata". Catalog verification via `CryptCATAdmin*` + `WTD_CHOICE_CATALOG` is Tier 2. Privacy wording: "ProcessLens makes no network requests; signature checks use cached certificates only."
- **Alternatives:** Catalog verification in v0.1 (more work, more label complexity); retry without cache-only on chain failure (would use the network — rejected); omit signatures (loses a trust fact).
- **Consequences:** (+) no accidental network, honest labels. (−) some system files show "no embedded signature"; explained in the why-panel.

### ADR-020 — "Reported parent" semantics

- **Status:** Proposed (amends ADR-005)
- **Context:** Windows lets a creator set a different parent via `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`; PIDs are reused; parents can exit before children. Phase 0 called a link "confirmed" and described the parent as the process that launched/created the child.
- **Decision:** The UI label for confirmed links is **"Reported by Windows"**. Definition: OS-reported PPID, parent live in the same snapshot, parent creation time earlier than child. The why-panel states the limit: "Windows allows a creator to set a different parent process, so this is the reported parent." Inferred reasons: parent exited, PID reused, timestamps too close. A newer process that reuses a PID is never drawn as parent. Tree and Roadmap use the same rules from `processlens-core` (single source).
- **Alternatives:** Keep "confirmed parent/creator" (overclaims; rejected); never show parents (loses the core feature).
- **Consequences:** (+) accurate and defensible; tests assert the exact rule. (−) wording is slightly longer; solved with plain sentences in the why-panel.

### ADR-021 — Tier 1 table columns and where details live

- **Status:** Proposed (amends FR-101, FR-107, UX_DESIGN §4)
- **Context:** Status is unreliable in v0.1 without additional undocumented data; a Publisher column implies a signature check per row; duplicating module/network/service tables in the Explorer details panel doubles UI work.
- **Decision:** Tier 1 Explorer columns: **Name, PID, PPID, CPU %, Memory (private working set), Start time.** Publisher/signature and user/path/command line appear in the details panel (Verify button for signature). Module/network/service tables appear only in the Roadmap side panel. Status is shown only as running/exited in details/roadmap.
- **Alternatives:** Keep Status column with "Running" for all (noise); Publisher column (slow, error-prone at startup); duplicate tabs in Explorer (double maintenance).
- **Consequences:** (+) faster, cleaner, less work. (−) some users will ask for a "Signed" column; it arrives in Tier 2 with caching.

### ADR-022 — Tier 1 scope cut and revised estimate

- **Status:** Proposed (product decision — owner approval required)
- **Context:** The Phase 0 9–13 week part-time estimate did not account for native baseline work, CSP/IPC integration, accessibility list view, signature edge cases, VM QA, packaging, and docs. Phase 0 also placed filters, export, command palette, and a publisher column/status in the MVP.
- **Decision:** Define Tier 1 as in `MVP_SCOPE_REVISION.md` §2: Explorer with six columns/search/sort/tree/pause/pin/quick details; Roadmap with origin, children, three hubs, evidence, list view, states; themes/settings/glossary; embedded signature; tests/CI/packaging. Move filters, export, palette, publisher column, catalog signatures, WMI fallback, sparklines, shared-module view to Tier 2. Estimate: **305–405 h (17–23 weeks at 18 h/week; 9–12 weeks full-time)**; Explorer alpha at 150–200 h.
- **Alternatives:** Keep Phase 0 scope and accept 24+ weeks part-time (risky for a solo project); cut further with the "lean cut" option in `MVP_SCOPE_REVISION.md` §5.5 (15–20 weeks part-time, weaker trust features).
- **Consequences:** (+) realistic, earlier usable build, protects the identity features. (−) fewer conveniences in v0.1; users who expect filters/export wait for v0.2.

### ADR-023 — Keep three crates; rename `platform` to `windows`; enforce rules

- **Status:** Proposed (refines `ARCHITECTURE.md` §4)
- **Context:** The three-layer split was questioned as possible ceremony. Evidence: core rules need cross-platform CI (Linux runners); Windows adapter integration tests should not build Tauri; the app should stay a thin command/state layer.
- **Decision:** Keep three crates (`processlens-core`, `processlens-windows`, `processlens-app`) with the dependency and forbidden-item rules in `REVISED_ARCHITECTURE.md` §3. Move the `SystemInspector` trait and MockInspector/fixtures into `core` (feature `fixtures`). App code must not call `windows` APIs directly.
- **Alternatives:** Single crate (simpler start, worse test isolation and boundary discipline); two crates merging windows+app (Windows tests pull Tauri build).
- **Consequences:** (+) clean test scopes and contributor onboarding by example. (−) two extra `Cargo.toml` files; trivial.

## Part C — Requirement deltas (Tier 1)

| Phase 0 ID | Change |
|---|---|
| FR-101 | Columns reduced to Name, PID, PPID, CPU %, Memory, Start time; Publisher/Status/Path optional in details (ADR-021) |
| FR-102 | Search covers name, PID, path; command-line search moves to Tier 2 |
| FR-103 | Filters → Tier 2 |
| FR-107 | Details panel = quick facts + Verify button + Open Roadmap; module/network/service lists live in Roadmap side panel |
| FR-110, FR-111, FR-112 | Tier 2 |
| FR-204, FR-205, FR-206 | Hub design + side-panel lists (ADR-016) |
| FR-207 | Embedded signature only; honest labels (ADR-019) |
| FR-208, FR-209 | Tier 3 |
| FR-214 | Legend is a fixed bar below the canvas, not inside the panning area |
| FR-215 | Keyboard model + List view as primary accessible view |
| FR-404 | Tier 2 |
| NFR-102 | Budgets: ≤ 200 MB typical / ≤ 300 MB with Roadmap open |
| NFR-103 | Cold start ≤ 2.5 s |
| NFR-104 | Tick IPC ≤ 25 KB typical / ≤ 64 KB p95 |
| NFR-203 | Wording: no network requests; local IPC CSP source; signature cache-only |
| New NFR-211 | Custom-command allow-list via build manifest; minimal core permissions; `withGlobalTauri:false` |
| New NFR-212 | Signature verification never uses network retrieval |
| New NFR-213 | Handle-rights contract (SPR-13) enforced by tests |

## Part D — Open questions

### Existing questions (carried over; none answered by the owner yet)

| ID | Question | Status after review |
|---|---|---|
| Q1 | Keep the name "ProcessLens"? (collision with Android project etc.) | **Still blocking Phase 1 repository creation**; recommendation: check trademarks + package namespaces, else rename |
| Q2 | License: MIT OR Apache-2.0? | Pending; dependency compatibility re-checked (fine) |
| Q3 | Are process actions in scope, and when? | Unchanged: not v0.1; needs Tier 3 ADR |
| Q4 | Manual downloads vs signed auto-update? | Unchanged: manual for v0.1; no updater |
| Q5 | Code-signing certificate? | Unchanged: budget before public v0.1.0 |
| Q6 | Elevated-mode design (v0.2+)? | Unchanged; now Tier 3 with separate ADR |
| Q7 | Minimum Windows 10 build? | Recommendation unchanged: Windows 10 22H2 + Windows 11 |
| Q8 | Architectures: x64 only? | Recommendation unchanged: x64 only for v0.1 (module enumeration limitation for 32-bit callers reinforces 64-bit) |
| Q9 | Primary launch audience? | Unchanged: developer + power user |
| Q10 | Default display of command lines and user names? | Recommendation refined: show in details/Roadmap with visible hide toggle (see Q22) |
| Q11 | Svelte 5 or React? | Pending before M1.1; both work with revised architecture; Svelte 5 keeps deps smaller |
| Q12 | Docs at root or `docs/`? | Recommendation: move Phase 0 + 0.1 packages to `docs/` at Phase 1; keep `phase0.1/` path until then |
| Q13 | Localization in v0.1? | Unchanged: English only; strings externalized |
| Q14 | Does "hide sensitive values" affect the map? | Recommendation: yes, the toggle masks everywhere in UI and (Tier 2) exports |

### New questions from Phase 0.1

| ID | Question | Recommendation | Needed by |
|---|---|---|---|
| Q15 | Approve dropping `sysinfo` and the 3-crate rules with `platform`→`windows` rename (ADR-014, ADR-023)? | Yes | Phase 1 start |
| Q16 | Approve TS layout + resource hubs + visible-node caps (ADR-015, ADR-016)? | Yes | Phase 2 start (layout can be stubbed earlier) |
| Q17 | Accept embedded-signature-only in v0.1 with catalog verification in Tier 2 (ADR-019)? | Yes, with honest label | Phase 2 start |
| Q18 | Approve Tier 1 scope cut (filters, export, palette, publisher column → Tier 2) (ADR-021, ADR-022)? | Yes | Phase 1 start |
| Q19 | Approve corrected CSP/IPC design and precise privacy wording ("no network requests; cache-only signature checks") (ADR-017, ADR-019, SECURITY_REVIEW SPR-02)? | Yes | Phase 1 start |
| Q20 | Accept 17–23 weeks part-time (305–405 h) for Tier 1, or take the lean cut (15–20 weeks)? | Accept revised estimate; keep lean cut as fallback | Phase 1 start |
| Q21 | Installer WebView2 mode: `embedBootstrapper` (~1.8 MB, may need internet only if runtime missing) vs `offlineInstaller` (~127 MB, fully offline)? | `embedBootstrapper` default + documented offline installer | Phase 1 packaging |
| Q22 | Should "Hide sensitive values" be ON or OFF at first run? | OFF with prominent toggle and first-run tip | Phase 1 |
| Q23 | Approve "Reported by Windows" wording and the parent-spoofing limit (ADR-020)? | Yes | Phase 1 (tree/detail wording) |

## Part E — Superseded statements in the Phase 0 files

The Phase 0 files stay unchanged as historical records. Implementation must follow `phase0.1/`. The detailed list is in `ARCHITECTURE_REVIEW.md` §6; the main items are:

- `SECURITY_AND_PRIVACY.md` SPR-02 `connect-src 'none'` → `connect-src ipc: http://ipc.localhost`
- `SECURITY_AND_PRIVACY.md` §1/NFR-203 absolute "zero network sockets" → precise "no network requests; cache-only signature checks"
- `ARCHITECTURE.md` §2/ADR-004 `sysinfo` → native baseline
- `ARCHITECTURE.md` §5 events stream → ordered Channel; command allow-list via manifest
- `ARCHITECTURE.md` §7 / `PROCESS_ROADMAP_SPEC.md` §8 Rust layout + 300–500 nodes → TS layout + hubs/≤30 nodes
- `PROCESS_ROADMAP_SPEC.md` §5.1 "confirmed parent/creator" → "Reported by Windows" + spoofing caveat
- `PROCESS_ROADMAP_SPEC.md` §3.7 "Unsigned" → "No embedded signature found; catalog signatures not checked in v0.1"
- `PRODUCT_REQUIREMENTS.md` FR-101/107 → six columns; details split; `UX_DESIGN.md` §4.1 columns
- `PRODUCT_REQUIREMENTS.md` FR-103/110/111/112 → Tier 2
- `ROADMAP.md` 9–13 weeks → 17–23 weeks part-time (305–405 h); Tier 1 defined in `MVP_SCOPE_REVISION.md`
- `README_DRAFT.md` mentions of `sysinfo`, Status/Publisher columns, filters, 9–13 weeks → update at Phase 1 from `PHASE0.1_FINAL_REPORT.md` and this changelog

## Part F — Owner approval record

| Item | Decision | Date | Notes |
|---|---|---|---|
| ADR-001 … ADR-013 review status (Part A) | ☐ Approved ☐ Changes requested | | |
| ADR-014 (native baseline, no sysinfo) | ☐ Approved ☐ Rejected | | |
| ADR-015 (TS layout) | ☐ Approved ☐ Rejected | | |
| ADR-016 (hubs + node caps) | ☐ Approved ☐ Rejected | | |
| ADR-017 (CSP + Channel + allow-list) | ☐ Approved ☐ Rejected | | |
| ADR-018 (command line policy) | ☐ Approved ☐ Rejected | | |
| ADR-019 (offline embedded signature) | ☐ Approved ☐ Rejected | | |
| ADR-020 (reported parent) | ☐ Approved ☐ Rejected | | |
| ADR-021 (table columns) | ☐ Approved ☐ Rejected | | |
| ADR-022 (Tier 1 + estimate) | ☐ Approved ☐ Rejected | | |
| ADR-023 (3 crates + rules) | ☐ Approved ☐ Rejected | | |
| Q1 name, Q2 license, Q11 frontend | | | |
| Q15–Q23 | | | |
| Phase 1 start | ☐ Approved ☐ Not yet | | |
