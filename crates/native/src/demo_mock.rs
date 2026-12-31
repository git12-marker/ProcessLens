//! Rich headless demo `SystemInspector` reproducing `ui/src/lib/mockData.ts` scenarios.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use processlens_core::{
    AccessStatus, Capabilities, ElevationLevel, EndpointList, Field, FileMetadata, ModuleEntry,
    ModuleList, NetProtocol, NetworkEndpoint, ProcessKey, ProcessRecord, QuickDetail, ServiceEntry,
    ServiceList, SignatureInfo, SignatureStatus, SystemInspector, TimestampMs, UnavailableReason,
    build_pid_index, classify_parent_link,
};

const MIN_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MIN_MS;
const TRANSIENT_WORKER_PID: u32 = 15_200;

struct DemoState {
    seq: u64,
    base_now_ms: TimestampMs,
    rows: Vec<ProcessRecord>,
    signature_cache: HashMap<ProcessKey, Field<SignatureInfo>>,
}

/// In-memory demo inspector with deterministic CPU/memory jitter, transient exits,
/// `Code.exe` child overflow (11 children), PID reuse, 4-service `svchost.exe`,
/// protected `MsMpEng.exe`, and all signature verification states.
pub struct DemoMockInspector {
    state: Mutex<DemoState>,
}

impl Default for DemoMockInspector {
    fn default() -> Self {
        Self::new()
    }
}

impl DemoMockInspector {
    /// Creates a demo inspector anchored to the current wall-clock time.
    pub fn new() -> Self {
        Self::with_now_ms(now_unix_ms())
    }

    /// Creates a deterministic demo inspector anchored to `now_ms`.
    pub fn with_now_ms(now_ms: TimestampMs) -> Self {
        Self {
            state: Mutex::new(DemoState {
                seq: 0,
                base_now_ms: now_ms,
                rows: build_base_rows(now_ms),
                signature_cache: HashMap::new(),
            }),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, DemoState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn now_unix_ms() -> TimestampMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn mb_bytes(mb: f64) -> u64 {
    (mb * 1024.0 * 1024.0).round() as u64
}

struct RowSpec<'a> {
    pid: u32,
    creation_time_ms: TimestampMs,
    ppid: u32,
    name: &'a str,
    image_path: Field<String>,
    private_bytes: u64,
    working_set_bytes: u64,
    cpu_percent: f32,
    access: AccessStatus,
    identity_verified: bool,
    thread_count: u32,
}

fn row(spec: RowSpec<'_>) -> ProcessRecord {
    ProcessRecord {
        key: ProcessKey {
            pid: spec.pid,
            creation_time_ms: Some(spec.creation_time_ms),
        },
        ppid: spec.ppid,
        name: spec.name.to_string(),
        image_path: spec.image_path,
        private_working_set_bytes: Field::Available(spec.private_bytes),
        working_set_bytes: Field::Available(spec.working_set_bytes),
        cpu_percent: Field::Available(spec.cpu_percent),
        access: spec.access,
        identity_verified: spec.identity_verified,
        thread_count: spec.thread_count,
    }
}

fn build_base_rows(now: TimestampMs) -> Vec<ProcessRecord> {
    let mut rows = vec![
        row(RowSpec {
            pid: 4,
            creation_time_ms: now - 6 * HOUR_MS,
            ppid: 0,
            name: "System",
            image_path: Field::Unavailable(UnavailableReason::ProtectedProcess),
            private_bytes: 180 * 1024,
            working_set_bytes: 184 * 1024,
            cpu_percent: 0.3,
            access: AccessStatus::AccessDenied,
            identity_verified: false,
            thread_count: 184,
        }),
        row(RowSpec {
            pid: 708,
            creation_time_ms: now - 6 * HOUR_MS + 2_000,
            ppid: 4,
            name: "wininit.exe",
            image_path: Field::Unavailable(UnavailableReason::AccessDenied),
            private_bytes: mb_bytes(4.2),
            working_set_bytes: mb_bytes(8.4),
            cpu_percent: 0.0,
            access: AccessStatus::AccessDenied,
            identity_verified: true,
            thread_count: 3,
        }),
        row(RowSpec {
            pid: 824,
            creation_time_ms: now - 6 * HOUR_MS + 3_500,
            ppid: 708,
            name: "services.exe",
            image_path: Field::Unavailable(UnavailableReason::AccessDenied),
            private_bytes: mb_bytes(11.4),
            working_set_bytes: mb_bytes(19.2),
            cpu_percent: 0.1,
            access: AccessStatus::AccessDenied,
            identity_verified: true,
            thread_count: 14,
        }),
        row(RowSpec {
            pid: 1480,
            creation_time_ms: now - 6 * HOUR_MS + 6_000,
            ppid: 824,
            name: "svchost.exe",
            image_path: Field::Available("C:\\Windows\\System32\\svchost.exe".to_string()),
            private_bytes: mb_bytes(38.6),
            working_set_bytes: mb_bytes(76.2),
            cpu_percent: 0.6,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 22,
        }),
        row(RowSpec {
            pid: 3104,
            creation_time_ms: now - 6 * HOUR_MS + 9_000,
            ppid: 824,
            name: "MsMpEng.exe",
            image_path: Field::Unavailable(UnavailableReason::ProtectedProcess),
            private_bytes: mb_bytes(284.0),
            working_set_bytes: mb_bytes(342.0),
            cpu_percent: 1.9,
            access: AccessStatus::AccessDenied,
            identity_verified: false,
            thread_count: 54,
        }),
        row(RowSpec {
            pid: 4120,
            creation_time_ms: now - 4 * HOUR_MS,
            ppid: 1204, // exited userinit.exe
            name: "explorer.exe",
            image_path: Field::Available("C:\\Windows\\explorer.exe".to_string()),
            private_bytes: mb_bytes(98.0),
            working_set_bytes: mb_bytes(214.0),
            cpu_percent: 0.4,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 68,
        }),
        row(RowSpec {
            pid: 5512,
            creation_time_ms: now - 28 * MIN_MS,
            ppid: 4120,
            name: "pwsh.exe",
            image_path: Field::Available("C:\\Program Files\\PowerShell\\7\\pwsh.exe".to_string()),
            private_bytes: mb_bytes(64.0),
            working_set_bytes: mb_bytes(118.0),
            cpu_percent: 1.2,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 19,
        }),
        row(RowSpec {
            pid: 7820,
            creation_time_ms: now - 6 * MIN_MS,
            ppid: 5512,
            name: "git.exe",
            image_path: Field::Available(
                "C:\\Program Files\\Git\\mingw64\\bin\\git.exe".to_string(),
            ),
            private_bytes: mb_bytes(12.4),
            working_set_bytes: mb_bytes(24.1),
            cpu_percent: 0.2,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 7,
        }),
        row(RowSpec {
            pid: 6240,
            creation_time_ms: now - 90 * MIN_MS,
            ppid: 4120,
            name: "Code.exe",
            image_path: Field::Available(
                "C:\\Users\\alice\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe"
                    .to_string(),
            ),
            private_bytes: mb_bytes(268.0),
            working_set_bytes: mb_bytes(410.0),
            cpu_percent: 3.4,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 44,
        }),
    ];

    // 11 children for Code.exe (PID 6240) to exercise 8 visible + "+3 more" overflow.
    const CODE_CHILDREN: &[(u32, &str, i64, f32, f64)] = &[
        (6301, "Code.exe", 89 * MIN_MS, 0.3, 64.0),
        (6314, "Code.exe", 89 * MIN_MS - 5_000, 1.8, 312.0),
        (6328, "Code.exe", 88 * MIN_MS, 0.6, 148.0),
        (6340, "Code.exe", 87 * MIN_MS, 0.1, 52.0),
        (6355, "rg.exe", 85 * MIN_MS, 0.9, 34.0),
        (6372, "node.exe", 84 * MIN_MS, 0.5, 196.0),
        (6391, "conhost.exe", 83 * MIN_MS, 0.0, 11.0),
        (6410, "rust-analyzer.exe", 82 * MIN_MS, 4.1, 820.0),
        (
            6425,
            "typescript-language-server.exe",
            80 * MIN_MS,
            1.1,
            245.0,
        ),
        (6442, "eslint_d.exe", 78 * MIN_MS, 0.2, 108.0),
        (6468, "CodeHelper.exe", 75 * MIN_MS, 0.0, 28.0),
    ];
    for &(pid, label, offset, cpu, mem_mb) in CODE_CHILDREN {
        rows.push(row(RowSpec {
            pid,
            creation_time_ms: now - offset,
            ppid: 6240,
            name: label,
            image_path: Field::Available(format!(
                "C:\\Users\\alice\\AppData\\Local\\Programs\\Microsoft VS Code\\{label}"
            )),
            private_bytes: mb_bytes(mem_mb),
            working_set_bytes: mb_bytes(mem_mb * 1.35),
            cpu_percent: cpu,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 12,
        }));
    }

    rows.extend([
        row(RowSpec {
            pid: 9032,
            creation_time_ms: now - 3 * HOUR_MS,
            ppid: 4120,
            name: "chrome.exe",
            image_path: Field::Available(
                "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".to_string(),
            ),
            private_bytes: mb_bytes(420.0),
            working_set_bytes: mb_bytes(680.0),
            cpu_percent: 7.8,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 52,
        }),
        row(RowSpec {
            pid: 9104,
            creation_time_ms: now - 175 * MIN_MS,
            ppid: 9032,
            name: "chrome.exe",
            image_path: Field::Available(
                "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".to_string(),
            ),
            private_bytes: mb_bytes(318.0),
            working_set_bytes: mb_bytes(422.0),
            cpu_percent: 4.2,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 28,
        }),
        row(RowSpec {
            pid: 9152,
            creation_time_ms: now - 160 * MIN_MS,
            ppid: 9032,
            name: "chrome.exe",
            image_path: Field::Available(
                "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".to_string(),
            ),
            private_bytes: mb_bytes(188.0),
            working_set_bytes: mb_bytes(260.0),
            cpu_percent: 1.6,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 18,
        }),
        // PID reuse demo: build-watcher.exe claims PPID 9988, which started later.
        row(RowSpec {
            pid: 9988,
            creation_time_ms: now - 3 * MIN_MS,
            ppid: 4120,
            name: "newer-tool.exe",
            image_path: Field::Available("C:\\Tools\\newer-tool.exe".to_string()),
            private_bytes: mb_bytes(18.0),
            working_set_bytes: mb_bytes(31.0),
            cpu_percent: 0.1,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 6,
        }),
        row(RowSpec {
            pid: 11240,
            creation_time_ms: now - 42 * MIN_MS,
            ppid: 9988,
            name: "build-watcher.exe",
            image_path: Field::Available(
                "C:\\Users\\alice\\dev\\tools\\build-watcher.exe".to_string(),
            ),
            private_bytes: mb_bytes(29.0),
            working_set_bytes: mb_bytes(48.0),
            cpu_percent: 0.5,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 9,
        }),
        // Missing parent demo
        row(RowSpec {
            pid: 11880,
            creation_time_ms: now - 19 * MIN_MS,
            ppid: 44222,
            name: "log-collector.exe",
            image_path: Field::Available(
                "C:\\Users\\alice\\dev\\tools\\log-collector.exe".to_string(),
            ),
            private_bytes: mb_bytes(16.0),
            working_set_bytes: mb_bytes(27.0),
            cpu_percent: 0.2,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 5,
        }),
        row(RowSpec {
            pid: 12104,
            creation_time_ms: now - 12 * MIN_MS,
            ppid: 4120,
            name: "WindowsTerminal.exe",
            image_path: Field::Available(
                "C:\\Program Files\\WindowsApps\\Microsoft.WindowsTerminal\\WindowsTerminal.exe"
                    .to_string(),
            ),
            private_bytes: mb_bytes(94.0),
            working_set_bytes: mb_bytes(162.0),
            cpu_percent: 0.7,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 24,
        }),
        row(RowSpec {
            pid: 12440,
            creation_time_ms: now - 8 * MIN_MS,
            ppid: 4120,
            name: "notepad.exe",
            image_path: Field::Available("C:\\Windows\\System32\\notepad.exe".to_string()),
            private_bytes: mb_bytes(14.0),
            working_set_bytes: mb_bytes(29.0),
            cpu_percent: 0.0,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        }),
    ]);

    rows
}

fn find_row<'a>(rows: &'a [ProcessRecord], key: &ProcessKey) -> Option<&'a ProcessRecord> {
    rows.iter()
        .find(|r| r.key == *key)
        .or_else(|| rows.iter().find(|r| r.key.pid == key.pid))
}

fn is_protected_pid(pid: u32) -> bool {
    pid == 4 || pid == 3104
}

fn access_reason_for(record: &ProcessRecord) -> UnavailableReason {
    if is_protected_pid(record.key.pid) {
        UnavailableReason::ProtectedProcess
    } else {
        UnavailableReason::AccessDenied
    }
}

fn command_line_for(record: &ProcessRecord) -> Field<String> {
    if record.access != AccessStatus::Accessible {
        return Field::Unavailable(access_reason_for(record));
    }
    match record.name.as_str() {
        "git.exe" => Field::Available("git fetch origin --prune".to_string()),
        "pwsh.exe" => Field::Available(
            "\"C:\\Program Files\\PowerShell\\7\\pwsh.exe\" -NoLogo -WorkingDirectory C:\\Users\\alice\\dev\\ProcessLens".to_string(),
        ),
        "explorer.exe" => Field::Available("C:\\Windows\\Explorer.EXE".to_string()),
        "Code.exe" => Field::Available(
            "\"C:\\Users\\alice\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe\" . --token=demo-redacted-value".to_string(),
        ),
        "chrome.exe" => Field::Available(
            "\"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe\" --profile-directory=Default".to_string(),
        ),
        "svchost.exe" => Field::Available(
            "C:\\Windows\\system32\\svchost.exe -k LocalServiceNetworkRestricted -p".to_string(),
        ),
        _ => match &record.image_path {
            Field::Available(path) => Field::Available(format!("\"{path}\"")),
            Field::Unavailable(reason) => Field::Unavailable(*reason),
        },
    }
}

fn metadata_for(record: &ProcessRecord) -> Field<FileMetadata> {
    if record.access != AccessStatus::Accessible {
        return Field::Unavailable(access_reason_for(record));
    }
    let meta = match record.name.as_str() {
        "git.exe" => FileMetadata {
            company_name: Some("The Git Development Community".to_string()),
            product_name: Some("Git for Windows".to_string()),
            file_description: Some("Git distributed version control".to_string()),
            file_version: Some("2.47.1.windows.1".to_string()),
        },
        "pwsh.exe" => FileMetadata {
            company_name: Some("Microsoft Corporation".to_string()),
            product_name: Some("PowerShell".to_string()),
            file_description: Some("PowerShell 7 host".to_string()),
            file_version: Some("7.5.0".to_string()),
        },
        "chrome.exe" => FileMetadata {
            company_name: Some("Google LLC".to_string()),
            product_name: Some("Google Chrome".to_string()),
            file_description: Some("Google Chrome".to_string()),
            file_version: Some("131.0.6778.140".to_string()),
        },
        "Code.exe" | "CodeHelper.exe" => FileMetadata {
            company_name: Some("Microsoft Corporation".to_string()),
            product_name: Some("Visual Studio Code".to_string()),
            file_description: Some("Visual Studio Code".to_string()),
            file_version: Some("1.96.2".to_string()),
        },
        "build-watcher.exe" | "log-collector.exe" => FileMetadata {
            company_name: None,
            product_name: Some(record.name.clone()),
            file_description: Some("Local developer helper".to_string()),
            file_version: Some("0.2.0".to_string()),
        },
        _ => FileMetadata {
            company_name: Some("Microsoft Corporation".to_string()),
            product_name: Some("Microsoft Windows Operating System".to_string()),
            file_description: Some(record.name.clone()),
            file_version: Some("10.0.22631.4602".to_string()),
        },
    };
    Field::Available(meta)
}

fn elevation_for(record: &ProcessRecord) -> Field<ElevationLevel> {
    if matches!(record.key.pid, 4 | 708 | 824 | 3104) || record.name == "svchost.exe" {
        Field::Available(ElevationLevel::System)
    } else {
        Field::Available(ElevationLevel::Standard)
    }
}

fn signature_for(record: &ProcessRecord, checked_at_ms: TimestampMs) -> Field<SignatureInfo> {
    if record.access != AccessStatus::Accessible {
        return Field::Unavailable(access_reason_for(record));
    }
    match record.name.as_str() {
        "build-watcher.exe" => Field::Available(SignatureInfo {
            status: SignatureStatus::NoEmbeddedSignature,
            signer: Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
            subject: None,
            issuer: None,
            checked_at_ms,
            cache_only: true,
            note: "No embedded Authenticode signature found. Catalog signatures are not checked in v0.1.3-beta.2.".to_string(),
            technical_code: Some(0x800B_0100),
        }),
        "log-collector.exe" => Field::Available(SignatureInfo {
            status: SignatureStatus::ChainNotCached,
            signer: Field::Unavailable(UnavailableReason::ChainNotCached),
            subject: Some("CN=Internal Dev Signing".to_string()),
            issuer: Some("CN=Local Dev Root CA".to_string()),
            checked_at_ms,
            cache_only: true,
            note: "The certificate chain is not in the local cache. ProcessLens does not use the network.".to_string(),
            technical_code: Some(0x800B_0109),
        }),
        _ => {
            let signer_name = match record.name.as_str() {
                "chrome.exe" => "Google LLC",
                "git.exe" => "Johannes Schindelin",
                _ => "Microsoft Windows",
            };
            Field::Available(SignatureInfo {
                status: SignatureStatus::EmbeddedVerified,
                signer: Field::Available(signer_name.to_string()),
                subject: Some(format!("CN={signer_name}")),
                issuer: Some("CN=DigiCert Trusted G4 Code Signing RSA4096 SHA384".to_string()),
                checked_at_ms,
                cache_only: true,
                note: "Verified offline using the locally cached certificate chain.".to_string(),
                technical_code: Some(0),
            })
        }
    }
}

fn demo_modules() -> Vec<ModuleEntry> {
    const ITEMS: &[(&str, &str, u64, u32, &str)] = &[
        (
            "ntdll.dll",
            "C:\\Windows\\System32\\ntdll.dll",
            0x7ffb_9c21_0000,
            2_183_168,
            "Microsoft Corporation",
        ),
        (
            "KERNEL32.DLL",
            "C:\\Windows\\System32\\KERNEL32.DLL",
            0x7ffb_9b12_0000,
            794_624,
            "Microsoft Corporation",
        ),
        (
            "KERNELBASE.dll",
            "C:\\Windows\\System32\\KERNELBASE.dll",
            0x7ffb_9984_0000,
            3_620_864,
            "Microsoft Corporation",
        ),
        (
            "ucrtbase.dll",
            "C:\\Windows\\System32\\ucrtbase.dll",
            0x7ffb_9950_0000,
            1_122_304,
            "Microsoft Corporation",
        ),
        (
            "ADVAPI32.dll",
            "C:\\Windows\\System32\\ADVAPI32.dll",
            0x7ffb_9b94_0000,
            716_800,
            "Microsoft Corporation",
        ),
        (
            "WS2_32.dll",
            "C:\\Windows\\System32\\WS2_32.dll",
            0x7ffb_9b42_0000,
            462_848,
            "Microsoft Corporation",
        ),
        (
            "CRYPT32.dll",
            "C:\\Windows\\System32\\CRYPT32.dll",
            0x7ffb_9921_0000,
            1_466_368,
            "Microsoft Corporation",
        ),
        (
            "bcrypt.dll",
            "C:\\Windows\\System32\\bcrypt.dll",
            0x7ffb_98d5_0000,
            163_840,
            "Microsoft Corporation",
        ),
        (
            "libcurl-4.dll",
            "C:\\Program Files\\Git\\mingw64\\bin\\libcurl-4.dll",
            0x7ffb_6a10_0000,
            842_000,
            "The curl library",
        ),
        (
            "libssl-3-x64.dll",
            "C:\\Program Files\\Git\\mingw64\\bin\\libssl-3-x64.dll",
            0x7ffb_6980_0000,
            980_000,
            "The OpenSSL Project",
        ),
        (
            "libcrypto-3-x64.dll",
            "C:\\Program Files\\Git\\mingw64\\bin\\libcrypto-3-x64.dll",
            0x7ffb_6840_0000,
            4_840_000,
            "The OpenSSL Project",
        ),
        (
            "zlib1.dll",
            "C:\\Program Files\\Git\\mingw64\\bin\\zlib1.dll",
            0x7ffb_6812_0000,
            128_000,
            "zlib",
        ),
        (
            "libiconv-2.dll",
            "C:\\Program Files\\Git\\mingw64\\bin\\libiconv-2.dll",
            0x7ffb_67c1_0000,
            1_056_000,
            "GNU",
        ),
        (
            "libintl-8.dll",
            "C:\\Program Files\\Git\\mingw64\\bin\\libintl-8.dll",
            0x7ffb_67a4_0000,
            147_456,
            "GNU",
        ),
        (
            "msvcp140.dll",
            "C:\\Windows\\System32\\msvcp140.dll",
            0x7ffb_8f10_0000,
            577_536,
            "Microsoft Corporation",
        ),
        (
            "vcruntime140.dll",
            "C:\\Windows\\System32\\vcruntime140.dll",
            0x7ffb_8f05_0000,
            118_784,
            "Microsoft Corporation",
        ),
    ];
    ITEMS
        .iter()
        .map(
            |&(name, path, base_address, size_bytes, company)| ModuleEntry {
                name: name.to_string(),
                path: path.to_string(),
                base_address,
                size_bytes,
                company_name: Some(company.to_string()),
            },
        )
        .collect()
}

fn svchost_services() -> Vec<ServiceEntry> {
    vec![
        ServiceEntry {
            service_name: "Dhcp".to_string(),
            display_name: "DHCP Client".to_string(),
            state: "Running".to_string(),
            start_type: Some("Automatic".to_string()),
        },
        ServiceEntry {
            service_name: "Dnscache".to_string(),
            display_name: "DNS Client".to_string(),
            state: "Running".to_string(),
            start_type: Some("Automatic".to_string()),
        },
        ServiceEntry {
            service_name: "WinHttpAutoProxySvc".to_string(),
            display_name: "WinHTTP Web Proxy Auto-Discovery Service".to_string(),
            state: "Running".to_string(),
            start_type: Some("Manual".to_string()),
        },
        ServiceEntry {
            service_name: "lmhosts".to_string(),
            display_name: "TCP/IP NetBIOS Helper".to_string(),
            state: "Running".to_string(),
            start_type: Some("Manual".to_string()),
        },
    ]
}

impl SystemInspector for DemoMockInspector {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            platform: "demo-mock".to_string(),
            is_elevated: false,
            class60_enabled: true,
            signature_cache_only: true,
        }
    }

    fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
        let mut guard = self.lock_state();
        guard.seq += 1;
        let seq = guard.seq;

        if seq > 1 {
            for rec in guard.rows.iter_mut().take(12) {
                let base_cpu = match rec.cpu_percent {
                    Field::Available(v) => v,
                    Field::Unavailable(_) => 0.2,
                };
                let jitter = (seq as f64 * 0.7 + f64::from(rec.key.pid)).sin() * 0.45;
                let next_cpu = ((f64::from(base_cpu) + jitter).max(0.0) * 10.0).round() / 10.0;
                rec.cpu_percent = Field::Available(next_cpu as f32);

                let mem_delta = ((seq as f64 * 0.5 + f64::from(rec.key.pid)).cos() * 512.0 * 1024.0)
                    .round() as i64;
                if let Field::Available(ws) = rec.working_set_bytes {
                    let next_ws = (ws as i64 + mem_delta).max(128 * 1024) as u64;
                    rec.working_set_bytes = Field::Available(next_ws);
                }
                if let Field::Available(priv_ws) = rec.private_working_set_bytes {
                    let priv_delta = (mem_delta as f64 * 0.6).round() as i64;
                    let next_priv = (priv_ws as i64 + priv_delta).max(64 * 1024) as u64;
                    rec.private_working_set_bytes = Field::Available(next_priv);
                }
            }

            // Simulate transient child spawn/exit events on alternating ticks.
            guard.rows.retain(|r| r.key.pid != TRANSIENT_WORKER_PID);
            if seq.is_multiple_of(2) {
                let started_at = guard.base_now_ms + (seq as i64) * 1_000;
                guard.rows.push(row(RowSpec {
                    pid: TRANSIENT_WORKER_PID,
                    creation_time_ms: started_at,
                    ppid: 5512,
                    name: "demo-worker.exe",
                    image_path: Field::Available(
                        "C:\\Users\\alice\\dev\\tools\\demo-worker.exe".to_string(),
                    ),
                    private_bytes: mb_bytes(6.5),
                    working_set_bytes: mb_bytes(11.2),
                    cpu_percent: 0.8,
                    access: AccessStatus::Accessible,
                    identity_verified: true,
                    thread_count: 3,
                }));
            }
        }

        Ok(guard.rows.clone())
    }

    fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
        let guard = self.lock_state();
        let observed_at_ms = guard.base_now_ms + (guard.seq as i64) * 1_000;
        let Some(rec) = find_row(&guard.rows, key) else {
            let reason = UnavailableReason::ProcessExited;
            return QuickDetail {
                key: *key,
                observed_at_ms,
                image_path: Field::Unavailable(reason),
                command_line: Field::Unavailable(reason),
                user: Field::Unavailable(reason),
                session_id: Field::Unavailable(reason),
                elevation: Field::Available(ElevationLevel::Unknown),
                parent_link: None,
                signature: None,
                file_metadata: Field::Unavailable(reason),
                working_set_bytes: Field::Unavailable(reason),
                private_working_set_bytes: Field::Unavailable(reason),
                commit_bytes: Field::Unavailable(reason),
            };
        };

        let by_pid = build_pid_index(&guard.rows);
        let parent_link = classify_parent_link(rec, &by_pid, &guard.rows, observed_at_ms);
        let commit_bytes = match rec.private_working_set_bytes {
            Field::Available(priv_bytes) => {
                Field::Available((priv_bytes as f64 * 1.24).round() as u64)
            }
            Field::Unavailable(reason) => Field::Unavailable(reason),
        };
        let user = if rec.access == AccessStatus::Accessible {
            Field::Available("WORKSTATION\\alice".to_string())
        } else {
            Field::Unavailable(access_reason_for(rec))
        };
        let session_id = Field::Available(if rec.key.pid <= 3104 { 0 } else { 1 });

        QuickDetail {
            key: rec.key,
            observed_at_ms,
            image_path: rec.image_path.clone(),
            command_line: command_line_for(rec),
            user,
            session_id,
            elevation: elevation_for(rec),
            parent_link,
            signature: guard.signature_cache.get(&rec.key).cloned(),
            file_metadata: metadata_for(rec),
            working_set_bytes: rec.working_set_bytes.clone(),
            private_working_set_bytes: rec.private_working_set_bytes.clone(),
            commit_bytes,
        }
    }

    fn modules(&self, key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
        let guard = self.lock_state();
        let checked_at_ms = guard.base_now_ms + (guard.seq as i64) * 1_000;
        let Some(rec) = find_row(&guard.rows, key) else {
            return Field::Unavailable(UnavailableReason::ProcessExited);
        };
        if rec.access != AccessStatus::Accessible {
            return Field::Unavailable(access_reason_for(rec));
        }
        let mut items = demo_modules();
        if rec.name != "git.exe" {
            items.truncate(12);
        }
        Field::Available(ModuleList {
            items,
            checked_at_ms,
            source: "EnumProcessModulesEx (LIST_MODULES_ALL)".to_string(),
        })
    }

    fn network_endpoints(&self, key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
        let guard = self.lock_state();
        let checked_at_ms = guard.base_now_ms + (guard.seq as i64) * 1_000;
        let Some(rec) = find_row(&guard.rows, key) else {
            return Field::Unavailable(UnavailableReason::ProcessExited);
        };
        let items = match rec.name.as_str() {
            "git.exe" => vec![
                NetworkEndpoint {
                    protocol: NetProtocol::Tcp4,
                    local_addr: "192.168.1.42".to_string(),
                    local_port: 54128,
                    remote_addr: Some("140.82.121.4".to_string()),
                    remote_port: Some(443),
                    state: Some("ESTABLISHED".to_string()),
                },
                NetworkEndpoint {
                    protocol: NetProtocol::Tcp4,
                    local_addr: "192.168.1.42".to_string(),
                    local_port: 54130,
                    remote_addr: Some("140.82.121.3".to_string()),
                    remote_port: Some(443),
                    state: Some("TIME_WAIT".to_string()),
                },
            ],
            "chrome.exe" => vec![
                NetworkEndpoint {
                    protocol: NetProtocol::Tcp4,
                    local_addr: "192.168.1.42".to_string(),
                    local_port: 51902,
                    remote_addr: Some("142.250.190.46".to_string()),
                    remote_port: Some(443),
                    state: Some("ESTABLISHED".to_string()),
                },
                NetworkEndpoint {
                    protocol: NetProtocol::Tcp6,
                    local_addr: "::1".to_string(),
                    local_port: 51910,
                    remote_addr: Some("2607:f8b0:4004:80b::200e".to_string()),
                    remote_port: Some(443),
                    state: Some("ESTABLISHED".to_string()),
                },
                NetworkEndpoint {
                    protocol: NetProtocol::Udp4,
                    local_addr: "0.0.0.0".to_string(),
                    local_port: 5353,
                    remote_addr: None,
                    remote_port: None,
                    state: None,
                },
                NetworkEndpoint {
                    protocol: NetProtocol::Udp6,
                    local_addr: "::".to_string(),
                    local_port: 5353,
                    remote_addr: None,
                    remote_port: None,
                    state: None,
                },
            ],
            "svchost.exe" => vec![
                NetworkEndpoint {
                    protocol: NetProtocol::Udp4,
                    local_addr: "0.0.0.0".to_string(),
                    local_port: 68,
                    remote_addr: None,
                    remote_port: None,
                    state: None,
                },
                NetworkEndpoint {
                    protocol: NetProtocol::Udp4,
                    local_addr: "127.0.0.1".to_string(),
                    local_port: 5355,
                    remote_addr: None,
                    remote_port: None,
                    state: None,
                },
                NetworkEndpoint {
                    protocol: NetProtocol::Tcp4,
                    local_addr: "192.168.1.42".to_string(),
                    local_port: 49674,
                    remote_addr: Some("13.107.42.14".to_string()),
                    remote_port: Some(443),
                    state: Some("ESTABLISHED".to_string()),
                },
            ],
            _ => Vec::new(),
        };
        Field::Available(EndpointList {
            items,
            checked_at_ms,
            source: "GetExtendedTcpTable / GetExtendedUdpTable".to_string(),
        })
    }

    fn services(&self, key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
        let guard = self.lock_state();
        let checked_at_ms = guard.base_now_ms + (guard.seq as i64) * 1_000;
        let Some(rec) = find_row(&guard.rows, key) else {
            return Field::Unavailable(UnavailableReason::ProcessExited);
        };
        let items = if rec.name == "svchost.exe" {
            svchost_services()
        } else {
            Vec::new()
        };
        Field::Available(ServiceList {
            items,
            checked_at_ms,
            source: "EnumServicesStatusExW (SC_ENUM_PROCESS_INFO)".to_string(),
        })
    }

    fn verify_signature(&self, key: &ProcessKey) -> Field<SignatureInfo> {
        let mut guard = self.lock_state();
        let checked_at_ms = guard.base_now_ms + (guard.seq as i64) * 1_000;
        let Some(rec) = find_row(&guard.rows, key) else {
            return Field::Unavailable(UnavailableReason::ProcessExited);
        };
        let rec_key = rec.key;
        let result = signature_for(rec, checked_at_ms);
        guard.signature_cache.insert(rec_key, result.clone());
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use processlens_core::{AccessStatus, InferenceReason, SignatureStatus, UnavailableReason};

    #[test]
    fn demo_mock_produces_rich_scenarios_and_jitter() {
        let now_ms = 1_735_574_000_000;
        let inspector = DemoMockInspector::with_now_ms(now_ms);
        let dyn_ref: &dyn SystemInspector = &inspector;

        let s1 = dyn_ref.sample_processes().expect("sample 1");
        let s2 = dyn_ref.sample_processes().expect("sample 2");
        let s3 = dyn_ref.sample_processes().expect("sample 3");

        // CPU jitter between consecutive samples
        let cpu_diffs = s1
            .iter()
            .filter_map(|r1| {
                let r2 = s2.iter().find(|r| r.key == r1.key)?;
                match (&r1.cpu_percent, &r2.cpu_percent) {
                    (Field::Available(a), Field::Available(b)) if (a - b).abs() > f32::EPSILON => {
                        Some(())
                    }
                    _ => None,
                }
            })
            .count();
        assert!(cpu_diffs > 0, "expected CPU delta jitter across samples");

        // Transient exit scenario: s2 spawns demo-worker.exe, s3 exits it
        assert!(s2.iter().any(|r| r.name == "demo-worker.exe"));
        assert!(!s3.iter().any(|r| r.name == "demo-worker.exe"));

        // Code.exe overflow: 11 direct children under PID 6240
        let code_children = s1.iter().filter(|r| r.ppid == 6240).count();
        assert_eq!(code_children, 11);

        // Protected MsMpEng.exe (PID 3104)
        let defender = s1
            .iter()
            .find(|r| r.key.pid == 3104 && r.name == "MsMpEng.exe")
            .expect("MsMpEng.exe present");
        assert_eq!(defender.access, AccessStatus::AccessDenied);
        assert_eq!(
            defender.image_path,
            Field::Unavailable(UnavailableReason::ProtectedProcess)
        );
        assert_eq!(
            dyn_ref.modules(&defender.key, false),
            Field::Unavailable(UnavailableReason::ProtectedProcess)
        );
        assert_eq!(
            dyn_ref.verify_signature(&defender.key),
            Field::Unavailable(UnavailableReason::ProtectedProcess)
        );

        // svchost.exe (PID 1480) hosts 4 services
        let svchost = s1
            .iter()
            .find(|r| r.key.pid == 1480 && r.name == "svchost.exe")
            .expect("svchost.exe present");
        match dyn_ref.services(&svchost.key, false) {
            Field::Available(list) => assert_eq!(list.items.len(), 4),
            other => panic!("expected 4 services, got {other:?}"),
        }

        // PID reuse: build-watcher.exe (11240) claims PPID 9988, which started later
        let watcher = s1
            .iter()
            .find(|r| r.key.pid == 11240 && r.name == "build-watcher.exe")
            .expect("build-watcher.exe present");
        let watcher_detail = dyn_ref.quick_detail(&watcher.key);
        let parent_link = watcher_detail.parent_link.expect("parent link");
        assert_eq!(parent_link.inference, Some(InferenceReason::PidReused));

        // Signature states: verified, noEmbeddedSignature, chainNotCached, unavailable
        let git = s1.iter().find(|r| r.name == "git.exe").expect("git.exe");
        let log_col = s1
            .iter()
            .find(|r| r.name == "log-collector.exe")
            .expect("log-collector.exe");
        match dyn_ref.verify_signature(&git.key) {
            Field::Available(sig) => assert_eq!(sig.status, SignatureStatus::EmbeddedVerified),
            other => panic!("expected verified signature for git.exe, got {other:?}"),
        }
        match dyn_ref.verify_signature(&watcher.key) {
            Field::Available(sig) => assert_eq!(sig.status, SignatureStatus::NoEmbeddedSignature),
            other => panic!("expected noEmbeddedSignature for build-watcher, got {other:?}"),
        }
        match dyn_ref.verify_signature(&log_col.key) {
            Field::Available(sig) => assert_eq!(sig.status, SignatureStatus::ChainNotCached),
            other => panic!("expected chainNotCached for log-collector, got {other:?}"),
        }

        // Verify signature populates quick_detail cache on subsequent call
        assert!(matches!(
            dyn_ref.quick_detail(&git.key).signature,
            Some(Field::Available(_))
        ));
    }
}
