use processlens_core::{
    AppSettings, DensitySetting, ElevationLevel, Evidence, Field, FileMetadata, GraphLayoutMode,
    HubKind, HubPreviewItem, HubState, InferenceReason, LaunchFacts, LayoutEdge, LayoutFilters,
    LayoutNode, LayoutNodeKind, LayoutOptions, LayoutRegion, LayoutResult, MAX_ANCESTOR_DEPTH,
    MAX_REFRESH_INTERVAL_MS, MIN_ANCESTOR_DEPTH, MIN_REFRESH_INTERVAL_MS, ModuleEntry,
    NetworkEndpoint, NodeKind, NodeRole, ProcessKey, RelationState, ResourceHub, RoadmapEdge,
    RoadmapMode, RoadmapModel, RoadmapNode, SensitiveKind, ServiceEntry, SettingsError,
    SignatureStatus, ThemeSetting, UnavailableReason, build_relationship_graph,
    compute_relationship_highlight, elevation_label, format_base_address, format_bytes, format_cpu,
    inference_label, layout_constants, layout_roadmap, mask_sensitive, resolve_highlight_anchor,
    signature_status_label, state_label, unavailable_text,
};
use std::collections::BTreeSet;

const SETTINGS_V012_FIXTURE: &str = include_str!("fixtures/settings_v012.json");

#[test]
fn settings_v012_fixture_round_trip() {
    let parsed: AppSettings =
        serde_json::from_str(SETTINGS_V012_FIXTURE).expect("fixture should deserialize");
    assert_eq!(parsed, AppSettings::default());
    assert_eq!(parsed.theme, ThemeSetting::Dark);
    assert_eq!(parsed.density, DensitySetting::Compact);
    assert!(!parsed.reduce_motion);
    assert_eq!(parsed.refresh_interval_ms, Some(1_000));
    assert!(!parsed.start_paused);
    assert_eq!(parsed.ancestor_depth, 5);
    assert!(parsed.show_exited_children);
    assert!(!parsed.hide_sensitive_values);
    assert_eq!(parsed.validate(), Ok(()));

    let expected_json: serde_json::Value =
        serde_json::from_str(SETTINGS_V012_FIXTURE).expect("fixture is valid json");
    let reserialized = serde_json::to_value(&parsed).expect("settings should serialize");
    assert_eq!(reserialized, expected_json);
}

#[test]
fn settings_custom_interval_and_unknown_keys() {
    let json = r#"{
        "theme": "system",
        "density": "comfortable",
        "reduceMotion": true,
        "refreshIntervalMs": 10000,
        "startPaused": true,
        "ancestorDepth": 8,
        "hideSensitiveValues": true,
        "futureFlag": true
    }"#;

    let parsed: AppSettings = serde_json::from_str(json).expect("should ignore unknown keys");
    assert_eq!(parsed.theme, ThemeSetting::System);
    assert_eq!(parsed.density, DensitySetting::Comfortable);
    assert!(parsed.reduce_motion);
    assert_eq!(parsed.refresh_interval_ms, Some(10_000));
    assert!(parsed.start_paused);
    assert_eq!(parsed.ancestor_depth, 8);
    assert!(parsed.show_exited_children);
    assert!(parsed.hide_sensitive_values);
    assert_eq!(parsed.validate(), Ok(()));
}

#[test]
fn settings_validation_rejects_out_of_bounds() {
    let too_fast = AppSettings {
        refresh_interval_ms: Some(100),
        ..AppSettings::default()
    };
    assert_eq!(
        too_fast.validate(),
        Err(SettingsError::InvalidInterval(100))
    );

    let too_slow = AppSettings {
        refresh_interval_ms: Some(999_999),
        ..AppSettings::default()
    };
    assert_eq!(
        too_slow.validate(),
        Err(SettingsError::InvalidInterval(999_999))
    );

    let depth_too_low = AppSettings {
        ancestor_depth: 1,
        ..AppSettings::default()
    };
    assert_eq!(
        depth_too_low.validate(),
        Err(SettingsError::InvalidAncestorDepth(1))
    );

    let depth_too_high = AppSettings {
        ancestor_depth: 50,
        ..AppSettings::default()
    };
    assert_eq!(
        depth_too_high.validate(),
        Err(SettingsError::InvalidAncestorDepth(50))
    );

    let paused = AppSettings {
        refresh_interval_ms: None,
        ..AppSettings::default()
    };
    assert_eq!(paused.validate(), Ok(()));

    for ms in [MIN_REFRESH_INTERVAL_MS, MAX_REFRESH_INTERVAL_MS] {
        let valid = AppSettings {
            refresh_interval_ms: Some(ms),
            ..AppSettings::default()
        };
        assert_eq!(valid.validate(), Ok(()));
    }

    for depth in MIN_ANCESTOR_DEPTH..=MAX_ANCESTOR_DEPTH {
        let valid = AppSettings {
            ancestor_depth: depth,
            ..AppSettings::default()
        };
        assert_eq!(valid.validate(), Ok(()));
    }
}

#[test]
fn mask_sensitive_matches_v012() {
    assert_eq!(
        mask_sensitive("CORP\\alice", SensitiveKind::User, true),
        "[hidden user]"
    );
    assert_eq!(
        mask_sensitive("C:\\Users\\Alice\\app.exe", SensitiveKind::Path, true),
        "…\\app.exe"
    );
    assert_eq!(mask_sensitive("/a/b/c", SensitiveKind::Path, true), "…\\c");
    assert_eq!(
        mask_sensitive("app.exe --token=secret", SensitiveKind::Command, true),
        "[hidden — Hide sensitive values is on]"
    );
    assert_eq!(mask_sensitive("", SensitiveKind::User, true), "");
    assert_eq!(mask_sensitive("", SensitiveKind::Path, true), "");
    assert_eq!(mask_sensitive("", SensitiveKind::Command, true), "");
    assert_eq!(
        mask_sensitive("C:\\Users\\Alice\\app.exe", SensitiveKind::Path, false),
        "C:\\Users\\Alice\\app.exe"
    );
    assert_eq!(
        mask_sensitive("app.exe --token=secret", SensitiveKind::Command, false),
        "app.exe --token=secret"
    );
    assert_eq!(
        mask_sensitive("CORP\\alice", SensitiveKind::User, false),
        "CORP\\alice"
    );
}

#[test]
fn format_helpers_match_ui_types_ts() {
    assert_eq!(format_bytes(None), "—");
    assert_eq!(format_bytes(Some(512)), "512 B");
    assert_eq!(format_bytes(Some(2_048)), "2 KB");
    assert_eq!(format_bytes(Some(50 * 1024 * 1024)), "50.0 MB");
    assert_eq!(format_bytes(Some(200 * 1024 * 1024)), "200 MB");
    assert_eq!(format_bytes(Some(2 * 1024 * 1024 * 1024)), "2.00 GB");

    assert_eq!(format_cpu(None), "—");
    assert_eq!(format_cpu(Some(0.04)), "0.0%");
    assert_eq!(format_cpu(Some(12.34)), "12.3%");
    assert_eq!(format_cpu(Some(140.0)), "100%");
    assert_eq!(format_cpu(Some(-1.0)), "—");
    assert_eq!(format_cpu(Some(f32::NAN)), "—");
    assert_eq!(format_cpu(Some(f32::INFINITY)), "—");

    assert_eq!(format_base_address(0x1400), "0x000000001400");

    assert_eq!(
        unavailable_text(&UnavailableReason::AccessDenied),
        "Not visible — access denied"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::ProtectedProcess),
        "Not visible — protected process"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::ProcessExited),
        "Process exited"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::RequiresAdmin),
        "Requires administrator"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::AwaitingNextSample),
        "Awaiting next sample"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::NotCollectedInThisVersion),
        "Not collected in this version"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::NotSupportedOnThisSystem),
        "Not supported on this system"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::MonitoringDisabled),
        "Monitoring paused"
    );
    assert_eq!(unavailable_text(&UnavailableReason::Timeout), "Timed out");
    assert_eq!(
        unavailable_text(&UnavailableReason::ChainNotCached),
        "Certificate chain not cached offline"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::OsError(5)),
        "Not visible — OS error (5)"
    );

    assert_eq!(
        inference_label(InferenceReason::ParentExited),
        "parent exited"
    );
    assert_eq!(
        inference_label(InferenceReason::PidReused),
        "PID was reused"
    );
    assert_eq!(
        inference_label(InferenceReason::TimestampsTooClose),
        "timestamps too close"
    );
    assert_eq!(
        inference_label(InferenceReason::TimestampsUnavailable),
        "start times unavailable"
    );
    assert_eq!(
        inference_label(InferenceReason::CycleDetected),
        "cycle detected"
    );
    assert_eq!(
        inference_label(InferenceReason::StaleObservation),
        "stale observation"
    );

    assert_eq!(
        state_label(RelationState::ReportedByWindows, None),
        "Reported by Windows"
    );
    assert_eq!(
        state_label(
            RelationState::Inferred,
            Some(InferenceReason::TimestampsUnavailable)
        ),
        "Inferred — start times unavailable"
    );
    assert_eq!(state_label(RelationState::Inferred, None), "Inferred");
    assert_eq!(state_label(RelationState::Unavailable, None), "Not visible");

    assert_eq!(elevation_label(ElevationLevel::Limited), "Limited");
    assert_eq!(elevation_label(ElevationLevel::Standard), "Standard");
    assert_eq!(
        elevation_label(ElevationLevel::Elevated),
        "Elevated (admin)"
    );
    assert_eq!(elevation_label(ElevationLevel::System), "System");
    assert_eq!(elevation_label(ElevationLevel::Unknown), "Unknown");

    assert_eq!(
        signature_status_label(SignatureStatus::EmbeddedVerified),
        "Signed (embedded)"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::NoEmbeddedSignature),
        "No embedded signature"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::UntrustedChain),
        "Untrusted certificate chain"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::Invalid),
        "Signature invalid"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::ChainNotCached),
        "Could not verify offline"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::Unavailable),
        "Not visible — file unreadable"
    );
}

// ---------------------------------------------------------------------------
// Task 2: Deterministic Graph Layout & Relationship Highlighting
// ---------------------------------------------------------------------------

fn test_evidence() -> Evidence {
    Evidence {
        source: "test".to_string(),
        observed_at_ms: 1000,
        note: "test".to_string(),
        limit: "test limit".to_string(),
        technical_detail: None,
    }
}

fn make_roadmap_node(id: &str, label: &str, role: NodeRole) -> RoadmapNode {
    let pid = id
        .split(':')
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .unwrap_or(100);
    RoadmapNode {
        id: id.to_string(),
        kind: if role == NodeRole::Hub {
            NodeKind::ResourceHub
        } else {
            NodeKind::Process
        },
        role,
        key: Some(ProcessKey {
            pid,
            creation_time_ms: Some(1000),
        }),
        pid: Some(pid),
        label: label.to_string(),
        subtitle: format!("PID {id}"),
        access: None,
        identity_verified: true,
        is_alive: true,
        exited_at_ms: None,
        state: RelationState::ReportedByWindows,
        inference: None,
        evidence: test_evidence(),
    }
}

fn make_roadmap_edge(id: &str, source: &str, target: &str) -> RoadmapEdge {
    RoadmapEdge {
        id: id.to_string(),
        source: source.to_string(),
        target: target.to_string(),
        state: RelationState::ReportedByWindows,
        inference: None,
        label: "Reported".to_string(),
        evidence: test_evidence(),
    }
}

fn make_layout_test_model(child_count: usize, mod_item_count: usize) -> RoadmapModel {
    let all_children: Vec<RoadmapNode> = (0..child_count)
        .map(|i| {
            make_roadmap_node(
                &format!("{}:1000", 200 + i),
                &format!("child-{i}.exe"),
                NodeRole::Child,
            )
        })
        .collect();
    let visible_children: Vec<RoadmapNode> = all_children.iter().take(8).cloned().collect();
    let overflow_children: Vec<RoadmapNode> = all_children.iter().skip(8).cloned().collect();
    let child_edges: Vec<RoadmapEdge> = visible_children
        .iter()
        .map(|c| RoadmapEdge {
            id: format!("ec:{}", c.id),
            source: "100:1000".to_string(),
            target: c.id.clone(),
            state: RelationState::ReportedByWindows,
            inference: None,
            label: "Reported child".to_string(),
            evidence: test_evidence(),
        })
        .collect();
    let preview_items: Vec<HubPreviewItem> = (0..mod_item_count.min(14))
        .map(|i| HubPreviewItem {
            id: format!("mod:{i}"),
            primary: format!("lib{i}.dll"),
            secondary: Some("Test Corp".to_string()),
        })
        .collect();

    RoadmapModel {
        mode: RoadmapMode::Live,
        generated_at_ms: 1000,
        monitoring_started_at_ms: 500,
        summary_sentence: "summary".to_string(),
        focus: make_roadmap_node("100:1000", "focus.exe", NodeRole::Focus),
        launch_facts: LaunchFacts {
            image_path: Field::Available("C:\\focus.exe".to_string()),
            command_line: Field::Available("focus.exe".to_string()),
            user: Field::Available("alice".to_string()),
            session_id: Field::Available(1),
            start_time_ms: Field::Available(1000),
            elevation: Field::Available(ElevationLevel::Standard),
            signature: None,
            file_metadata: Field::Available(FileMetadata {
                company_name: Some("Test".to_string()),
                product_name: Some("Test".to_string()),
                file_description: Some("Test".to_string()),
                file_version: Some("1.0".to_string()),
            }),
        },
        ancestors: vec![
            make_roadmap_node("50:900", "pwsh.exe", NodeRole::Ancestor),
            make_roadmap_node("10:800", "explorer.exe", NodeRole::Ancestor),
        ],
        ancestor_edges: vec![
            make_roadmap_edge("e1", "50:900", "100:1000"),
            make_roadmap_edge("e2", "10:800", "50:900"),
        ],
        children: visible_children,
        child_edges,
        total_children_count: child_count,
        overflow_children,
        modules_hub: ResourceHub::<ModuleEntry> {
            id: "hub:modules:100:1000".to_string(),
            kind: HubKind::Modules,
            label: "Modules".to_string(),
            state: HubState::Observed,
            unavailable_reason: None,
            count: mod_item_count,
            checked_at_ms: 1000,
            preview_items,
            items: Vec::new(),
            edge_state: RelationState::ReportedByWindows,
            evidence: test_evidence(),
        },
        network_hub: ResourceHub::<NetworkEndpoint> {
            id: "hub:network:100:1000".to_string(),
            kind: HubKind::Network,
            label: "Network".to_string(),
            state: HubState::NoneObserved,
            unavailable_reason: None,
            count: 0,
            checked_at_ms: 1000,
            preview_items: Vec::new(),
            items: Vec::new(),
            edge_state: RelationState::ReportedByWindows,
            evidence: test_evidence(),
        },
        services_hub: ResourceHub::<ServiceEntry> {
            id: "hub:services:100:1000".to_string(),
            kind: HubKind::Services,
            label: "Services".to_string(),
            state: HubState::NoneObserved,
            unavailable_reason: None,
            count: 0,
            checked_at_ms: 1000,
            preview_items: Vec::new(),
            items: Vec::new(),
            edge_state: RelationState::ReportedByWindows,
            evidence: test_evidence(),
        },
        limits: Vec::new(),
        can_extend_ancestors: false,
    }
}

#[derive(Clone, Copy)]
enum TestHubKey {
    Modules,
    Network,
    Services,
}

fn with_hub_items(mut model: RoadmapModel, hub_key: TestHubKey, count: usize) -> RoadmapModel {
    let prefix = match hub_key {
        TestHubKey::Modules => "modulesHub",
        TestHubKey::Network => "networkHub",
        TestHubKey::Services => "servicesHub",
    };
    let preview_items: Vec<HubPreviewItem> = (0..count.min(14))
        .map(|i| HubPreviewItem {
            id: format!("{prefix}:item:{i}"),
            primary: format!("{prefix}-{i}.dll"),
            secondary: Some("Test Corp".to_string()),
        })
        .collect();
    let state = if count > 0 {
        HubState::Observed
    } else {
        HubState::NoneObserved
    };
    match hub_key {
        TestHubKey::Modules => {
            model.modules_hub.state = state;
            model.modules_hub.count = count;
            model.modules_hub.preview_items = preview_items;
            model.modules_hub.items.clear();
        }
        TestHubKey::Network => {
            model.network_hub.state = state;
            model.network_hub.count = count;
            model.network_hub.preview_items = preview_items;
            model.network_hub.items.clear();
        }
        TestHubKey::Services => {
            model.services_hub.state = state;
            model.services_hub.count = count;
            model.services_hub.preview_items = preview_items;
            model.services_hub.items.clear();
        }
    }
    model
}

fn nodes_overlap(a: &LayoutNode, b: &LayoutNode) -> bool {
    let ax1 = a.x - a.width / 2.0;
    let ax2 = a.x + a.width / 2.0;
    let ay1 = a.y - a.height / 2.0;
    let ay2 = a.y + a.height / 2.0;
    let bx1 = b.x - b.width / 2.0;
    let bx2 = b.x + b.width / 2.0;
    let by1 = b.y - b.height / 2.0;
    let by2 = b.y + b.height / 2.0;
    ax1 < bx2 && ax2 > bx1 && ay1 < by2 && ay2 > by1
}

fn assert_no_overlaps(nodes: &[LayoutNode], context: &str) {
    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            assert!(
                !nodes_overlap(&nodes[i], &nodes[j]),
                "{context}: overlap between {} and {}",
                nodes[i].id,
                nodes[j].id
            );
        }
    }
}

fn find_node<'a>(result: &'a LayoutResult, id: &str) -> &'a LayoutNode {
    result
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("node {id} not found"))
}

fn assert_close(actual: f64, expected: f64, context: &str) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "{context}: expected {expected}, got {actual}"
    );
}

#[test]
fn layout_is_strictly_deterministic_across_repeated_runs() {
    let model = make_layout_test_model(5, 15);
    let options = LayoutOptions::default();
    let a = layout_roadmap(&model, &options);
    let b = layout_roadmap(&model, &options);
    assert_eq!(a, b);
}

#[test]
fn layout_produces_zero_overlapping_nodes_including_expanded_hub() {
    let model = make_layout_test_model(11, 15);
    let options = LayoutOptions {
        expanded_hubs: BTreeSet::from(["hub:modules:100:1000".to_string()]),
        ..LayoutOptions::default()
    };
    let result = layout_roadmap(&model, &options);
    assert_no_overlaps(&result.nodes, "expanded modules hub");
}

#[test]
fn layout_preserves_existing_child_coordinates_when_child_appended() {
    let before = layout_roadmap(&make_layout_test_model(3, 15), &LayoutOptions::default());
    let after = layout_roadmap(&make_layout_test_model(4, 15), &LayoutOptions::default());
    for i in 0..3 {
        let id = format!("{}:1000", 200 + i);
        let prev = find_node(&before, &id);
        let next = find_node(&after, &id);
        assert_eq!(next.x, prev.x);
        assert_eq!(next.y, prev.y);
    }
}

#[test]
fn layout_enforces_max_8_visible_children_overflow_node_and_12_hub_items() {
    let model = make_layout_test_model(12, 20);
    let options = LayoutOptions {
        expanded_hubs: BTreeSet::from(["hub:modules:100:1000".to_string()]),
        ..LayoutOptions::default()
    };
    let result = layout_roadmap(&model, &options);
    let child_nodes: Vec<&LayoutNode> = result
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutNodeKind::Child)
        .collect();
    let overflow_nodes: Vec<&LayoutNode> = result
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutNodeKind::Overflow)
        .collect();
    let item_nodes: Vec<&LayoutNode> = result
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutNodeKind::HubItem)
        .collect();

    assert_eq!(child_nodes.len(), layout_constants::MAX_VISIBLE_CHILDREN);
    assert_eq!(overflow_nodes.len(), 1);
    assert_eq!(overflow_nodes[0].id, "overflow:100:1000");
    assert_eq!(overflow_nodes[0].label, "+4 more");
    assert_eq!(overflow_nodes[0].subtitle, "12 total children");
    assert!(
        result
            .edges
            .iter()
            .any(|e| e.id == "edge:100:1000->overflow:100:1000" && e.target == "overflow:100:1000")
    );
    assert_eq!(item_nodes.len(), layout_constants::MAX_HUB_ITEMS);
}

#[test]
fn layout_places_expanded_hub_items_strictly_right_of_parent_hub() {
    let model = make_layout_test_model(2, 6);
    let options = LayoutOptions {
        expanded_hubs: BTreeSet::from(["hub:modules:100:1000".to_string()]),
        ..LayoutOptions::default()
    };
    let result = layout_roadmap(&model, &options);
    let hub = find_node(&result, "hub:modules:100:1000");
    let items: Vec<&LayoutNode> = result
        .nodes
        .iter()
        .filter(|n| n.parent_hub_id.as_deref() == Some(hub.id.as_str()))
        .collect();
    assert_eq!(items.len(), 6);
    for item in items {
        assert!(item.x - item.width / 2.0 > hub.x + hub.width / 2.0);
        assert!(
            result
                .edges
                .iter()
                .any(|e| e.id == format!("edge:{}->{}", hub.id, item.id))
        );
    }
}

#[test]
fn layout_computes_column_header_coordinates_and_nav_order() {
    let model = make_layout_test_model(3, 15);
    let result = layout_roadmap(&model, &LayoutOptions::default());
    assert!(result.columns.origin_x.is_some());
    assert!(result.columns.origin_x.unwrap() < result.columns.focus_x);
    assert!(result.columns.deps_x > result.columns.focus_x);
    let min_node_top = result
        .nodes
        .iter()
        .map(|n| n.y - n.height / 2.0)
        .fold(f64::INFINITY, f64::min);
    assert!(result.columns.header_y < min_node_top);
    assert_eq!(
        result.nav_order,
        vec![
            "10:800",
            "50:900",
            "100:1000",
            "200:1000",
            "201:1000",
            "202:1000",
            "hub:modules:100:1000",
            "hub:network:100:1000",
            "hub:services:100:1000",
        ]
    );
}

#[test]
fn layout_places_crescent_hub_items_on_right_bulging_arc() {
    let model = with_hub_items(make_layout_test_model(3, 15), TestHubKey::Modules, 7);
    let hub_id = model.modules_hub.id.clone();
    let expanded = BTreeSet::from([hub_id.clone()]);
    let standard = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: expanded.clone(),
            ..LayoutOptions::default()
        },
    );
    let crescent = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: expanded,
            layout_mode: GraphLayoutMode::Crescent,
            ..LayoutOptions::default()
        },
    );
    let hub = find_node(&crescent, &hub_id);
    let base_x = layout_constants::DEPS_X + layout_constants::CRESCENT_BASE_X;
    let tip_x = base_x + layout_constants::CRESCENT_DEPTH_X;

    assert_eq!(hub.x, layout_constants::DEPS_X);
    assert_eq!(hub.is_expanded, Some(true));
    assert_eq!(hub.y, find_node(&standard, &hub_id).y);

    let mut items: Vec<&LayoutNode> = crescent
        .nodes
        .iter()
        .filter(|n| n.parent_hub_id.as_deref() == Some(hub_id.as_str()))
        .collect();
    items.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(items.len(), 7);

    assert_close(items[0].x, base_x, "items[0].x");
    assert_close(items[6].x, base_x, "items[6].x");
    assert_close(items[3].x, tip_x, "items[3].x");
    assert_close(items[1].x, items[5].x, "items[1].x == items[5].x");
    assert_close(items[2].x, items[4].x, "items[2].x == items[4].x");
    assert!(items[0].x < items[1].x);
    assert!(items[1].x < items[2].x);
    assert!(items[2].x < items[3].x);
    assert!(items[4].x > items[5].x);
    assert!(items[5].x > items[6].x);

    let step_y = layout_constants::CRESCENT_ITEM_STEP_Y;
    assert_close(items[0].y, hub.y - 3.0 * step_y, "items[0].y");
    assert_close(items[3].y, hub.y, "items[3].y");
    assert_close(items[6].y, hub.y + 3.0 * step_y, "items[6].y");

    for item in items {
        assert!(item.x - item.width / 2.0 > hub.x + hub.width / 2.0);
    }
    assert_no_overlaps(&crescent.nodes, "crescent arc");

    let mut shared_ids = vec![model.focus.id.clone()];
    shared_ids.extend(model.ancestors.iter().map(|a| a.id.clone()));
    shared_ids.extend(model.children.iter().map(|c| c.id.clone()));
    shared_ids.push(model.network_hub.id.clone());
    shared_ids.push(model.services_hub.id.clone());
    for id in shared_ids {
        assert_eq!(find_node(&crescent, &id).x, find_node(&standard, &id).x);
    }
    for ancestor in &model.ancestors {
        assert_eq!(
            find_node(&crescent, &ancestor.id).y,
            find_node(&standard, &ancestor.id).y
        );
    }
}

#[test]
fn layout_handles_varying_crescent_item_counts() {
    let base_x = layout_constants::DEPS_X + layout_constants::CRESCENT_BASE_X;
    let tip_x = base_x + layout_constants::CRESCENT_DEPTH_X;

    for count in [1usize, 2, 3, 4, 6, 9, 12, 15] {
        let model = with_hub_items(make_layout_test_model(2, 15), TestHubKey::Modules, count);
        let hub_id = model.modules_hub.id.clone();
        let result = layout_roadmap(
            &model,
            &LayoutOptions {
                expanded_hubs: BTreeSet::from([hub_id.clone()]),
                layout_mode: GraphLayoutMode::Crescent,
                ..LayoutOptions::default()
            },
        );
        let hub = find_node(&result, &hub_id);
        let mut items: Vec<&LayoutNode> = result
            .nodes
            .iter()
            .filter(|n| n.parent_hub_id.as_deref() == Some(hub_id.as_str()))
            .collect();
        items.sort_by(|a, b| a.y.total_cmp(&b.y));
        let expected_count = count.min(layout_constants::MAX_HUB_ITEMS);

        assert_eq!(items.len(), expected_count);
        let max_x = items
            .iter()
            .map(|item| item.x)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(max_x <= tip_x + 1e-6);

        if expected_count == 1 {
            assert_close(items[0].x, tip_x, "single crescent x");
            assert_close(items[0].y, hub.y, "single crescent y");
        } else {
            assert_close(items[0].x, base_x, "first crescent x");
            assert_close(items[expected_count - 1].x, base_x, "last crescent x");
        }

        if expected_count >= 3 {
            assert!(max_x > base_x);
            let farthest: Vec<&&LayoutNode> = items
                .iter()
                .filter(|item| (item.x - max_x).abs() < 1e-6)
                .collect();
            assert_eq!(farthest.len(), if expected_count % 2 == 0 { 2 } else { 1 });
            if expected_count % 2 == 1 {
                assert_close(items[(expected_count - 1) / 2].x, tip_x, "odd tip x");
            } else {
                assert_close(
                    items[expected_count / 2 - 1].x,
                    items[expected_count / 2].x,
                    "even pair x",
                );
            }
        }

        for item in items {
            assert!(item.x - item.width / 2.0 > hub.x + hub.width / 2.0);
        }
        assert_no_overlaps(&result.nodes, &format!("crescent count {count}"));
    }
}

#[test]
fn layout_lays_out_multiple_expanded_hubs_without_overlap_in_both_modes() {
    let mut model = with_hub_items(make_layout_test_model(6, 15), TestHubKey::Modules, 7);
    model = with_hub_items(model, TestHubKey::Network, 5);
    model = with_hub_items(model, TestHubKey::Services, 9);
    let hub_ids = [
        model.modules_hub.id.clone(),
        model.network_hub.id.clone(),
        model.services_hub.id.clone(),
    ];
    let expanded: BTreeSet<String> = hub_ids.iter().cloned().collect();

    for layout_mode in [GraphLayoutMode::Standard, GraphLayoutMode::Crescent] {
        let result = layout_roadmap(
            &model,
            &LayoutOptions {
                expanded_hubs: expanded.clone(),
                layout_mode,
                ..LayoutOptions::default()
            },
        );
        let hubs: Vec<&LayoutNode> = result
            .nodes
            .iter()
            .filter(|n| n.kind == LayoutNodeKind::Hub)
            .collect();
        let actual_ids: Vec<String> = hubs.iter().map(|h| h.id.clone()).collect();
        assert_eq!(actual_ids, hub_ids);
        assert!(hubs.iter().all(|h| h.is_expanded == Some(true)));
        assert!(hubs[0].y < hubs[1].y);
        assert!(hubs[1].y < hubs[2].y);
        for hub in hubs {
            assert_eq!(hub.x, layout_constants::DEPS_X);
        }
        assert_eq!(
            result
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(hub_ids[0].as_str()))
                .count(),
            7
        );
        assert_eq!(
            result
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(hub_ids[1].as_str()))
                .count(),
            5
        );
        assert_eq!(
            result
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(hub_ids[2].as_str()))
                .count(),
            9
        );
        assert_no_overlaps(&result.nodes, "multiple expanded hubs");
    }
}

#[test]
fn layout_prevents_overlap_for_every_hub_count_combination_in_both_modes() {
    for layout_mode in [GraphLayoutMode::Standard, GraphLayoutMode::Crescent] {
        for modules_count in [1usize, 4, 12] {
            for network_count in [1usize, 4, 12] {
                for services_count in [1usize, 4, 12] {
                    let mut model = with_hub_items(
                        make_layout_test_model(9, 15),
                        TestHubKey::Modules,
                        modules_count,
                    );
                    model = with_hub_items(model, TestHubKey::Network, network_count);
                    model = with_hub_items(model, TestHubKey::Services, services_count);
                    let expanded = BTreeSet::from([
                        model.modules_hub.id.clone(),
                        model.network_hub.id.clone(),
                        model.services_hub.id.clone(),
                    ]);
                    let result = layout_roadmap(
                        &model,
                        &LayoutOptions {
                            expanded_hubs: expanded,
                            layout_mode,
                            ..LayoutOptions::default()
                        },
                    );
                    assert_no_overlaps(
                        &result.nodes,
                        &format!(
                            "{layout_mode:?} {modules_count}/{network_count}/{services_count}"
                        ),
                    );
                }
            }
        }
    }
}

#[test]
fn layout_switches_between_standard_and_crescent_deterministically() {
    let mut model = with_hub_items(make_layout_test_model(4, 15), TestHubKey::Modules, 5);
    model = with_hub_items(model, TestHubKey::Network, 4);
    let expanded = BTreeSet::from([model.modules_hub.id.clone(), model.network_hub.id.clone()]);

    let standard_default = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: expanded.clone(),
            ..LayoutOptions::default()
        },
    );
    let standard = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: expanded.clone(),
            layout_mode: GraphLayoutMode::Standard,
            ..LayoutOptions::default()
        },
    );
    let crescent = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: expanded.clone(),
            layout_mode: GraphLayoutMode::Crescent,
            ..LayoutOptions::default()
        },
    );
    let standard_again = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: expanded,
            layout_mode: GraphLayoutMode::Standard,
            ..LayoutOptions::default()
        },
    );

    assert_eq!(standard_default, standard);
    assert_eq!(standard_again, standard);
    let crescent_ids: Vec<&str> = crescent.nodes.iter().map(|n| n.id.as_str()).collect();
    let standard_ids: Vec<&str> = standard.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(crescent_ids, standard_ids);
    assert_eq!(crescent.edges, standard.edges);

    let mut shared_ids = vec![model.focus.id.clone()];
    shared_ids.extend(model.ancestors.iter().map(|a| a.id.clone()));
    shared_ids.extend(model.children.iter().map(|c| c.id.clone()));
    for id in shared_ids {
        let a = find_node(&standard, &id);
        let b = find_node(&crescent, &id);
        assert_eq!(b.x, a.x);
        assert_eq!(b.y, a.y);
    }
    for hub_id in [
        &model.modules_hub.id,
        &model.network_hub.id,
        &model.services_hub.id,
    ] {
        assert_eq!(find_node(&crescent, hub_id).x, layout_constants::DEPS_X);
    }

    let standard_item_xs: BTreeSet<u64> = standard
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutNodeKind::HubItem)
        .map(|n| n.x.to_bits())
        .collect();
    let crescent_item_xs: BTreeSet<u64> = crescent
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutNodeKind::HubItem)
        .map(|n| n.x.to_bits())
        .collect();
    assert_eq!(
        standard
            .nodes
            .iter()
            .filter(|n| n.kind == LayoutNodeKind::HubItem)
            .count(),
        9
    );
    assert_eq!(
        crescent
            .nodes
            .iter()
            .filter(|n| n.kind == LayoutNodeKind::HubItem)
            .count(),
        9
    );
    assert!(crescent_item_xs.len() > standard_item_xs.len());
}

#[test]
fn layout_repositions_branches_on_expand_collapse_and_live_updates() {
    for layout_mode in [GraphLayoutMode::Standard, GraphLayoutMode::Crescent] {
        let mut model = with_hub_items(make_layout_test_model(5, 15), TestHubKey::Modules, 3);
        model = with_hub_items(model, TestHubKey::Network, 4);
        model = with_hub_items(model, TestHubKey::Services, 2);
        let modules_id = model.modules_hub.id.clone();
        let network_id = model.network_hub.id.clone();
        let services_id = model.services_hub.id.clone();
        let hub_y = |res: &LayoutResult, id: &str| find_node(res, id).y;

        let baseline = layout_roadmap(
            &model,
            &LayoutOptions {
                layout_mode,
                ..LayoutOptions::default()
            },
        );
        let base_modules_y = hub_y(&baseline, &modules_id);
        let base_network_y = hub_y(&baseline, &network_id);
        let base_services_y = hub_y(&baseline, &services_id);

        let modules_expanded = layout_roadmap(
            &model,
            &LayoutOptions {
                expanded_hubs: BTreeSet::from([modules_id.clone()]),
                layout_mode,
                ..LayoutOptions::default()
            },
        );
        assert_eq!(hub_y(&modules_expanded, &modules_id), base_modules_y);
        assert!(hub_y(&modules_expanded, &network_id) > base_network_y);
        assert!(hub_y(&modules_expanded, &services_id) > base_services_y);
        assert_no_overlaps(&modules_expanded.nodes, "modules expanded");

        let live_model = with_hub_items(model, TestHubKey::Modules, 9);
        let live_updated = layout_roadmap(
            &live_model,
            &LayoutOptions {
                expanded_hubs: BTreeSet::from([modules_id.clone()]),
                layout_mode,
                ..LayoutOptions::default()
            },
        );
        assert_eq!(
            live_updated
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(modules_id.as_str()))
                .count(),
            9
        );
        assert_eq!(hub_y(&live_updated, &modules_id), base_modules_y);
        assert!(hub_y(&live_updated, &network_id) > hub_y(&modules_expanded, &network_id));
        assert!(hub_y(&live_updated, &services_id) > hub_y(&modules_expanded, &services_id));
        assert_no_overlaps(&live_updated.nodes, "live update");

        let both_expanded = layout_roadmap(
            &live_model,
            &LayoutOptions {
                expanded_hubs: BTreeSet::from([modules_id.clone(), network_id.clone()]),
                layout_mode,
                ..LayoutOptions::default()
            },
        );
        assert_eq!(
            both_expanded
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(modules_id.as_str()))
                .count(),
            9
        );
        assert_eq!(
            both_expanded
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(network_id.as_str()))
                .count(),
            4
        );
        assert_eq!(
            hub_y(&both_expanded, &modules_id),
            hub_y(&live_updated, &modules_id)
        );
        assert!(hub_y(&both_expanded, &network_id) > hub_y(&live_updated, &network_id));
        assert!(hub_y(&both_expanded, &services_id) > hub_y(&live_updated, &services_id));
        assert_no_overlaps(&both_expanded.nodes, "two hubs expanded");

        let network_only = layout_roadmap(
            &live_model,
            &LayoutOptions {
                expanded_hubs: BTreeSet::from([network_id.clone()]),
                layout_mode,
                ..LayoutOptions::default()
            },
        );
        assert_eq!(
            network_only
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(modules_id.as_str()))
                .count(),
            0
        );
        assert_eq!(
            network_only
                .nodes
                .iter()
                .filter(|n| n.parent_hub_id.as_deref() == Some(network_id.as_str()))
                .count(),
            4
        );
        assert_eq!(hub_y(&network_only, &modules_id), base_modules_y);
        assert!(hub_y(&network_only, &network_id) < hub_y(&both_expanded, &network_id));
        assert!(hub_y(&network_only, &services_id) < hub_y(&both_expanded, &services_id));
        assert_no_overlaps(&network_only.nodes, "network only");

        let collapsed_all = layout_roadmap(
            &live_model,
            &LayoutOptions {
                layout_mode,
                ..LayoutOptions::default()
            },
        );
        assert!(
            !collapsed_all
                .nodes
                .iter()
                .any(|n| n.kind == LayoutNodeKind::HubItem)
        );
        assert_eq!(hub_y(&collapsed_all, &modules_id), base_modules_y);
        assert_eq!(hub_y(&collapsed_all, &network_id), base_network_y);
        assert_eq!(hub_y(&collapsed_all, &services_id), base_services_y);
        assert_no_overlaps(&collapsed_all.nodes, "collapsed all");
    }
}

#[test]
fn layout_respects_filter_toggles_and_empty_ancestors() {
    let mut model = make_layout_test_model(3, 4);
    model.ancestors.clear();
    model.ancestor_edges.clear();

    let filtered = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: BTreeSet::from([model.modules_hub.id.clone()]),
            filters: LayoutFilters {
                children: false,
                modules: false,
                network: true,
                services: false,
            },
            layout_mode: GraphLayoutMode::Standard,
        },
    );

    assert_eq!(filtered.columns.origin_x, None);
    assert!(
        !filtered
            .nodes
            .iter()
            .any(|n| matches!(n.kind, LayoutNodeKind::Child | LayoutNodeKind::Overflow))
    );
    assert!(
        !filtered
            .nodes
            .iter()
            .any(|n| n.region == LayoutRegion::Modules || n.region == LayoutRegion::Services)
    );
    let hub_ids: Vec<&str> = filtered
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutNodeKind::Hub)
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(hub_ids, vec![model.network_hub.id.as_str()]);
    assert_eq!(
        filtered.nav_order,
        vec![model.focus.id.clone(), model.network_hub.id.clone()]
    );
}

fn make_highlight_node(id: &str, label: &str, role: NodeRole) -> RoadmapNode {
    RoadmapNode {
        id: id.to_string(),
        kind: NodeKind::Process,
        role,
        key: Some(ProcessKey {
            pid: 100,
            creation_time_ms: Some(1000),
        }),
        pid: Some(100),
        label: label.to_string(),
        subtitle: format!("PID {id}"),
        access: None,
        identity_verified: true,
        is_alive: true,
        exited_at_ms: None,
        state: RelationState::ReportedByWindows,
        inference: None,
        evidence: test_evidence(),
    }
}

fn make_highlight_model(child_count: usize) -> RoadmapModel {
    let children: Vec<RoadmapNode> = (0..child_count)
        .map(|i| {
            make_highlight_node(
                &format!("child-{}", i + 1),
                &format!("child-{}.exe", i + 1),
                NodeRole::Child,
            )
        })
        .collect();
    let child_edges: Vec<RoadmapEdge> = children
        .iter()
        .map(|c| make_roadmap_edge(&format!("edge:focus->{}", c.id), "focus", &c.id))
        .collect();

    RoadmapModel {
        mode: RoadmapMode::Live,
        generated_at_ms: 1000,
        monitoring_started_at_ms: 500,
        summary_sentence: "summary".to_string(),
        focus: make_highlight_node("focus", "focus.exe", NodeRole::Focus),
        launch_facts: LaunchFacts {
            image_path: Field::Available("C:\\focus.exe".to_string()),
            command_line: Field::Available("focus.exe".to_string()),
            user: Field::Available("alice".to_string()),
            session_id: Field::Available(1),
            start_time_ms: Field::Available(1000),
            elevation: Field::Available(ElevationLevel::Standard),
            signature: None,
            file_metadata: Field::Available(FileMetadata {
                company_name: Some("Test".to_string()),
                product_name: Some("Test".to_string()),
                file_description: Some("Test".to_string()),
                file_version: Some("1.0".to_string()),
            }),
        },
        ancestors: vec![
            make_highlight_node("parent", "parent.exe", NodeRole::Ancestor),
            make_highlight_node("grandparent", "grandparent.exe", NodeRole::Ancestor),
        ],
        ancestor_edges: vec![
            make_roadmap_edge("edge:parent->focus", "parent", "focus"),
            make_roadmap_edge("edge:grandparent->parent", "grandparent", "parent"),
        ],
        children,
        child_edges,
        total_children_count: child_count,
        overflow_children: Vec::new(),
        modules_hub: ResourceHub::<ModuleEntry> {
            id: "hub:modules:focus".to_string(),
            kind: HubKind::Modules,
            label: "Modules".to_string(),
            state: HubState::Observed,
            unavailable_reason: None,
            count: 2,
            checked_at_ms: 1000,
            preview_items: vec![
                HubPreviewItem {
                    id: "mod:0".to_string(),
                    primary: "alpha.dll".to_string(),
                    secondary: Some("Test Corp".to_string()),
                },
                HubPreviewItem {
                    id: "mod:1".to_string(),
                    primary: "beta.dll".to_string(),
                    secondary: Some("Test Corp".to_string()),
                },
            ],
            items: Vec::new(),
            edge_state: RelationState::ReportedByWindows,
            evidence: test_evidence(),
        },
        network_hub: ResourceHub::<NetworkEndpoint> {
            id: "hub:network:focus".to_string(),
            kind: HubKind::Network,
            label: "Network".to_string(),
            state: HubState::NoneObserved,
            unavailable_reason: None,
            count: 0,
            checked_at_ms: 1000,
            preview_items: Vec::new(),
            items: Vec::new(),
            edge_state: RelationState::ReportedByWindows,
            evidence: test_evidence(),
        },
        services_hub: ResourceHub::<ServiceEntry> {
            id: "hub:services:focus".to_string(),
            kind: HubKind::Services,
            label: "Services".to_string(),
            state: HubState::NoneObserved,
            unavailable_reason: None,
            count: 0,
            checked_at_ms: 1000,
            preview_items: Vec::new(),
            items: Vec::new(),
            edge_state: RelationState::ReportedByWindows,
            evidence: test_evidence(),
        },
        limits: Vec::new(),
        can_extend_ancestors: false,
    }
}

fn chain_only_filters() -> LayoutFilters {
    LayoutFilters {
        children: true,
        modules: false,
        network: false,
        services: false,
    }
}

fn bset(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn highlight_visible_ancestors_and_edges_for_descendant_anchor() {
    let layout = layout_roadmap(
        &make_highlight_model(2),
        &LayoutOptions {
            filters: chain_only_filters(),
            ..LayoutOptions::default()
        },
    );
    let graph = build_relationship_graph(&layout.nodes, &layout.edges);
    let highlight = compute_relationship_highlight(&graph, Some("child-1")).unwrap();

    assert_eq!(highlight.anchor_id, "child-1");
    assert_eq!(
        highlight.ancestor_ids,
        bset(&["focus", "parent", "grandparent"])
    );
    assert!(highlight.descendant_ids.is_empty());
    assert_eq!(
        highlight.node_ids,
        bset(&["child-1", "focus", "parent", "grandparent"])
    );
    assert_eq!(
        highlight.edge_ids,
        bset(&[
            "edge:focus->child-1",
            "edge:parent->focus",
            "edge:grandparent->parent"
        ])
    );
    assert!(!highlight.edge_ids.contains("edge:focus->child-2"));
    assert!(
        layout
            .edges
            .iter()
            .filter(|e| highlight.edge_ids.contains(&e.id))
            .all(|e| e.target != "child-2")
    );
}

#[test]
fn highlight_visible_descendants_and_edges_for_ancestor_anchor() {
    let layout = layout_roadmap(
        &make_highlight_model(3),
        &LayoutOptions {
            filters: chain_only_filters(),
            ..LayoutOptions::default()
        },
    );
    let graph = build_relationship_graph(&layout.nodes, &layout.edges);
    let highlight = compute_relationship_highlight(&graph, Some("grandparent")).unwrap();

    assert!(highlight.ancestor_ids.is_empty());
    assert_eq!(
        highlight.descendant_ids,
        bset(&["parent", "focus", "child-1", "child-2", "child-3"])
    );
    assert_eq!(
        highlight.node_ids,
        bset(&[
            "grandparent",
            "parent",
            "focus",
            "child-1",
            "child-2",
            "child-3"
        ])
    );
    assert_eq!(
        highlight.edge_ids,
        bset(&[
            "edge:grandparent->parent",
            "edge:parent->focus",
            "edge:focus->child-1",
            "edge:focus->child-2",
            "edge:focus->child-3",
        ])
    );
}

#[test]
fn highlight_includes_both_directions_for_focus_anchor() {
    let layout = layout_roadmap(
        &make_highlight_model(2),
        &LayoutOptions {
            filters: chain_only_filters(),
            ..LayoutOptions::default()
        },
    );
    let graph = build_relationship_graph(&layout.nodes, &layout.edges);
    let highlight = compute_relationship_highlight(&graph, Some("focus")).unwrap();

    assert_eq!(highlight.ancestor_ids, bset(&["parent", "grandparent"]));
    assert_eq!(highlight.descendant_ids, bset(&["child-1", "child-2"]));
    assert!(highlight.edge_ids.contains("edge:parent->focus"));
    assert!(highlight.edge_ids.contains("edge:grandparent->parent"));
    assert!(highlight.edge_ids.contains("edge:focus->child-1"));
    assert!(highlight.edge_ids.contains("edge:focus->child-2"));
}

#[test]
fn highlight_previews_hover_over_selection_and_clears_cleanly() {
    let layout = layout_roadmap(
        &make_highlight_model(2),
        &LayoutOptions {
            filters: chain_only_filters(),
            ..LayoutOptions::default()
        },
    );
    let graph = build_relationship_graph(&layout.nodes, &layout.edges);
    let visible = &graph.node_ids;

    assert_eq!(
        resolve_highlight_anchor(Some("child-1"), Some("parent"), visible),
        Some("parent")
    );
    assert_eq!(
        resolve_highlight_anchor(Some("child-1"), None, visible),
        Some("child-1")
    );
    assert_eq!(
        resolve_highlight_anchor(None, Some("parent"), visible),
        Some("parent")
    );
    assert_eq!(resolve_highlight_anchor(None, None, visible), None);
    assert_eq!(
        resolve_highlight_anchor(Some("mod:0"), Some("removed-node"), visible),
        None
    );
    assert_eq!(
        compute_relationship_highlight(&graph, resolve_highlight_anchor(None, None, visible)),
        None
    );
}

#[test]
fn highlight_ignores_collapsed_hub_items_and_updates_on_refresh() {
    let model = make_highlight_model(1);
    let expanded_layout = layout_roadmap(
        &model,
        &LayoutOptions {
            expanded_hubs: BTreeSet::from(["hub:modules:focus".to_string()]),
            filters: LayoutFilters::default(),
            ..LayoutOptions::default()
        },
    );
    let expanded_graph = build_relationship_graph(&expanded_layout.nodes, &expanded_layout.edges);
    let expanded_highlight =
        compute_relationship_highlight(&expanded_graph, Some("focus")).unwrap();

    assert!(expanded_highlight.descendant_ids.contains("mod:0"));
    assert!(
        expanded_highlight
            .edge_ids
            .contains("edge:hub:modules:focus->mod:0")
    );

    let collapsed_layout = layout_roadmap(&model, &LayoutOptions::default());
    let collapsed_graph =
        build_relationship_graph(&collapsed_layout.nodes, &collapsed_layout.edges);
    assert_eq!(
        resolve_highlight_anchor(Some("mod:0"), None, &collapsed_graph.node_ids),
        None
    );
    let collapsed_highlight =
        compute_relationship_highlight(&collapsed_graph, Some("focus")).unwrap();
    assert!(!collapsed_highlight.descendant_ids.contains("mod:0"));
    assert!(
        !collapsed_highlight
            .edge_ids
            .contains("edge:hub:modules:focus->mod:0")
    );
    assert!(
        collapsed_highlight
            .descendant_ids
            .contains("hub:modules:focus")
    );
    assert!(
        collapsed_highlight
            .edge_ids
            .contains("edge:focus->hub:modules:focus")
    );

    let before_layout = layout_roadmap(
        &make_highlight_model(1),
        &LayoutOptions {
            filters: chain_only_filters(),
            ..LayoutOptions::default()
        },
    );
    let after_layout = layout_roadmap(
        &make_highlight_model(2),
        &LayoutOptions {
            filters: chain_only_filters(),
            ..LayoutOptions::default()
        },
    );
    let before = compute_relationship_highlight(
        &build_relationship_graph(&before_layout.nodes, &before_layout.edges),
        Some("focus"),
    )
    .unwrap();
    let after = compute_relationship_highlight(
        &build_relationship_graph(&after_layout.nodes, &after_layout.edges),
        Some("focus"),
    )
    .unwrap();

    assert!(!before.descendant_ids.contains("child-2"));
    assert!(!before.edge_ids.contains("edge:focus->child-2"));
    assert!(after.descendant_ids.contains("child-2"));
    assert!(after.edge_ids.contains("edge:focus->child-2"));
}

#[test]
fn highlight_handles_missing_parents_and_invisible_endpoints_without_inventing_nodes() {
    let mut model = make_highlight_model(0);
    let mut missing = make_highlight_node("missing-parent", "missing.exe", NodeRole::Ancestor);
    missing.kind = NodeKind::MissingParent;
    missing.is_alive = false;
    missing.state = RelationState::Inferred;
    missing.inference = Some(InferenceReason::ParentExited);

    model.ancestors = vec![missing];
    model.ancestor_edges = vec![
        make_roadmap_edge("edge:missing-parent->focus", "missing-parent", "focus"),
        make_roadmap_edge("edge:hidden->focus", "hidden", "focus"),
    ];

    let layout = layout_roadmap(
        &model,
        &LayoutOptions {
            filters: chain_only_filters(),
            ..LayoutOptions::default()
        },
    );
    let graph = build_relationship_graph(&layout.nodes, &layout.edges);
    let highlight = compute_relationship_highlight(&graph, Some("focus")).unwrap();

    assert!(
        layout
            .nodes
            .iter()
            .any(|n| n.id == "missing-parent" && n.kind == LayoutNodeKind::Ghost)
    );
    assert_eq!(highlight.ancestor_ids, bset(&["missing-parent"]));
    assert!(!highlight.node_ids.contains("hidden"));
    assert!(highlight.edge_ids.contains("edge:missing-parent->focus"));
    assert!(!highlight.edge_ids.contains("edge:hidden->focus"));
    assert_eq!(compute_relationship_highlight(&graph, Some("hidden")), None);
}

#[test]
fn highlight_terminates_on_cycles_and_reuses_graph_across_anchors() {
    let make_stub = |id: &str| LayoutNode {
        id: id.to_string(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        kind: LayoutNodeKind::Ancestor,
        region: LayoutRegion::Origin,
        label: id.to_string(),
        subtitle: String::new(),
        state: RelationState::ReportedByWindows,
        is_alive: true,
        is_expanded: None,
        hub_kind: None,
        parent_hub_id: None,
    };
    let nodes = vec![make_stub("a"), make_stub("b"), make_stub("c")];
    let edges = vec![
        LayoutEdge {
            id: "edge:a->b".to_string(),
            source: "a".to_string(),
            target: "b".to_string(),
            state: RelationState::ReportedByWindows,
            label: "Reported".to_string(),
        },
        LayoutEdge {
            id: "edge:b->c".to_string(),
            source: "b".to_string(),
            target: "c".to_string(),
            state: RelationState::ReportedByWindows,
            label: "Reported".to_string(),
        },
        LayoutEdge {
            id: "edge:c->a".to_string(),
            source: "c".to_string(),
            target: "a".to_string(),
            state: RelationState::ReportedByWindows,
            label: "Reported".to_string(),
        },
    ];
    let graph = build_relationship_graph(&nodes, &edges);

    let from_a = compute_relationship_highlight(&graph, Some("a")).unwrap();
    assert_eq!(from_a.ancestor_ids, bset(&["c", "b"]));
    assert_eq!(from_a.descendant_ids, bset(&["b", "c"]));
    assert_eq!(
        from_a.edge_ids,
        bset(&["edge:a->b", "edge:b->c", "edge:c->a"])
    );

    let from_b = compute_relationship_highlight(&graph, Some("b")).unwrap();
    assert_eq!(from_b.anchor_id, "b");
    assert_eq!(from_b.node_ids, bset(&["a", "b", "c"]));
}

#[test]
fn highlight_handles_empty_graph_and_none_anchor() {
    let empty = build_relationship_graph(&[], &[]);
    assert!(empty.node_ids.is_empty());
    assert_eq!(
        resolve_highlight_anchor(Some("a"), Some("b"), &empty.node_ids),
        None
    );
    assert_eq!(compute_relationship_highlight(&empty, Some("a")), None);
    assert_eq!(compute_relationship_highlight(&empty, None), None);
}
