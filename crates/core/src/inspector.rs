//! System inspection boundary trait and deterministic mock implementation.

use crate::availability::{Field, TimestampMs, UnavailableReason};
use crate::detail::{
    ElevationLevel, EndpointList, FileMetadata, ModuleEntry, ModuleList, NetProtocol,
    NetworkEndpoint, QuickDetail, ServiceEntry, ServiceList, SignatureInfo, SignatureStatus,
};
use crate::identity::{AccessStatus, ProcessKey, ProcessRecord};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Runtime capabilities exposed by an inspector backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub platform: String,
    pub is_elevated: bool,
    pub class60_enabled: bool,
    pub signature_cache_only: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            platform: "mock".into(),
            is_elevated: false,
            class60_enabled: false,
            signature_cache_only: true,
        }
    }
}

/// Read-only abstraction over OS process inspection.
pub trait SystemInspector: Send + Sync {
    fn capabilities(&self) -> Capabilities;
    fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String>;
    fn quick_detail(&self, key: &ProcessKey) -> QuickDetail;
    fn modules(&self, key: &ProcessKey, refresh: bool) -> Field<ModuleList>;
    fn network_endpoints(&self, key: &ProcessKey, refresh: bool) -> Field<EndpointList>;
    fn services(&self, key: &ProcessKey, refresh: bool) -> Field<ServiceList>;
    fn verify_signature(&self, key: &ProcessKey) -> Field<SignatureInfo>;
}

/// In-memory [`SystemInspector`] for deterministic tests, UI development, and
/// large synthetic performance checks.
#[derive(Debug, Clone)]
pub struct MockInspector {
    capabilities: Capabilities,
    records: Vec<ProcessRecord>,
    details: HashMap<ProcessKey, QuickDetail>,
    modules: HashMap<ProcessKey, Field<ModuleList>>,
    endpoints: HashMap<ProcessKey, Field<EndpointList>>,
    services: HashMap<ProcessKey, Field<ServiceList>>,
    signatures: HashMap<ProcessKey, Field<SignatureInfo>>,
    observed_at_ms: TimestampMs,
}

impl MockInspector {
    pub fn new(records: Vec<ProcessRecord>, observed_at_ms: TimestampMs) -> Self {
        Self {
            capabilities: Capabilities::default(),
            records,
            details: HashMap::new(),
            modules: HashMap::new(),
            endpoints: HashMap::new(),
            services: HashMap::new(),
            signatures: HashMap::new(),
            observed_at_ms,
        }
    }

    pub fn with_capabilities(mut self, capabilities: Capabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_detail(mut self, key: ProcessKey, detail: QuickDetail) -> Self {
        self.details.insert(key, detail);
        self
    }

    pub fn with_modules(mut self, key: ProcessKey, modules: Field<ModuleList>) -> Self {
        self.modules.insert(key, modules);
        self
    }

    pub fn with_endpoints(mut self, key: ProcessKey, endpoints: Field<EndpointList>) -> Self {
        self.endpoints.insert(key, endpoints);
        self
    }

    pub fn with_services(mut self, key: ProcessKey, services: Field<ServiceList>) -> Self {
        self.services.insert(key, services);
        self
    }

    pub fn with_signature(mut self, key: ProcessKey, signature: Field<SignatureInfo>) -> Self {
        self.signatures.insert(key, signature);
        self
    }

    pub fn records(&self) -> &[ProcessRecord] {
        &self.records
    }

    /// Generates a customizable synthetic snapshot containing a focus process
    /// with a multi-level ancestor chain, `child_count` direct children,
    /// `module_count` modules, and `endpoint_count` network endpoints.
    pub fn synthetic_fixture(
        process_count: usize,
        child_count: usize,
        module_count: usize,
        endpoint_count: usize,
        observed_at_ms: TimestampMs,
    ) -> (Self, ProcessKey) {
        let total_processes = process_count.max(child_count + 4);
        let mut records = Vec::with_capacity(total_processes);

        let base_ts = observed_at_ms.saturating_sub(1_000_000);
        // 3-step ancestor chain -> focus process (PID 4000).
        let root_key = ProcessKey {
            pid: 1000,
            creation_time_ms: Some(base_ts),
        };
        let mid_key = ProcessKey {
            pid: 2000,
            creation_time_ms: Some(base_ts + 2_000),
        };
        let parent_key = ProcessKey {
            pid: 3000,
            creation_time_ms: Some(base_ts + 4_000),
        };
        let focus_key = ProcessKey {
            pid: 4000,
            creation_time_ms: Some(base_ts + 6_000),
        };

        for (key, ppid, name) in [
            (root_key, 0, "wininit.exe"),
            (mid_key, 1000, "services.exe"),
            (parent_key, 2000, "explorer.exe"),
            (focus_key, 3000, "focus-app.exe"),
        ] {
            records.push(ProcessRecord {
                key,
                ppid,
                name: name.into(),
                image_path: Field::Available(format!("C:\\Synthetic\\{name}")),
                private_working_set_bytes: Field::Available(16 * 1024 * 1024),
                working_set_bytes: Field::Available(32 * 1024 * 1024),
                cpu_percent: Field::Available(1.2),
                access: AccessStatus::Accessible,
                identity_verified: true,
                thread_count: 8,
            });
        }

        // Direct children of focus.
        for i in 0..child_count {
            let pid = 5000 + i as u32;
            records.push(ProcessRecord {
                key: ProcessKey {
                    pid,
                    creation_time_ms: Some(base_ts + 10_000 + i as i64 * 100),
                },
                ppid: focus_key.pid,
                name: format!("worker-{i}.exe"),
                image_path: Field::Available(format!("C:\\Synthetic\\worker-{i}.exe")),
                private_working_set_bytes: Field::Available(4 * 1024 * 1024),
                working_set_bytes: Field::Available(8 * 1024 * 1024),
                cpu_percent: Field::Available(0.1),
                access: AccessStatus::Accessible,
                identity_verified: true,
                thread_count: 4,
            });
        }

        // Remaining background processes attached to services.exe.
        let remaining = total_processes.saturating_sub(records.len());
        for i in 0..remaining {
            let pid = 20_000 + i as u32;
            records.push(ProcessRecord {
                key: ProcessKey {
                    pid,
                    creation_time_ms: Some(base_ts + 50_000 + i as i64 * 10),
                },
                ppid: mid_key.pid,
                name: format!("bg-{i}.exe"),
                image_path: Field::Available(format!("C:\\Synthetic\\bg-{i}.exe")),
                private_working_set_bytes: Field::Available(2 * 1024 * 1024),
                working_set_bytes: Field::Available(4 * 1024 * 1024),
                cpu_percent: Field::Available(0.0),
                access: AccessStatus::Accessible,
                identity_verified: true,
                thread_count: 2,
            });
        }

        let modules: Vec<ModuleEntry> = (0..module_count)
            .map(|i| ModuleEntry {
                name: format!("mod_{i}.dll"),
                path: format!("C:\\Windows\\System32\\mod_{i}.dll"),
                base_address: 0x1000_0000 + (i as u64) * 0x10_0000,
                size_bytes: 65_536,
                company_name: Some("Synthetic Corp".into()),
            })
            .collect();

        let endpoints: Vec<NetworkEndpoint> = (0..endpoint_count)
            .map(|i| NetworkEndpoint {
                protocol: if i % 4 == 0 {
                    NetProtocol::Udp4
                } else {
                    NetProtocol::Tcp4
                },
                local_addr: "127.0.0.1".into(),
                local_port: 40_000u16.wrapping_add(i as u16),
                remote_addr: if i % 4 == 0 {
                    None
                } else {
                    Some("192.0.2.10".into())
                },
                remote_port: if i % 4 == 0 { None } else { Some(443) },
                state: if i % 4 == 0 {
                    None
                } else {
                    Some("ESTABLISHED".into())
                },
            })
            .collect();

        let sig = SignatureInfo {
            status: SignatureStatus::EmbeddedVerified,
            signer: Field::Available("Synthetic Corp".into()),
            subject: Some("CN=Synthetic Corp".into()),
            issuer: Some("CN=Synthetic Root CA".into()),
            checked_at_ms: observed_at_ms,
            cache_only: true,
            note: "Mock embedded signature verified from local cache.".into(),
            technical_code: None,
        };

        let detail = QuickDetail {
            key: focus_key,
            observed_at_ms,
            image_path: Field::Available("C:\\Synthetic\\focus-app.exe".into()),
            command_line: Field::Available("\"C:\\Synthetic\\focus-app.exe\" --fixture".into()),
            user: Field::Available("WORKSTATION\\Analyst".into()),
            session_id: Field::Available(1),
            elevation: Field::Available(ElevationLevel::Standard),
            parent_link: None,
            signature: Some(Field::Available(sig.clone())),
            file_metadata: Field::Available(FileMetadata {
                company_name: Some("Synthetic Corp".into()),
                product_name: Some("Synthetic Focus App".into()),
                file_description: Some("Synthetic fixture executable".into()),
                file_version: Some("1.0.0.0".into()),
            }),
            working_set_bytes: Field::Available(32 * 1024 * 1024),
            private_working_set_bytes: Field::Available(16 * 1024 * 1024),
            commit_bytes: Field::Available(24 * 1024 * 1024),
        };

        let service_list = ServiceList {
            items: vec![ServiceEntry {
                service_name: "SynthSvc".into(),
                display_name: "Synthetic Helper Service".into(),
                state: "RUNNING".into(),
                start_type: Some("AUTO_START".into()),
            }],
            checked_at_ms: observed_at_ms,
            source: "MockInspector (SCM)".into(),
        };

        let inspector = Self::new(records, observed_at_ms)
            .with_detail(focus_key, detail)
            .with_modules(
                focus_key,
                Field::Available(ModuleList {
                    items: modules,
                    checked_at_ms: observed_at_ms,
                    source: "MockInspector (TH32CS_SNAPMODULE)".into(),
                }),
            )
            .with_endpoints(
                focus_key,
                Field::Available(EndpointList {
                    items: endpoints,
                    checked_at_ms: observed_at_ms,
                    source: "MockInspector (ExtendedTcpTable)".into(),
                }),
            )
            .with_services(focus_key, Field::Available(service_list))
            .with_signature(focus_key, Field::Available(sig));

        (inspector, focus_key)
    }

    /// Standard large synthetic fixture: 1,000 processes, 250 direct children,
    /// 1,234 modules, and 300 network endpoints.
    pub fn large_synthetic_fixture(observed_at_ms: TimestampMs) -> (Self, ProcessKey) {
        Self::synthetic_fixture(1_000, 250, 1_234, 300, observed_at_ms)
    }

    fn fallback_detail(&self, key: &ProcessKey) -> QuickDetail {
        let rec = self.records.iter().find(|r| r.key == *key);
        let reason = match rec {
            Some(r) if r.access == AccessStatus::ExitedDuringEnumeration => {
                UnavailableReason::ProcessExited
            }
            Some(_) => UnavailableReason::AccessDenied,
            None => UnavailableReason::ProcessExited,
        };

        QuickDetail {
            key: *key,
            observed_at_ms: self.observed_at_ms,
            image_path: rec
                .map(|r| r.image_path.clone())
                .unwrap_or(Field::Unavailable(reason)),
            command_line: Field::Unavailable(reason),
            user: Field::Unavailable(reason),
            session_id: Field::Unavailable(reason),
            elevation: Field::Available(ElevationLevel::Unknown),
            parent_link: None,
            signature: None,
            file_metadata: Field::Unavailable(reason),
            working_set_bytes: rec
                .map(|r| r.working_set_bytes.clone())
                .unwrap_or(Field::Unavailable(reason)),
            private_working_set_bytes: rec
                .map(|r| r.private_working_set_bytes.clone())
                .unwrap_or(Field::Unavailable(reason)),
            commit_bytes: Field::Unavailable(reason),
        }
    }
}

impl SystemInspector for MockInspector {
    fn capabilities(&self) -> Capabilities {
        self.capabilities.clone()
    }

    fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
        Ok(self.records.clone())
    }

    fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
        self.details
            .get(key)
            .cloned()
            .unwrap_or_else(|| self.fallback_detail(key))
    }

    fn modules(&self, key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
        self.modules
            .get(key)
            .cloned()
            .unwrap_or(Field::Unavailable(UnavailableReason::AccessDenied))
    }

    fn network_endpoints(&self, key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
        self.endpoints
            .get(key)
            .cloned()
            .unwrap_or(Field::Unavailable(UnavailableReason::AccessDenied))
    }

    fn services(&self, key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
        self.services
            .get(key)
            .cloned()
            .unwrap_or(Field::Unavailable(UnavailableReason::AccessDenied))
    }

    fn verify_signature(&self, key: &ProcessKey) -> Field<SignatureInfo> {
        self.signatures
            .get(key)
            .cloned()
            .unwrap_or(Field::Unavailable(UnavailableReason::ChainNotCached))
    }
}
