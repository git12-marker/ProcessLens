# ProcessLens — Phase 0.1 Final Report

> **What this is:** The completion report for the Phase 0.1 architecture review and MVP refinement.
> **State:** Documentation only. No application source code, no dependencies, no placeholder implementations. Phase 0 documents are preserved unchanged as historical records. All new and changed decisions are **proposed** and wait for the project owner.

## 1. Executive summary

The review asked one question: can ProcessLens realistically be built as designed? The answer is **yes, with five corrections and a smaller first release.**

The core of Phase 0 holds: Rust with Tauri 2, a web frontend with Cytoscape.js, a three-layer split, the three-state confidence model with evidence, read-only non-admin operation, and no telemetry or accounts. But independent checking found real defects and overclaims that would have cost time or damaged trust:

1. The Phase 0 CSP (`connect-src 'none'`) would have broken Tauri's own IPC.
2. `WinVerifyTrust` can use the network unless explicitly configured for cache-only operation, which conflicted with the "no network" promise.
3. `sysinfo` used the same Windows APIs we needed anyway, hid failure reasons, returned non-normalized CPU values, and gave an unreliable status field. It is removed.
4. "Confirmed parent" overclaimed: Windows lets a creator choose a different parent process, so the honest label is "Reported by Windows".
5. The map design (Rust layout, up to 500 visible nodes) was both heavier to build and harder to read than needed. Geometry moves to TypeScript, and long lists move to a side panel behind count hubs.

The first release (Tier 1) is now about **305–405 hours (17–23 weeks part-time, or 9–12 weeks full-time)** — a realistic estimate replacing the earlier 9–13 weeks part-time. Filters, export, command palette, catalog signatures, and the Publisher table column move to Tier 2. The first usable build (Explorer alpha) arrives after about 150–200 hours.

## 2. Most significant architectural corrections

| # | Correction | New ADR | Why it matters |
|---|---|---|---|
| 1 | Drop `sysinfo`; native Windows baseline (Tool Help + `GetProcessTimes` + `GetProcessMemoryInfo` + `QueryFullProcessImageNameW`) | ADR-014 | One data source, real failure reasons, one CPU definition, correct memory metric |
| 2 | Layout moves to a pure TypeScript module; Rust returns a semantic roadmap model | ADR-015 | Correct separation; visual iteration without cross-language contracts |
| 3 | Modules/Network/Services become count hubs with side-panel lists; visible-node cap ~18 (≤ ~30 expanded) | ADR-016 | The map stays readable and buildable; long lists get tables |
| 4 | CSP corrected (`connect-src ipc: http://ipc.localhost`); one ordered Tauri Channel for tick diffs; custom-command allow-list in the build manifest; `verify_signature` takes no path | ADR-017 | Fixes a functional bug and tightens the trust surface |
| 5 | Command line is best-effort and isolated (undocumented class 60), never core; WMI fallback in Tier 2; PEB read rejected | ADR-018 | Meets the special requirement: no undocumented API is critical |
| 6 | Signature: cache-only + no-revocation flags, state close, embedded only in v0.1, honest labels; catalogs Tier 2 | ADR-019 | Removes accidental network and misleading "unsigned" labels |
| 7 | "Reported by Windows" replaces "confirmed parent/creator"; spoofing and PID-reuse limits stated | ADR-020 | Stops the product from claiming proof it cannot have |
| 8 | Explorer table: six columns; Status removed, Publisher moved to details; module/network/service tables only in Roadmap panel | ADR-021 | Less noise, less work, no duplicate views |
| 9 | Tier 1 cut + revised estimate | ADR-022 | Realistic solo-developer plan; earlier usable build |
| 10 | Keep three crates, rename `platform`→`windows`, enforce dependency rules | ADR-023 | Clear test scopes; justified boundaries |

**What is still unproven (must be measured in Phase 1/2):** Tauri IPC/WebView2 behavior at 1,000 rows (design is sound on paper; the 2.2–2.6 ms per-call fixed cost and 64 KiB threshold come from a Tauri benchmark PR); per-PID handle cost at 1 Hz; exact class 60 and module access-denied rates on target Windows builds; SCM enumeration as a standard user on default images; how often catalog-only executables appear among running processes; actual idle CPU/memory numbers.

## 3. Windows API findings (details in `WINDOWS_API_VALIDATION.md`)

| API | Finding | Decision |
|---|---|---|
| Tool Help snapshot | Gives PID/PPID/name/threads only; documented and reliable; no per-process handle needed | Baseline enumeration |
| `GetProcessTimes`, `GetProcessMemoryInfo` (EX2), `QueryFullProcessImageNameW` | Documented; `PROCESS_QUERY_LIMITED_INFORMATION` is enough; EX2 gives private working set and commit | Baseline; one handle per PID per tick; compute CPU ourselves |
| `NtQueryInformationProcess` class 60 | **Not documented** on Microsoft Learn; works on Windows 8.1+ with limited-info access for same-user processes; used by psutil/System Informer | Isolated, feature-flagged, on-demand, best effort; failure is a normal "Unavailable" state |
| Command-line alternatives | Microsoft states Win32 has no supported direct API; WMI `Win32_Process.CommandLine` is documented but slow and PEB-based; PEB read via `ReadProcessMemory` fragile; ETW/4688 need elevation/capture | WMI as Tier 2 explicit button; PEB read rejected; honest limitation documented |
| `EnumProcessModulesEx` | Documented; sample rights `QUERY_INFORMATION|VM_READ`; can fail on changing/corrupted lists; 64-bit caller can list 32- and 64-bit modules; suspended process has none | Primary; Tool Help module snapshot as fallback; on demand only |
| IP Helper TCP/UDP owner-PID tables | Documented; no blanket admin requirement; IPv4/IPv6 separate; UDP has no remote/state; `GetOwnerModuleFromTcpEntry` returns empty for non-admins on system-folder apps | Use tables; skip module attribution in v0.1 |
| SCM (`EnumServicesStatusEx`) | Needs `SC_MANAGER_ENUMERATE_SERVICE`; RPC to services.exe can be slow; shared hosts map many services to one PID | On demand, cached; standard-user success must be tested |
| `WinVerifyTrust` (+ `WTHelper*`) | Can use network unless `WTD_CACHE_ONLY_URL_RETRIEVAL`; verify state must be closed; `WTD_CHOICE_FILE` = embedded only; catalog needs `CryptCATAdmin*` + `WTD_CHOICE_CATALOG`; `CryptQueryObject` deprecated | Offline flags; always close; embedded only in v0.1; CompanyName shown separately as metadata |
| ETW `Microsoft-Windows-Kernel-Process` | GUID and provider documented; tasks 1/2/5/6 (ProcessStart/Stop, ImageLoad/Unload) from manifest; real-time session needs admin or Performance Log Users; not retrospective | Tier 3, opt-in elevated only |
| `TerminateProcess` | Requires `PROCESS_TERMINATE`; state-changing | Not in v0.1; handle-mask test forbids the right |
| Restart Manager | Documented targeted "who uses this file" query | Tier 3 |

## 4. Revised Process Roadmap design (details in `PROCESS_ROADMAP_REFINEMENT.md`)

- **Shape:** origin column (ancestors + launch facts) → focus → dependencies (children band, then Modules / Network / Services hubs). Side panel holds selected-node facts, evidence, and full lists; accessible List view mirrors everything.
- **Scale:** ≤ ~18 visible nodes by default, ≤ ~30 with an expanded hub, ≤8 children (+N more), ≤12 items per expanded hub. Full lists (1,234 modules, 300 endpoints, 250 children) live in virtualized side-panel tables.
- **Feasibility by relationship:** reported parent/ancestors, children, modules, endpoints, services, and embedded signatures are established with direct evidence; command line is best effort; file handles and activity are not in v0.1; no retrospective history.
- **Rules:** single-snapshot parent checks; PID reuse never shown as live parent; "Reported by Windows" label with spoofing caveat; "None observed (checked time)" is distinct from "Not visible — reason"; exited processes stay as pinned/historical snapshots; live updates never move existing nodes.
- **Interaction (the investigation part):** recenter on any process node + Back + breadcrumb; pan/zoom/fit; expand hubs, "+N more" children; node search with reveal from collapsed hubs; relation filters; "Why is this here?" evidence panel on every node/edge; refresh-details; pin; keyboard model; one-click List view. A generated plain-language summary sentence sits at the top of the map.

## 5. Revised MVP scope (details in `MVP_SCOPE_REVISION.md`)

**Tier 1 (v0.1.0):**
- Explorer: live virtualized table with Name, PID, PPID, CPU %, Memory (private working set), Start time; search; sort; tree mode with orphan group; pause/interval (0.5/1/2/5 s/manual); pinned exit state; quick details (path, command line best effort, user, elevation, reported parent + why, Verify button) + Open Roadmap.
- Roadmap: focus card, origin chain, children, three hubs with side-panel lists, confidence/evidence on every item, summary sentence, interactions above, live/paused/historical/empty/error states, List view, keyboard model.
- Cross-cutting: dark/light/system themes, settings, hide-sensitive-values toggle, minimal glossary, NSIS installer (x64), tests/CI, docs, privacy statement.
- Hard limits unchanged: read-only, no admin, no telemetry, no accounts, no network requests, no actions.

**Tier 2 (v0.2, ~120–180 h):** filters menu, export JSON/CSV, command palette, Publisher column + background signature cache, catalog signature verification, WMI command-line fallback button, activity sparkline, column chooser/copy, shared-module view, clear local data, command-line search, suspended state only if a documented method is validated.

**Tier 3 (separate approvals):** opt-in elevated mode, ETW live activity, file-lock lookup (Restart Manager), process actions (off by default), system-wide handle table (not scheduled), session timeline, signed auto-update, Linux backend.

**Explicit non-goals unchanged:** remote monitoring, cloud/accounts, kernel driver, memory editing, malware verdicts, replacing Task Manager/System Informer, tracking user behavior.

## 6. Revised time estimate (details in `MVP_SCOPE_REVISION.md` §5, `REVISED_ROADMAP.md`)

| Item | Estimate |
|---|---|
| Phase 1 — Foundation + Explorer alpha | 150–200 h (~172 h) → 8–11 weeks part-time |
| Phase 2 — Roadmap MVP | 155–205 h (~180 h) → 9–12 weeks part-time |
| **Tier 1 total (v0.1.0)** | **305–405 h (~350 h) → 17–23 weeks part-time; 9–12 weeks full-time** |
| Phase 0 estimate for comparison | 9–13 weeks part-time, unquantified |
| Tier 2 (v0.2) | 120–180 h → 7–10 weeks part-time |
| Lean cut option | 300–360 h → 15–20 weeks part-time (moves services hub, signature, relation filters, map search, hide toggle to Tier 2) |

Assumptions: solo developer at ~18 h/week part-time (or ~35 h/week full-time), knows Rust/TS, no separate designer, no signing/store work, includes tests/CI/docs/packaging, excludes owner review and legal work, ±20% range. Estimates are not schedule promises.

## 7. Decisions requiring owner approval (full list in `DECISION_CHANGELOG.md`)

**New/changed ADRs:** ADR-014 (native baseline, drop sysinfo), ADR-015 (TS layout), ADR-016 (hubs + node caps), ADR-017 (CSP + Channel + command allow-list), ADR-018 (command-line policy), ADR-019 (offline embedded signature), ADR-020 (reported parent wording), ADR-021 (table columns), ADR-022 (Tier 1 scope + estimate), ADR-023 (three crates + rules). ADR-003, 004, 005, 009, 012 are amended or superseded as shown in the changelog; the rest are confirmed by review and still await formal owner approval.

**Questions to answer before Phase 1 starts:** Q1 (name; blocking repository creation), Q2 (license), Q7 (Windows 10 22H2 minimum), Q8 (x64 only), Q11 (Svelte 5 vs React), Q15–Q20 and Q23 (new ADR/scope/privacy/estimate approvals).

**Before release:** Q3 (actions ever?), Q4 (no updater), Q5 (code-signing certificate), Q21 (installer WebView2 mode), Q22 (hide-sensitive-values default), Q9/Q12/Q13/Q14.

## 8. Remaining technical risks (ranked)

| # | Risk | Phase | Mitigation | Status |
|---|---|---|---|---|
| 1 | Scope creep toward Process Explorer/System Informer | all | Tier gate rule; ADR per addition; owner approval | Open — main project risk |
| 2 | Solo-developer schedule overrun (API edge cases, accessibility) | 1–2 | Phase 1 ends usable; M2.0 spike; lean cut ready; ±20% range stated | Open |
| 3 | Tick cost with per-PID handles for 1,000 processes at 1 Hz | 1 | Measure in M1.3; cache path/start time; reduce per-tick fields if needed | Unmeasured [A] |
| 4 | Class 60 command-line behavior changes or denies more than expected | 2+ | Isolated, feature-flagged, on-demand; WMI button in Tier 2; UI works without it | Mitigated by design |
| 5 | Signature edge cases (cold cache, catalog-only files, helper API warnings) | 2 | Offline flags + honest labels; signer best effort; catalog in Tier 2; M2.0 spike | Partially unmeasured |
| 6 | Tauri/WebView2 friction (enforced CSP, Channel, installer, memory) | 1 | M1.1 spike runs before UI; budgets measured; fallback to native shell is a major ADR not assumed | Open until M1.1 |
| 7 | Canvas usability/readability for ordinary users | 2 | Hubs/caps/summary sentence; usability check at M2.3; List view | Design risk |
| 8 | Accessibility of the map and list view underestimated | 2 | Same model drives both; automated checks; Narrator pass each release | Open |
| 9 | Name collision/trademark | 0.1 | Q1 before repository/packages | Open — blocking |
| 10 | Privacy claim still criticized despite controls | release | Precise wording; cache-only flags; outbound-block test; document OS/WebView2 residual behavior | Mitigated by controls + wording |
| 11 | Supply-chain risk in npm/crates | all | Small dependency set; lockfiles; cargo deny/audit; review new deps | Managed |
| 12 | SmartScreen warnings without code signing | release | Q5 budget decision; document unsigned dev builds | Open |

## 9. Implementation readiness assessment

**Ready to start Phase 1 after owner approval — conditionally.** The architecture is now internally consistent, the riskiest Windows calls are validated or isolated, the Roadmap has a concrete and buildable design, and the MVP is sized for one developer. Conditions before writing code:

1. Owner approves ADR-014…ADR-023 and answers Q1, Q2, Q11, Q15–Q20, Q23 (Phase 1 blockers).
2. Phase 1 begins with the workspace/CSP/Channel/installer spike (M1.1) and the native baseline measurement (M1.3), because those two resolve the biggest unmeasured assumptions.
3. The first Roadmap UI work starts only after the API spike (M2.0) confirms signature flags and access behavior on the target Windows builds.

No Phase 1 work has been started. The next action belongs to the project owner: review this package, record decisions in `DECISION_CHANGELOG.md` Part F, and approve or hold Phase 1.

## 10. Deliverables index (`phase0.1/`)

| File | Content |
|---|---|
| `ARCHITECTURE_REVIEW.md` | Evidence-based review of Phase 0; 10 findings; what survives; superseded statements |
| `WINDOWS_API_VALIDATION.md` | Per-API validation (provides, permissions, reliability, docs, compatibility, performance, failures); command-line alternatives; undocumented-API independence; sources |
| `PROCESS_ROADMAP_REFINEMENT.md` | Feasibility by relationship; revised map design; normative parent/child/PID-reuse rules; interactions; concrete MVP plan; acceptance criteria |
| `MVP_SCOPE_REVISION.md` | Tier 1/2/3 split; requirement mapping; performance budgets; hours-based estimate; assumptions; lean cut; definition of done |
| `SECURITY_REVIEW.md` | 12 findings (CSP bug, WinVerifyTrust network, command allow-list, privacy wording, etc.); updated threat model; binding SPR rules; owner security questions |
| `UX_REVIEW.md` | Usability findings; revised Explorer/Roadmap wireframes; plain-language evidence wording; error/empty copy; keyboard/accessibility review |
| `REVISED_ARCHITECTURE.md` | Revised stack, crates, domain model, trait, sampler/IPC, CSP, roadmap pipeline, Windows layer specifics, failure handling, Linux path |
| `REVISED_ROADMAP.md` | Revised phases and milestones with exit criteria, estimates, dependencies, risks, plan comparison, first-week steps |
| `DECISION_CHANGELOG.md` | Status of old ADRs, new ADRs 014–023, requirement deltas, questions Q1–Q23, superseded statements, approval record |
| `PHASE0.1_FINAL_REPORT.md` | This report |

**Preserved:** all 11 Phase 0 files at the workspace root, unchanged. **Not added:** source code, dependency manifests, placeholders, CI files.

## 11. Review method and limitations

- **Sources:** Microsoft Learn API pages, Microsoft samples and manifest data, Tauri official docs and a Tauri performance PR, sysinfo source/docs, Cytoscape.js docs/performance guide/accessibility discussion, Microsoft Old New Thing posts. Links are listed at the end of each review file.
- **Verification rule:** [V] = checked against a primary source; [A] = assumption/estimate needing a prototype. No API capability was invented; where Microsoft's docs are silent (for example, whether `PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ` always works for `EnumProcessModulesEx`), the document says so and schedules a test.
- **Limits:** no code was written and no benchmark was run in Phase 0.1 (by rule), so performance figures, access-denied rates, and catalog-only file frequency are estimates. They are the explicit first measurements of Phase 1/2.
- **Independence:** the review challenges Phase 0 decisions with evidence and changes them where the evidence requires; it does not approve them for the owner.

## 12. Completion checklist

- [x] Five review areas covered (architecture, Windows API reliability, Roadmap feasibility, MVP scope/complexity, maintainability/contributor access)
- [x] Previous decisions challenged and corrections recorded (10 new ADRs, 6 amended/superseded)
- [x] Technical claims verified or marked as assumptions; sources cited in each document
- [x] Undocumented APIs are not core dependencies (class 60 isolated; no handle table; ETW out)
- [x] Roadmap feasibility and concrete MVP design documented
- [x] Revised MVP tiers and honest estimate with assumptions
- [x] Security/privacy defects corrected and new binding rules listed
- [x] UX review with plain-language improvements, no scope growth beyond one small summary sentence
- [x] Phase 0 documents preserved; no silent overwrites
- [x] No application code, dependencies, or placeholders added
- [x] Open questions and owner approval record present
- [ ] Owner approval and Phase 1 go/no-go (owner action)
