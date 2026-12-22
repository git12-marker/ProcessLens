# ProcessLens — Security and Privacy Review (Phase 0.1)

> **Purpose:** Challenge the Phase 0 security design, report defects, and restate the binding rules for the revised MVP.
> Markers: **[V]** verified fact; **[A]** assumption/assessment. Phase 0's `SECURITY_AND_PRIVACY.md` remains the historical record; the corrections below supersede it for implementation.

## 1. Privacy principles (unchanged)

No telemetry. No accounts or cloud. No hidden monitoring. Read-only by default. No unnecessary administrator rights. Local data only. No upload of process information. These five rules survive review without change.

One wording correction is needed (S2): **"ProcessLens makes no network requests"** replaces the absolute "no network sockets" claim, because Windows itself can make network calls outside the app's control (for example, root certificate updates), and Tauri's IPC uses a local `fetch` to `http://ipc.localhost`. The claim must be precise and testable.

## 2. Review findings

| ID | Finding | Severity | Status |
|---|---|---|---|
| S1 | Phase 0 CSP `connect-src 'none'` blocks Tauri IPC (`fetch` to `http://ipc.localhost`). An engineer might "fix" it by weakening the policy or disabling CSP modification. | High (availability and security regression risk) | **Corrected** — `connect-src ipc: http://ipc.localhost`; test enforced policy in Phase 1 |
| S2 | `WinVerifyTrust` can attempt network retrieval unless configured. Phase 0 required signature checks but did not specify offline flags. | High (privacy promise) | **Corrected** — mandatory flags; no network retry; wording revised |
| S3 | Tauri custom commands are callable from app windows by default; capability files alone do not enumerate them. Phase 0 implied capabilities were the full allow-list. | Medium | **Corrected** — restrict custom commands via build manifest allow-list; keep command surface typed/read-only |
| S4 | Command lines and network endpoints can contain secrets (tokens, signed URLs, internal hosts). Phase 0 offered a hide toggle as optional (S). | Medium | **Promoted** — "Hide sensitive values" is Tier 1; never log sensitive fields |
| S5 | Installer can use the internet to fetch WebView2 if missing. | Low | **Documented** — installer is separate from the app; default `embedBootstrapper` (~1.8 MB); offline installer option for air-gapped users |
| S6 | Signature verification of catalog-signed system files would be wrong if labeled "unsigned". | Medium (trust/accuracy) | **Fixed wording** — "No embedded signature found (catalog signatures not checked in v0.1)" |
| S7 | Local "Verify" button triggers file reads and certificate work; repeated clicks could cause UI stalls. | Low | **Mitigated** — background thread, LRU cache by path+size+mtime, visible "checking…" state |
| S8 | Tauri devtools / `withGlobalTauri` expand attack surface. | Low | **Mitigated** — `withGlobalTauri: false`; devtools only in debug builds (not release); import `@tauri-apps/api` |
| S9 | npm/supply chain: frontend builds pull dev dependencies with install scripts. | Medium | **Mitigated** — lockfile, `npm ci`, review new deps, `cargo deny`/`cargo audit` in CI; no postinstall scripts relied on |
| S10 | Privilege escalation via a compromised frontend or forged IPC input (PID, path, options). | Medium | **Mitigated** — no elevation/actions; typed/validated inputs; no shell/fs/http plugins; no arbitrary path input in Tier 1 |
| S11 | "No network" verification must be a test, not a promise. | Medium | **Added test** — outbound-block test + Resource Monitor/netstat check in release QA |
| S12 | Screenshots/shared exports leak command lines or user names. | Medium | **Mitigated** — hide toggle; warning text; exports are Tier 2 and always user-initiated |

## 3. Detailed review

### 3.1 Administrator privilege requirements

**Verified:** Everything in Tier 1 works with a standard user token for the user's own processes. Protected processes, higher-integrity processes, and other users' processes deny specific data (command line, modules, path, signature of unreadable files), and the app shows `Unavailable` reasons. No Tier 1 feature needs admin. [V: Microsoft access rights docs and API pages; A: exact coverage rates per Windows build — measure in Phase 1/2]

**Tier 1 handle-rights contract:**
- `PROCESS_QUERY_LIMITED_INFORMATION` only: baseline (times, memory, path), command line (class 60), elevation/user query.
- `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` only on the user-selected process when reading modules; closed immediately after; failure mapped cleanly. (The exact minimal rights for `EnumProcessModulesEx` on all builds is an open question; use the documented pair.)
- Never requested: `PROCESS_TERMINATE`, `PROCESS_VM_WRITE`, `PROCESS_VM_OPERATION`, `PROCESS_CREATE_THREAD`, `PROCESS_CREATE_PROCESS`, `PROCESS_DUP_HANDLE`, `PROCESS_SET_INFORMATION`, `PROCESS_SUSPEND_RESUME`, `PROCESS_SET_QUOTA`; never `SeDebugPrivilege`; no token changes.
- **Test requirement:** static review + integration test that instrumented wrapper logs every requested access mask, asserting only the two allowed sets appear.

### 3.2 Access-denied handling (security view)

- Access denial is normal, not an error to work around. Never retry with a wider access mask or elevation prompt.
- The UI explains the boundary in plain words and states when a boundary is Windows policy (protected process) versus permission (elevated/other user).
- The app must not reveal the existence of protected data beyond what Windows already exposes (PID/name); it never guesses command lines or modules.
- Error mapping must not leak raw NTSTATUS/HRESULT strings to the main UI; show a plain sentence and keep the code in the why-panel.

### 3.3 Process information exposure

- All process data stays in memory. No temporary files, no crash-reporter dumps of process data, no clipboard writes without a user gesture (Tier 2 copy feature).
- Logs: off by default. Opt-in diagnostic log is local, rotated, and excludes command lines, user names, and full paths (or replaces them with `<redacted>`). The redaction helper is unit-tested.
- The hide toggle ("Hide sensitive values") masks command line, user name, and executable path in the details/Roadmap UI. It does not collect or delete anything; it is a display preference.
- Export (Tier 2): user-chosen path via native dialog only; the dialog warns that process data can contain secrets; hide toggle applies to exports unless the user unchecks it.

### 3.4 Command-line argument sensitivity

- Command lines are shown only for the selected process or the Roadmap focus/ancestors, never in the table by default, never in logs, and only after the user opens details/Roadmap. [A: this differs from Phase 0's table "search includes command line"; moved to Tier 2 and gated by the hide setting.]
- The why-panel notes: "Command line is process-provided data and can be changed by the process."
- The hide toggle is in the status bar/details header so a user can mask values before sharing the screen.

### 3.5 Local data storage

- Settings only: theme, interval, ancestor depth, hide-sensitive-values, log toggle. JSON in the OS user config directory provided by Tauri.
- No history, no snapshot cache on disk, no databases. In-memory caches are bounded (signature LRU, module cache per focus) and discarded on exit.
- No auto-start, no service, no driver, no scheduled task, no Start-menu/background helper. Confirm with Process Monitor and autoruns in QA.

### 3.6 Unexpected network activity

Controls:
1. No HTTP client crate in Rust; no `fetch`/`XMLHttpRequest` to remote origins in frontend; CSP `connect-src ipc: http://ipc.localhost` only. [V: Tauri CSP guide]
2. No Tauri HTTP/shell/fs plugins; updater plugin absent from v0.1. [V: Tauri v2 updater is opt-in]
3. Signature verification: `WTD_CACHE_ONLY_URL_RETRIEVAL` (0x1000), `WTD_REVOCATION_CHECK_NONE` (0x10), `fdwRevocationChecks = WTD_REVOKE_NONE`, `WTD_UI_NONE`; no retry without cache-only. [V: Microsoft `WINTRUST_DATA`]
4. `withGlobalTauri: false`; remote content never loaded (no external URLs, fonts, or images in the UI). [V for the setting; A for our UI design]
5. Release build without updater config and without remote dev servers; verified by inspecting `tauri.conf.json` and the built capability files. [A]
6. QA test: block all outbound traffic for the ProcessLens process tree in Windows Firewall (or use a packet monitor), run a 10-minute session covering Explorer, Roadmap, signature verification, and exit. Expect zero outbound connection attempts. Repeat offline (no network adapter).
7. Residual risk: the WebView2 runtime and Windows itself may perform OS-level checks (root certificates, Edge updates, telemetry settings of the OS) outside app control. This is stated in the privacy statement; it is not caused by ProcessLens code.

**Do not claim** "zero packets on the machine". Claim: "ProcessLens code makes no network requests; signature checks are cache-only; no telemetry."

### 3.7 Dependency supply chain

- Keep dependencies few. Rust: `tauri`, `windows`, `serde`, `serde_json`, `time`/`chrono`, `thiserror`. (No `sysinfo` after ADR-014.) Frontend: `svelte`, `vite`, `typescript`, `cytoscape`; dev: `vitest`, `@testing-library/svelte` if needed.
- Commit lockfiles (`Cargo.lock`, `package-lock.json`). CI: `cargo deny check` (licenses/advisories/bans/sources), `cargo audit`, `npm audit --omit=dev` and a full audit as a warning, `npm ci`, `tsc --noEmit`, `eslint`.
- New dependency rule: one PR/ADR note explaining why the standard library or an existing dependency is insufficient; check license, maintenance, and install scripts. No transitive `postinstall` reliance; prefer packages that ship no scripts.
- Pin Tauri and Cytoscape to minor lines at Phase 1 start; update deliberately.
- Release artifacts built from a tag in CI; if a code-signing certificate is bought (Q5), sign the installer and binaries and document verification steps for users.

### 3.8 Privilege escalation (attack surface review)

| Attack path | Reachable in v0.1? | Reason / control |
|---|---|---|
| Frontend XSS → run arbitrary command | No arbitrary command exists | Untrusted strings rendered as text only; strict CSP; no `innerHTML` sinks; no shell/fs/http plugins; command allow-list via build manifest; typed inputs |
| Forged IPC arguments → read arbitrary file | Only the verify button takes a path, and it takes no path from the frontend | `verify_signature(key)` uses the executable path of a known process key, resolved in Rust; frontend cannot supply a path (Tier 2 export uses a native save dialog and returns a path chosen by the user) |
| Malicious process name tricks the UI into executing code | No | Rendered as text; tested with HTML-like names |
| Local unprivileged user triggers an elevated component | No elevated component exists | No helper, no UAC prompt, no admin manifest |
| App process is used as a confused deputy by another local process | Low [A] | No named pipes/IPC servers exposed to other processes; Tauri IPC is inside the app's own WebView2 |
| Frontend compromise escalates via Tauri APIs | Limited by capability set | Only needed core permissions; custom commands read-only; no path or process-control inputs |
| Debug/devtools in release | No | Devtools disabled in release build config [A: verify in built app] |
| Update channel | Not present | No updater in v0.1 (Q4) |

Residual risk: a local administrator can already read everything ProcessLens can; kernel malware is out of scope.

### 3.9 Threat model changes since Phase 0

| Threat (Phase 0) | Change |
|---|---|
| T1 Data exfiltration | Controls strengthened: CSP IPC source, cache-only signature flags, no HTTP plugin, outbound test. Wording made precise. |
| T2 Untrusted data as code | Added custom-command allow-list and "no path from frontend" rule; CSP test enforced. |
| T3 Frontend compromise → backend abuse | Commands reduced (no path input, no export in v0.1); manifest restriction. |
| T4 Privilege abuse | Unchanged: no admin, no actions; new handle-mask test. |
| T5 Dangerous actions | Unchanged: none in v0.1. |
| T6 Local attacker | Hide toggle added; config only; logs off. |
| T7 Update compromise | No updater in v0.1. |
| T8 Supply chain | Explicit dependency list and CI checks. |
| T9 Log leakage | Redaction helper tested; logs off by default. |
| T10 Screenshot leakage | Hide toggle promoted to Tier 1 with visible placement. |
| T11 DoS by app itself | Same budgets; network detail not refreshed every tick. |
| T12 PID races | Snapshot-consistent checks; endpoint list time-stamped; PID reuse never shown as live parent. |
| **T13 (new)** Accidental network during signature verification | Offline flags; no retry; outbound test includes "Verify signature". |
| **T14 (new)** Installer network for WebView2 | Documented; `embedBootstrapper` default; offline installer option documented. |

## 4. Binding security requirements (revised)

| ID | Requirement | Verification |
|---|---|---|
| SPR-01 | Allow only the listed read-only Tauri commands. Restrict custom commands via build manifest allow-list; grant minimal core permissions; no shell/fs/http/updater plugins. | Capability + manifest review; test unknown command fails |
| SPR-02 | CSP: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost; img-src 'self' data:; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'`. No `unsafe-eval`. `dangerousDisableAssetCspModification` not set. | Config review; enforced-policy test that real IPC and Roadmap work; no console CSP errors |
| SPR-03 | No HTML sinks for OS-derived strings; test payloads in names, paths, command lines, signer names. | Lint + tests |
| SPR-04 | Typed, validated IPC inputs; no path arguments from the frontend in Tier 1; `verify_signature` takes only a ProcessKey. | App-crate tests |
| SPR-05 | No process data in temp files/logs/crash reports. | Review; file-activity check in QA |
| SPR-06 | Logs off by default; opt-in local log redacts sensitive fields. | Unit tests for redaction |
| SPR-07 | No auto-start, service, driver, scheduled task, or background thread after window close. | QA with Process Monitor/Autoruns |
| SPR-08 | Tier 2 export only via native dialog; warning text; hide toggle applies. | Manual test |
| SPR-09 | Release builds from tagged source; code signing if Q5 approved; release checklist. | Release checklist |
| SPR-10 | No updater in v0.1. | Config/build review |
| SPR-11 | Dependency policy: permissive licenses, lockfiles committed, `cargo deny`/`cargo audit`/`npm audit`, review new deps. | CI |
| SPR-12 | Signatures verified with cache-only, no-revocation flags, always `WTD_STATEACTION_CLOSE`, no network retry. | Code review + outbound test |
| SPR-13 | Handle-rights contract (§3.1) enforced and tested. | Wrapper log test + review |
| SPR-14 | Outbound-block QA test passes for Explorer, Roadmap, Verify, exit. | Release QA record |

## 5. Privacy review checklist for new features (unchanged, plus one line)

1. New data categories read? → add to data inventory.
2. Persisted? Where, how long, how cleared?
3. Network request? Default must be no; owner approval required.
4. New rights/elevation? New ADR + tests.
5. New IPC command/frontend dependency? Update allow-list/capabilities; review inputs.
6. New rendering sink for untrusted strings?
7. Background behavior after window close?
8. **Does it change network behavior of a Windows API (e.g., trust provider, WMI, catalog lookup)? Check its flags.** (New, from S2.)

## 6. Security decisions for the owner

| Ref | Question | Recommendation |
|---|---|---|
| Q19 | Privacy claim wording: replace "zero network connections" with "ProcessLens makes no network requests; signature checks are cache-only; no telemetry"? | Adopt the precise wording |
| Q2 | License (MIT OR Apache-2.0) and SECURITY.md disclosure process | Approve with Phase 1 |
| Q5 | Code-signing certificate | Budget before public v0.1.0 release |
| Q4 | No updater in v0.1 | Confirm |
| Q6 | Elevation design only in Tier 3 with its own ADR | Confirm |
| Q21 | Installer WebView2 mode: `embedBootstrapper` (small, needs internet only if runtime missing) vs `offlineInstaller` (~127 MB, fully offline) | `embedBootstrapper` default; document the offline installer for restricted networks |
| Q22 | Should "Hide sensitive values" be ON by default? | Recommend OFF by default (the tool exists to inspect), but prominent toggle and a first-run tip; owner decides |

## 7. Sources

- Tauri CSP: https://v2.tauri.app/security/csp/ ; capabilities: https://v2.tauri.app/security/capabilities/ ; custom command restriction: https://docs.rs/tauri-build/latest/tauri_build/struct.AppManifest.html
- Tauri IPC (`ipc.localhost`): https://v2.tauri.app/develop/calling-rust/ ; benchmark PR: https://github.com/tauri-apps/tauri/pull/16786
- Tauri updater (opt-in, signed): https://v2.tauri.app/plugin/updater/
- `WINTRUST_DATA` offline flags and state close: https://learn.microsoft.com/en-us/windows/win32/api/wintrust/ns-wintrust-wintrust_data
- PE signature example: https://learn.microsoft.com/en-us/windows/win32/seccrypto/example-c-program--verifying-the-signature-of-a-pe-file
- Process access rights: https://learn.microsoft.com/en-us/windows/win32/procthread/process-security-and-access-rights
- `EnumProcessModulesEx`: https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-enumprocessmodulesex
- Windows root certificate auto-update (OS behavior): https://learn.microsoft.com/en-us/troubleshoot/windows-server/certificates-and-public-key-infrastructure-pki/crypt32-event-8
- WebView2 distribution: https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution ; Tauri Windows installer: https://v2.tauri.app/distribute/windows-installer/
