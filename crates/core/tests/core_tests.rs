//! Comprehensive integration tests for `processlens-core`.

use processlens_core::*;
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

struct FixtureFile {
    now_ms: TimestampMs,
    records: Vec<ProcessRecord>,
}

/// Loads a prototype-format fixture JSON from `tests/fixtures/`, normalizing
/// legacy bare-string unavailable reasons (e.g. `"accessDenied"`) into the
/// tagged v0.1.0 format (`{ "reason": "accessDenied" }`) and populating
/// `identityVerified` from `creationTimeMs != null`.
fn load_fixture(name: &str) -> FixtureFile {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        &format!("{name}.json"),
    ]
    .iter()
    .collect();
    let text = std::fs::read_to_string(&path).expect("read fixture file");
    let mut root: Value = serde_json::from_str(&text).expect("parse fixture json");

    let now_ms = root["nowMs"].as_i64().expect("nowMs integer");
    if let Some(records) = root["records"].as_array_mut() {
        for rec in records.iter_mut() {
            let has_ts = !rec["key"]["creationTimeMs"].is_null();
            if rec.get("identityVerified").is_none() {
                rec["identityVerified"] = Value::Bool(has_ts);
            }
            for field_name in [
                "imagePath",
                "privateWorkingSetBytes",
                "workingSetBytes",
                "cpuPercent",
            ] {
                if let Some(field) = rec.get_mut(field_name)
                    && field["status"] == "unavailable"
                    && let Some(reason) = field["value"].as_str()
                {
                    field["value"] = serde_json::json!({ "reason": reason });
                }
            }
        }
    }

    let records: Vec<ProcessRecord> =
        serde_json::from_value(root["records"].clone()).expect("deserialize records");
    FixtureFile { now_ms, records }
}

fn key(pid: u32, creation_time_ms: Option<TimestampMs>) -> ProcessKey {
    ProcessKey {
        pid,
        creation_time_ms,
    }
}

fn make_record(
    pid: u32,
    creation_time_ms: Option<TimestampMs>,
    ppid: u32,
    name: &str,
) -> ProcessRecord {
    ProcessRecord {
        key: key(pid, creation_time_ms),
        ppid,
        name: name.into(),
        image_path: Field::Available(format!("C:\\app\\{name}")),
        private_working_set_bytes: Field::Available(1_048_576),
        working_set_bytes: Field::Available(2_097_152),
        cpu_percent: Field::Available(1.5),
        access: AccessStatus::Accessible,
        identity_verified: creation_time_ms.is_some(),
        thread_count: 2,
    }
}

fn make_detail(focus_key: ProcessKey, observed_at_ms: TimestampMs) -> QuickDetail {
    QuickDetail {
        key: focus_key,
        observed_at_ms,
        image_path: Field::Available("C:\\app\\focus.exe".into()),
        command_line: Field::Available("\"C:\\app\\focus.exe\" --flag".into()),
        user: Field::Available("HOST\\user".into()),
        session_id: Field::Available(1),
        elevation: Field::Available(ElevationLevel::Standard),
        parent_link: None,
        signature: None,
        file_metadata: Field::Unavailable(UnavailableReason::NotCollectedInThisVersion),
        working_set_bytes: Field::Available(2_097_152),
        private_working_set_bytes: Field::Available(1_048_576),
        commit_bytes: Field::Available(4_194_304),
    }
}

fn build_with_default_hubs(
    records: Vec<ProcessRecord>,
    focus_key: ProcessKey,
    observed_at_ms: TimestampMs,
    options: RoadmapOptions,
) -> Result<RoadmapModel, RoadmapError> {
    let detail = make_detail(focus_key, observed_at_ms);
    build_roadmap(RoadmapInputs {
        records,
        focus_key,
        options,
        mode: RoadmapMode::Live,
        observed_at_ms,
        monitoring_started_at_ms: observed_at_ms - 60_000,
        detail,
        modules: Field::Available(ModuleList {
            items: Vec::new(),
            checked_at_ms: observed_at_ms,
            source: "TestModules".into(),
        }),
        endpoints: Field::Available(EndpointList {
            items: Vec::new(),
            checked_at_ms: observed_at_ms,
            source: "TestEndpoints".into(),
        }),
        services: Field::Available(ServiceList {
            items: Vec::new(),
            checked_at_ms: observed_at_ms,
            source: "TestServices".into(),
        }),
    })
}

fn edge_between<'a>(edges: &'a [RoadmapEdge], source: &str, target: &str) -> &'a RoadmapEdge {
    edges
        .iter()
        .find(|e| e.source == source && e.target == target)
        .unwrap_or_else(|| panic!("missing edge {source} -> {target} in {edges:?}"))
}

#[test]
fn simple_chain_fixture() {
    let f = load_fixture("simple_chain");
    let model = build_with_default_hubs(
        f.records,
        key(300, Some(5000)),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();

    assert_eq!(model.focus.id, "300:5000");
    assert_eq!(model.ancestors.len(), 2);
    assert_eq!(model.ancestors[0].id, "200:3000");
    assert_eq!(model.ancestors[1].id, "100:1000");
    assert_eq!(model.total_children_count, 1);
    assert_eq!(model.children[0].id, "400:7000");
    assert!(!model.can_extend_ancestors);

    let e_parent = edge_between(&model.ancestor_edges, "200:3000", "300:5000");
    assert_eq!(e_parent.state, RelationState::ReportedByWindows);
    assert_eq!(e_parent.inference, None);
    assert_eq!(e_parent.evidence.source, PARENT_EVIDENCE_SOURCE);
    assert_eq!(e_parent.evidence.limit, PARENT_EVIDENCE_LIMIT);

    let e_gp = edge_between(&model.ancestor_edges, "100:1000", "200:3000");
    assert_eq!(e_gp.state, RelationState::ReportedByWindows);

    let e_child = edge_between(&model.child_edges, "300:5000", "400:7000");
    assert_eq!(e_child.state, RelationState::ReportedByWindows);

    assert!(model.summary_sentence.contains("leaf.exe"));
    assert!(model.summary_sentence.contains("mid.exe"));
    assert!(model.summary_sentence.contains("1 child process"));
}

#[test]
fn missing_parent_fixture() {
    let f = load_fixture("missing_parent");
    let model = build_with_default_hubs(
        f.records,
        key(500, Some(2000)),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();

    assert_eq!(model.ancestors.len(), 1);
    let ghost = &model.ancestors[0];
    assert_eq!(ghost.kind, NodeKind::MissingParent);
    assert_eq!(ghost.pid, Some(999));
    assert!(ghost.key.is_none());
    assert!(!ghost.is_alive);

    let edge = &model.ancestor_edges[0];
    assert_eq!(edge.source, ghost.id);
    assert_eq!(edge.target, "500:2000");
    assert_eq!(edge.state, RelationState::Inferred);
    assert_eq!(edge.inference, Some(InferenceReason::ParentExited));
    assert!(
        edge.evidence
            .note
            .contains("exited before this observation")
    );
    assert!(model.summary_sentence.contains("already exited"));
}

#[test]
fn pid_reused_fixture_never_links_newer_parent_or_older_child() {
    let f = load_fixture("pid_reused");
    let model = build_with_default_hubs(
        f.records.clone(),
        key(600, Some(2000)),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();

    assert!(model.ancestors.iter().all(|n| n.id != "100:9000"));
    assert!(
        model
            .ancestor_edges
            .iter()
            .all(|e| e.source != "100:9000" && e.target != "100:9000")
    );

    let ghost = &model.ancestors[0];
    assert_eq!(ghost.kind, NodeKind::MissingParent);
    assert_eq!(ghost.pid, Some(100));
    assert!(ghost.label.contains("reused"));
    assert_eq!(
        model.ancestor_edges[0].inference,
        Some(InferenceReason::PidReused)
    );
    assert!(model.summary_sentence.contains("reused"));

    // Focusing the newer PID 100 must NOT list child.exe (started earlier) as its child.
    let newer_model = build_with_default_hubs(
        f.records,
        key(100, Some(9000)),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();
    assert_eq!(newer_model.total_children_count, 0);
    assert!(newer_model.children.is_empty());
    assert!(
        newer_model
            .limits
            .iter()
            .any(|l| l.contains("earlier owner"))
    );
}

#[test]
fn timestamps_close_fixture() {
    let f = load_fixture("timestamps_close");
    let model = build_with_default_hubs(
        f.records,
        key(20, Some(1500)),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();

    let edge = edge_between(&model.ancestor_edges, "10:1000", "20:1500");
    assert_eq!(edge.state, RelationState::Inferred);
    assert_eq!(edge.inference, Some(InferenceReason::TimestampsTooClose));
    assert!(model.summary_sentence.contains("timestamps too close"));
}

#[test]
fn inaccessible_fixture() {
    let f = load_fixture("inaccessible");
    let g_parent = build_with_default_hubs(
        f.records.clone(),
        key(30, Some(1000)),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();
    let e_child = edge_between(&g_parent.child_edges, "30:1000", "31:unknown");
    assert_eq!(e_child.state, RelationState::Inferred);
    assert_eq!(
        e_child.inference,
        Some(InferenceReason::TimestampsUnavailable)
    );

    let g_focus = build_with_default_hubs(
        f.records,
        key(31, None),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();
    assert!(!g_focus.focus.identity_verified);
    assert!(
        g_focus
            .limits
            .iter()
            .any(|l| l.contains("creation time is unavailable"))
    );
    let e_parent = edge_between(&g_focus.ancestor_edges, "30:1000", "31:unknown");
    assert_eq!(e_parent.state, RelationState::Inferred);
    assert_eq!(
        e_parent.inference,
        Some(InferenceReason::TimestampsUnavailable)
    );
}

#[test]
fn terminated_prev_and_next_fixtures() {
    let prev = load_fixture("terminated_prev");
    let next = load_fixture("terminated_next");
    let diff = diff_rows(&prev.records, &next.records);

    assert_eq!(diff.removed.len(), 1);
    assert_eq!(diff.removed[0].id, "702:1500");
    assert_eq!(diff.removed[0].name, "child-old.exe");
    assert_eq!(diff.added.len(), 1);
    assert_eq!(diff.added[0].key, key(703, Some(2500)));
    assert!(diff.topology_changed.is_empty());
    assert!(diff.metrics_updated.is_empty());

    let err = build_with_default_hubs(
        next.records,
        key(702, Some(1500)),
        next.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap_err();
    assert_eq!(err, RoadmapError::FocusNotFound);
}

#[test]
fn cycle_fixture_has_no_duplicate_edges() {
    let f = load_fixture("cycle");
    let model = build_with_default_hubs(
        f.records,
        key(800, Some(1000)),
        f.now_ms,
        RoadmapOptions::default(),
    )
    .unwrap();

    assert!(model.limits.iter().any(|l| l.contains("cycle")));
    assert!(
        model.child_edges.is_empty(),
        "ancestor must not also appear as child"
    );

    let mut seen_edges = HashSet::new();
    for e in model.ancestor_edges.iter().chain(model.child_edges.iter()) {
        assert!(
            seen_edges.insert((&e.source, &e.target)),
            "duplicate edge detected"
        );
    }
    assert_eq!(model.ancestor_edges.len(), 1);
    assert_eq!(model.ancestor_edges[0].state, RelationState::Inferred);
    assert_eq!(
        model.ancestor_edges[0].inference,
        Some(InferenceReason::TimestampsTooClose)
    );
}

#[test]
fn diff_splits_topology_metrics_deadband_and_unverified_keys() {
    let base = make_record(100, Some(1_000), 4, "svc.exe");

    // Identical -> empty diff.
    assert!(diff_rows(std::slice::from_ref(&base), std::slice::from_ref(&base)).is_empty());

    // Jitter strictly below deadbands (CPU < 0.05, mem < 4096 bytes) -> empty diff.
    let mut jitter = base.clone();
    jitter.cpu_percent = Field::Available(1.54);
    jitter.private_working_set_bytes = Field::Available(1_048_576 + 4095);
    jitter.working_set_bytes = Field::Available(2_097_152 + 100);
    assert!(diff_rows(std::slice::from_ref(&base), &[jitter]).is_empty());

    // CPU change >= 0.05 -> metrics_updated ONLY (never topology_changed).
    // (1.56 avoids binary32 rounding where 1.55_f32 - 1.5_f32 == 0.049999952.)
    let mut cpu_bump = base.clone();
    cpu_bump.cpu_percent = Field::Available(1.56);
    let d_cpu = diff_rows(std::slice::from_ref(&base), &[cpu_bump]);
    assert!(d_cpu.topology_changed.is_empty());
    assert_eq!(d_cpu.metrics_updated.len(), 1);
    assert_eq!(d_cpu.metrics_updated[0].id, "100:1000");

    // Memory change >= 4096 -> metrics_updated ONLY.
    let mut mem_bump = base.clone();
    mem_bump.private_working_set_bytes = Field::Available(1_048_576 + 4096);
    let d_mem = diff_rows(std::slice::from_ref(&base), &[mem_bump]);
    assert!(d_mem.topology_changed.is_empty());
    assert_eq!(d_mem.metrics_updated.len(), 1);

    // Availability transition -> metrics_updated ONLY.
    let mut avail_change = base.clone();
    avail_change.cpu_percent = Field::Unavailable(UnavailableReason::AccessDenied);
    let d_avail = diff_rows(std::slice::from_ref(&base), &[avail_change]);
    assert!(d_avail.topology_changed.is_empty());
    assert_eq!(d_avail.metrics_updated.len(), 1);

    // Thread count change -> metrics_updated ONLY.
    let mut thread_bump = base.clone();
    thread_bump.thread_count = 3;
    let d_thr = diff_rows(std::slice::from_ref(&base), &[thread_bump]);
    assert!(d_thr.topology_changed.is_empty());
    assert_eq!(d_thr.metrics_updated.len(), 1);

    // Topology changes (name, ppid, access, identity_verified, image_path) -> topology_changed.
    let mut topo = base.clone();
    topo.image_path = Field::Available("C:\\other\\svc.exe".into());
    let d_topo = diff_rows(std::slice::from_ref(&base), &[topo]);
    assert_eq!(d_topo.topology_changed.len(), 1);
    assert!(d_topo.metrics_updated.is_empty());

    // PID reuse with verified keys -> removed + added.
    let reused = make_record(100, Some(9_000), 4, "other.exe");
    let d_reuse = diff_rows(std::slice::from_ref(&base), &[reused]);
    assert_eq!(d_reuse.removed.len(), 1);
    assert_eq!(d_reuse.added.len(), 1);
    assert!(d_reuse.topology_changed.is_empty());

    // Unverified key with name or PPID change -> removed + added (never merged).
    let unv_old = make_record(200, None, 10, "old-prot.exe");
    let unv_new_name = make_record(200, None, 10, "new-prot.exe");
    let d_unv_name = diff_rows(std::slice::from_ref(&unv_old), &[unv_new_name]);
    assert_eq!(d_unv_name.removed.len(), 1);
    assert_eq!(d_unv_name.added.len(), 1);
    assert!(d_unv_name.topology_changed.is_empty());

    let unv_new_ppid = make_record(200, None, 20, "old-prot.exe");
    let d_unv_ppid = diff_rows(std::slice::from_ref(&unv_old), &[unv_new_ppid]);
    assert_eq!(d_unv_ppid.removed.len(), 1);
    assert_eq!(d_unv_ppid.added.len(), 1);
    assert!(d_unv_ppid.topology_changed.is_empty());
}

#[test]
fn cpu_tracker_only_tracks_verified_keys_and_prunes() {
    let mut tracker = CpuTracker::new();
    let unverified = key(42, None);
    assert_eq!(
        tracker.update(unverified, 1_000, 1_000, 4),
        Field::Unavailable(UnavailableReason::AccessDenied)
    );
    assert!(tracker.is_empty());

    let k1 = key(42, Some(100));
    let k2 = key(42, Some(200));
    assert_eq!(
        tracker.update(k1, 5_000_000, 1_000, 4),
        Field::Unavailable(UnavailableReason::AwaitingNextSample)
    );
    // 500_000 ticks = 50 ms CPU over 1000 ms wall on 4 cores = 1.25%.
    match tracker.update(k1, 5_500_000, 2_000, 4) {
        Field::Available(pct) => assert!((pct - 1.25).abs() < 0.001, "got {pct}"),
        other => panic!("unexpected {other:?}"),
    }

    // Same wall time preserves baseline.
    assert_eq!(
        tracker.update(k1, 5_600_000, 2_000, 4),
        Field::Unavailable(UnavailableReason::AwaitingNextSample)
    );
    match tracker.update(k1, 6_000_000, 3_000, 4) {
        Field::Available(pct) => assert!((pct - 1.25).abs() < 0.001, "got {pct}"),
        other => panic!("unexpected {other:?}"),
    }

    // Reused PID restarts at AwaitingNextSample.
    assert_eq!(
        tracker.update(k2, 100, 3_500, 4),
        Field::Unavailable(UnavailableReason::AwaitingNextSample)
    );
    assert_eq!(tracker.len(), 2);

    let mut live = BTreeSet::new();
    live.insert(k2);
    tracker.retain_keys(&live);
    assert_eq!(tracker.len(), 1);
}

#[test]
fn hub_states_observed_none_observed_and_not_visible() {
    let focus_key = key(50, Some(1_000));
    let records = vec![make_record(50, Some(1_000), 0, "app.exe")];
    let now = 10_000;

    let modules = (0..15)
        .map(|i| ModuleEntry {
            name: format!("m{i}.dll"),
            path: format!("C:\\Windows\\m{i}.dll"),
            base_address: 0x1000 * (i as u64 + 1),
            size_bytes: 4096,
            company_name: None,
        })
        .collect();

    let model = build_roadmap(RoadmapInputs {
        records,
        focus_key,
        options: RoadmapOptions::default(),
        mode: RoadmapMode::Historical,
        observed_at_ms: now,
        monitoring_started_at_ms: now - 5_000,
        detail: make_detail(focus_key, now),
        modules: Field::Available(ModuleList {
            items: modules,
            checked_at_ms: now,
            source: "ModulesSrc".into(),
        }),
        endpoints: Field::Available(EndpointList {
            items: Vec::new(),
            checked_at_ms: now,
            source: "NetSrc".into(),
        }),
        services: Field::Unavailable(UnavailableReason::RequiresAdmin),
    })
    .unwrap();

    assert_eq!(model.modules_hub.state, HubState::Observed);
    assert_eq!(
        model.modules_hub.edge_state,
        RelationState::ReportedByWindows
    );
    assert_eq!(model.modules_hub.count, 15);
    assert_eq!(model.modules_hub.preview_items.len(), MAX_HUB_PREVIEW_ITEMS);
    assert_eq!(model.modules_hub.items.len(), 15);

    assert_eq!(model.network_hub.state, HubState::NoneObserved);
    assert_eq!(
        model.network_hub.edge_state,
        RelationState::ReportedByWindows
    );
    assert_eq!(model.network_hub.count, 0);
    assert!(model.network_hub.preview_items.is_empty());

    assert_eq!(model.services_hub.state, HubState::NotVisible);
    assert_eq!(model.services_hub.edge_state, RelationState::Unavailable);
    assert_eq!(
        model.services_hub.unavailable_reason,
        Some(UnavailableReason::RequiresAdmin)
    );
    assert!(model.services_hub.items.is_empty());

    assert!(model.summary_sentence.contains("15 modules"));
    assert!(
        model
            .summary_sentence
            .contains("no network endpoints observed")
    );
    assert!(model.summary_sentence.contains("services not visible"));
    assert!(model.limits.iter().any(|l| l.contains("Historical")));
}

#[test]
fn caps_and_extend_ancestors_and_mock_large_fixture() {
    // Chain of 8 ancestors -> default depth 5 sets can_extend_ancestors = true.
    let mut chain = Vec::new();
    for i in 0..9u32 {
        let ppid = if i == 0 { 0 } else { 100 + i - 1 };
        chain.push(make_record(
            100 + i,
            Some(1_000 + i as i64 * 5_000),
            ppid,
            &format!("p{i}.exe"),
        ));
    }
    let focus_chain = key(108, Some(1_000 + 8 * 5_000));
    let m_chain = build_with_default_hubs(
        chain.clone(),
        focus_chain,
        200_000,
        RoadmapOptions::default(),
    )
    .unwrap();
    assert_eq!(m_chain.ancestors.len(), 5);
    assert!(m_chain.can_extend_ancestors);

    let m_extended = build_with_default_hubs(
        chain,
        focus_chain,
        200_000,
        RoadmapOptions {
            ancestor_depth: 10,
            max_children: 8,
        },
    )
    .unwrap();
    assert_eq!(m_extended.ancestors.len(), 8);
    assert!(!m_extended.can_extend_ancestors);

    // sanitized() clamps bounds to depth 1..=32, children 1..=24.
    let low = RoadmapOptions {
        ancestor_depth: 0,
        max_children: 0,
    }
    .sanitized();
    assert_eq!(low.ancestor_depth, 1);
    assert_eq!(low.max_children, 1);

    let high = RoadmapOptions {
        ancestor_depth: 999,
        max_children: 999,
    }
    .sanitized();
    assert_eq!(high.ancestor_depth, 32);
    assert_eq!(high.max_children, 24);

    // Large synthetic fixture: 1,000 processes, 250 children, 1,234 modules, 300 endpoints.
    let now = 5_000_000;
    let (mock, focus_key) = MockInspector::large_synthetic_fixture(now);
    let records = mock.sample_processes().unwrap();
    assert_eq!(records.len(), 1_000);

    let model = build_roadmap(RoadmapInputs {
        records,
        focus_key,
        options: RoadmapOptions::default(),
        mode: RoadmapMode::Live,
        observed_at_ms: now,
        monitoring_started_at_ms: now - 10_000,
        detail: mock.quick_detail(&focus_key),
        modules: mock.modules(&focus_key, false),
        endpoints: mock.network_endpoints(&focus_key, false),
        services: mock.services(&focus_key, false),
    })
    .unwrap();

    assert_eq!(model.total_children_count, 250);
    assert_eq!(model.children.len(), DEFAULT_MAX_CHILDREN);
    assert_eq!(model.overflow_children.len(), 242);
    assert_eq!(model.modules_hub.count, 1_234);
    assert_eq!(model.modules_hub.preview_items.len(), MAX_HUB_PREVIEW_ITEMS);
    assert_eq!(model.network_hub.count, 300);
    assert_eq!(model.network_hub.preview_items.len(), MAX_HUB_PREVIEW_ITEMS);
    assert_eq!(model.services_hub.count, 1);
    assert!(model.limits.iter().any(|l| l.contains("Showing 8 of 250")));
}

#[test]
fn canonical_serde_shapes_and_helpers() {
    let available: Field<u32> = Field::Available(42);
    assert!(available.is_available());
    assert_eq!(available.as_ref(), Field::Available(&42));
    assert_eq!(available.clone().map(|v| v + 1), Field::Available(43));
    assert_eq!(available.clone().ok(), Some(42));
    let avail_json = serde_json::to_value(&available).unwrap();
    assert_eq!(
        avail_json,
        serde_json::json!({ "status": "available", "value": 42 })
    );

    let unavail: Field<u32> = Field::Unavailable(UnavailableReason::OsError(5));
    assert!(!unavail.is_available());
    assert_eq!(unavail.clone().ok(), None);
    assert_eq!(UnavailableReason::OsError(5).technical_code(), Some(5));
    assert_eq!(UnavailableReason::AccessDenied.technical_code(), None);
    let unavail_json = serde_json::to_value(&unavail).unwrap();
    assert_eq!(
        unavail_json,
        serde_json::json!({
            "status": "unavailable",
            "value": { "reason": "osError", "code": 5 }
        })
    );

    assert_eq!(
        RelationState::ReportedByWindows.label(),
        "Reported by Windows"
    );
    assert_eq!(RelationState::Inferred.label(), "Inferred");
    assert_eq!(RelationState::Unavailable.label(), "Unavailable");
    assert_eq!(
        InferenceReason::CycleDetected.short_label(),
        "cycle detected"
    );
    assert_eq!(
        InferenceReason::StaleObservation.short_label(),
        "stale observation"
    );

    assert_eq!(cpu_percent(10_000_000, 1_000, 4), Some(25.0));
    assert_eq!(cpu_percent(10_000_000, 0, 4), None);
    assert_eq!(cpu_percent(10_000_000, 1_000, 0), None);
}

#[test]
fn project_explorer_rows_handles_deep_chain_without_stack_overflow() {
    use std::collections::BTreeMap;

    const CHAIN_LEN: u32 = 10_000;
    let mut by_id = BTreeMap::new();
    for i in 1..=CHAIN_LEN {
        let ppid = if i == 1 { 0 } else { i - 1 };
        let rec = make_record(i, Some(i64::from(i) * 10), ppid, &format!("p{i:05}.exe"));
        by_id.insert(rec.key.id(), rec);
    }

    let (rows, counts) = project_explorer_rows(
        &by_id,
        "",
        QuickFilter::All,
        true,
        SortColumn::Pid,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert_eq!(counts.total_count, CHAIN_LEN as usize);
    assert_eq!(rows.len(), CHAIN_LEN as usize);

    for (idx, row) in rows.iter().enumerate() {
        match row {
            TableDisplayRow::Process {
                depth,
                has_children,
                record,
                ..
            } => {
                let expected_pid = (idx + 1) as u32;
                let expected_depth = idx.min(10);
                assert_eq!(record.pid(), expected_pid);
                assert_eq!(*depth, expected_depth);
                assert_eq!(*has_children, expected_pid < CHAIN_LEN);
            }
            TableDisplayRow::Group { .. } => panic!("unexpected group row in deep linear chain"),
        }
    }
}

#[test]
fn project_explorer_rows_handles_small_and_deep_cycles_iteratively() {
    use std::collections::BTreeMap;

    // 1. Small 3-node cycle (10 -> 20 -> 30 -> 10).
    let mut small = BTreeMap::new();
    for (pid, ppid) in [(10, 30), (20, 10), (30, 20)] {
        let rec = make_record(pid, Some(100), ppid, &format!("c{pid}.exe"));
        small.insert(rec.key.id(), rec);
    }
    let (small_rows, _) = project_explorer_rows(
        &small,
        "",
        QuickFilter::All,
        true,
        SortColumn::Pid,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert!(matches!(
        &small_rows[0],
        TableDisplayRow::Group { id, count, .. } if id == ORPHAN_GROUP_ID && *count == 3
    ));
    let small_pids: HashSet<u32> = small_rows
        .iter()
        .filter_map(|r| match r {
            TableDisplayRow::Process { record, .. } => Some(record.pid()),
            TableDisplayRow::Group { .. } => None,
        })
        .collect();
    assert_eq!(small_pids, HashSet::from([10, 20, 30]));
    assert_eq!(small_rows.len(), 4);

    // 2. Deep 2,000-node cycle.
    const CYCLE_LEN: u32 = 2_000;
    let mut deep = BTreeMap::new();
    for i in 1..=CYCLE_LEN {
        let ppid = if i == 1 { CYCLE_LEN } else { i - 1 };
        let rec = make_record(i, Some(500), ppid, &format!("cyc{i:04}.exe"));
        deep.insert(rec.key.id(), rec);
    }
    let (deep_rows, deep_counts) = project_explorer_rows(
        &deep,
        "",
        QuickFilter::All,
        true,
        SortColumn::Pid,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert_eq!(deep_counts.total_count, CYCLE_LEN as usize);
    assert_eq!(deep_rows.len(), CYCLE_LEN as usize + 1);
    assert!(matches!(
        &deep_rows[0],
        TableDisplayRow::Group { id, count, .. } if id == ORPHAN_GROUP_ID && *count == CYCLE_LEN as usize
    ));
    let mut seen_pids = HashSet::with_capacity(CYCLE_LEN as usize);
    for row in &deep_rows[1..] {
        match row {
            TableDisplayRow::Process { record, depth, .. } => {
                assert!(
                    seen_pids.insert(record.pid()),
                    "duplicate pid {}",
                    record.pid()
                );
                assert!(*depth <= 10);
            }
            TableDisplayRow::Group { .. } => panic!("unexpected extra group row"),
        }
    }
    assert_eq!(seen_pids.len(), CYCLE_LEN as usize);
}
