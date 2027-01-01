//! Integration tests for `processlens-windows` running against the real Windows OS.

use processlens_core::{Field, ProcessKey, SystemInspector};
use processlens_windows::{EnrichmentCallCounts, WindowsInspector, recorded_access_masks};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use windows::Win32::System::Threading::{
    PROCESS_CREATE_PROCESS, PROCESS_CREATE_THREAD, PROCESS_DUP_HANDLE, PROCESS_SET_INFORMATION,
    PROCESS_SET_QUOTA, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, PROCESS_VM_OPERATION,
    PROCESS_VM_WRITE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct ChildGuard(Child);

impl ChildGuard {
    fn id(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn samples_self_and_child_process() {
    let child = ChildGuard(
        Command::new("ping")
            .args(["-n", "5", "127.0.0.1"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn hidden ping child"),
    );

    let inspector = WindowsInspector::new();
    let records = inspector
        .sample_processes()
        .expect("sample_processes should succeed");

    let self_pid = std::process::id();
    let self_rec = records
        .iter()
        .find(|r| r.pid() == self_pid)
        .expect("current process must appear in snapshot");
    assert!(
        self_rec.identity_verified && self_rec.key.is_verified(),
        "current process identity should be verified"
    );
    assert!(
        matches!(self_rec.image_path, Field::Available(ref p) if !p.is_empty()),
        "current process should expose image path"
    );

    let child_pid = child.id();
    let child_rec = records
        .iter()
        .find(|r| r.pid() == child_pid)
        .expect("spawned child process must appear in snapshot");
    assert!(
        child_rec.identity_verified && child_rec.key.is_verified(),
        "child process identity should be verified"
    );
    assert_eq!(child_rec.ppid, self_pid);
}

#[test]
fn handle_rights_contract_is_read_only() {
    let inspector = WindowsInspector::new();
    let _ = inspector
        .sample_processes()
        .expect("sample_processes should succeed");

    let mask = recorded_access_masks();
    assert_ne!(mask, 0, "expected at least one OpenProcess call");

    let forbidden = [
        ("PROCESS_TERMINATE", PROCESS_TERMINATE.0),
        ("PROCESS_VM_WRITE", PROCESS_VM_WRITE.0),
        ("PROCESS_VM_OPERATION", PROCESS_VM_OPERATION.0),
        ("PROCESS_CREATE_THREAD", PROCESS_CREATE_THREAD.0),
        ("PROCESS_CREATE_PROCESS", PROCESS_CREATE_PROCESS.0),
        ("PROCESS_DUP_HANDLE", PROCESS_DUP_HANDLE.0),
        ("PROCESS_SET_INFORMATION", PROCESS_SET_INFORMATION.0),
        ("PROCESS_SUSPEND_RESUME", PROCESS_SUSPEND_RESUME.0),
        ("PROCESS_SET_QUOTA", PROCESS_SET_QUOTA.0),
    ];

    for (name, flag) in forbidden {
        assert_eq!(
            mask & flag,
            0,
            "forbidden access right {name} (0x{flag:08X}) was requested in mask 0x{mask:08X}"
        );
    }
}

#[test]
fn sample_tick_never_calls_enrichment() {
    let inspector = WindowsInspector::new();
    let _ = inspector.sample_processes().expect("first sample tick");
    let _ = inspector.sample_processes().expect("second sample tick");

    assert_eq!(
        inspector.enrichment_call_counts(),
        EnrichmentCallCounts::default(),
        "baseline sample ticks must never invoke enrichment collectors"
    );
}

#[test]
fn on_demand_collectors_work_on_self() {
    let inspector = WindowsInspector::new();
    let records = inspector
        .sample_processes()
        .expect("sample_processes should succeed");
    let self_pid = std::process::id();
    let self_key: ProcessKey = records
        .iter()
        .find(|r| r.pid() == self_pid)
        .expect("current process must appear in snapshot")
        .key;

    let caps = inspector.capabilities();
    assert_eq!(caps.platform, "windows");
    assert!(caps.signature_cache_only);

    let detail = inspector.quick_detail(&self_key);
    assert_eq!(detail.key, self_key);
    assert!(matches!(detail.image_path, Field::Available(ref p) if !p.is_empty()));
    assert!(matches!(detail.user, Field::Available(ref u) if !u.is_empty()));
    assert!(matches!(detail.session_id, Field::Available(_)));
    assert!(matches!(detail.working_set_bytes, Field::Available(n) if n > 0));
    assert!(matches!(
        detail.private_working_set_bytes,
        Field::Available(_)
    ));
    assert!(matches!(detail.commit_bytes, Field::Available(_)));

    let mods = inspector.modules(&self_key, false);
    match mods {
        Field::Available(list) => {
            assert!(!list.items.is_empty(), "self should have loaded modules")
        }
        Field::Unavailable(reason) => panic!("expected self modules, got {reason:?}"),
    }

    let endpoints = inspector.network_endpoints(&self_key, false);
    eprintln!("network_endpoints => {endpoints:?}");
    assert!(
        matches!(
            endpoints,
            Field::Available(_)
                | Field::Unavailable(processlens_core::UnavailableReason::AccessDenied)
        ),
        "unexpected network endpoint result on self: {endpoints:?}"
    );

    let services = inspector.services(&self_key, false);
    eprintln!("services => {services:?}");
    assert!(
        matches!(
            services,
            Field::Available(_)
                | Field::Unavailable(processlens_core::UnavailableReason::AccessDenied)
        ),
        "unexpected services result on self: {services:?}"
    );

    let sig = inspector.verify_signature(&self_key);
    eprintln!("verify_signature => {sig:?}");
    match sig {
        Field::Available(info) => assert!(info.cache_only),
        Field::Unavailable(reason) => panic!("expected signature result struct, got {reason:?}"),
    }

    let counts = inspector.enrichment_call_counts();
    assert_eq!(counts.cmdline, 1);
    assert_eq!(counts.token, 1);
    assert_eq!(counts.modules, 1);
    assert_eq!(counts.network, 1);
    assert_eq!(counts.services, 1);
    assert_eq!(counts.signature, 1);
}

#[test]
fn stale_process_key_with_mismatched_creation_time_is_rejected() {
    let inspector = WindowsInspector::new();
    let records = inspector
        .sample_processes()
        .expect("sample_processes should succeed");
    let self_pid = std::process::id();
    let self_key = records
        .iter()
        .find(|r| r.pid() == self_pid)
        .expect("current process must appear in snapshot")
        .key;

    // Simulate PID reuse: same live PID, different creation timestamp.
    let stale_key = ProcessKey {
        pid: self_key.pid,
        creation_time_ms: Some(
            self_key
                .creation_time_ms
                .unwrap_or(1_000)
                .saturating_sub(60_000),
        ),
    };
    assert_ne!(stale_key, self_key);

    let detail = inspector.quick_detail(&stale_key);
    assert_eq!(
        detail.image_path,
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );
    assert_eq!(
        detail.working_set_bytes,
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );
    assert_eq!(
        detail.user,
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );
    assert_eq!(
        detail.command_line,
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );

    assert_eq!(
        inspector.modules(&stale_key, false),
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );
    assert_eq!(
        inspector.network_endpoints(&stale_key, false),
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );
    assert_eq!(
        inspector.services(&stale_key, false),
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );
    assert_eq!(
        inspector.verify_signature(&stale_key),
        Field::Unavailable(processlens_core::UnavailableReason::ProcessExited)
    );

    // Must not have invoked enrichment collectors against the reused PID.
    assert_eq!(
        inspector.enrichment_call_counts(),
        EnrichmentCallCounts::default()
    );
}

#[test]
fn concurrent_sampling_and_quick_detail_complete_without_deadlock() {
    use std::sync::Arc;
    use std::thread;

    let inspector = Arc::new(WindowsInspector::new());
    let records = inspector
        .sample_processes()
        .expect("baseline sample_processes should succeed");
    let self_pid = std::process::id();
    let self_key = records
        .iter()
        .find(|r| r.pid() == self_pid)
        .expect("self record")
        .key;

    let sampler_insp = Arc::clone(&inspector);
    let handle = thread::spawn(move || {
        for _ in 0..8 {
            let snap = sampler_insp
                .sample_processes()
                .expect("concurrent sample_processes");
            assert!(!snap.is_empty());
        }
    });

    for _ in 0..16 {
        let detail = inspector.quick_detail(&self_key);
        assert_eq!(detail.key, self_key);
        assert!(matches!(detail.working_set_bytes, Field::Available(n) if n > 0));
    }

    handle.join().expect("sampler thread must not panic");
}
