use processlens_core::{
    AccessStatus, AppSettings, DEFAULT_INSPECTOR_WIDTH_PX, DensitySetting, DiffApplyResult,
    ElevationLevel, EndpointList, Evidence, ExplorerCounts, Field, FileMetadata, GLOSSARY_ENTRIES,
    GlossaryEntry, GraphLayoutMode, GraphPreferences, GraphViewMode, HubKind, HubPreviewItem,
    HubState, InferenceReason, LaunchFacts, LayoutEdge, LayoutFilters, LayoutNode, LayoutNodeKind,
    LayoutOptions, LayoutRegion, LayoutResult, MAX_ANCESTOR_DEPTH, MAX_HUB_PREVIEW_ITEMS,
    MAX_INSPECTOR_WIDTH_PX, MAX_REFRESH_INTERVAL_MS, MIN_ANCESTOR_DEPTH, MIN_INSPECTOR_WIDTH_PX,
    MIN_REFRESH_INTERVAL_MS, MetricDelta, MockInspector, ModuleEntry, ModuleList, NetProtocol,
    NetworkEndpoint, NodeKind, NodeRole, NodeSearchMatch, ORPHAN_GROUP_ID, ProcessKey,
    ProcessRecord, QuickFilter, ROADMAP_LRU_CAP, RelationState, RemovedRow, ResourceHub,
    RoadmapCache, RoadmapEdge, RoadmapError, RoadmapInputs, RoadmapMode, RoadmapModel, RoadmapNode,
    RoadmapOptions, SensitiveKind, ServiceEntry, ServiceList, SettingsError, SignatureStatus,
    SnapshotDiff, SortColumn, SortDirection, SystemInspector, TableDisplayRow, ThemeSetting,
    TickRoadmapOutcome, TimestampMs, UnavailableReason, WhyTarget, apply_diff_to_map,
    apply_tick_to_roadmap, build_relationship_graph, build_roadmap, compute_relationship_highlight,
    default_sort_direction, elevation_label, filter_glossary, format_base_address, format_bytes,
    format_cpu, get_edge_by_id, get_node_by_id, inference_label, layout_constants, layout_roadmap,
    mask_sensitive, pick_initial_selection, project_explorer_rows, resolve_highlight_anchor,
    search_roadmap_nodes, signature_status_label, state_label, unavailable_text,
};
use std::collections::{BTreeMap, BTreeSet};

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

    let width_low = AppSettings {
        graph: GraphPreferences {
            inspector_width_px: MIN_INSPECTOR_WIDTH_PX - 1,
            ..GraphPreferences::default()
        },
        ..AppSettings::default()
    };
    assert_eq!(
        width_low.validate(),
        Err(SettingsError::InvalidInspectorWidth(
            MIN_INSPECTOR_WIDTH_PX - 1
        ))
    );

    let width_high = AppSettings {
        graph: GraphPreferences {
            inspector_width_px: MAX_INSPECTOR_WIDTH_PX + 1,
            ..GraphPreferences::default()
        },
        ..AppSettings::default()
    };
    assert_eq!(
        width_high.validate(),
        Err(SettingsError::InvalidInspectorWidth(
            MAX_INSPECTOR_WIDTH_PX + 1
        ))
    );
}

#[test]
fn settings_graph_preferences_round_trip_and_partial_defaults() {
    let custom = AppSettings {
        graph: GraphPreferences {
            layout_mode: GraphLayoutMode::Crescent,
            view_mode: GraphViewMode::Outline,
            show_minimap: false,
            inspector_open: false,
            inspector_width_px: 448,
            hint_dismissed: true,
        },
        ..AppSettings::default()
    };
    assert_eq!(custom.validate(), Ok(()));
    let json = serde_json::to_string(&custom).expect("serialize custom graph prefs");
    let round_trip: AppSettings = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(round_trip, custom);

    // Partial graph object fills unspecified fields with defaults.
    let partial: AppSettings =
        serde_json::from_str(r#"{"graph":{"layoutMode":"crescent","hintDismissed":true}}"#)
            .expect("partial graph prefs");
    assert_eq!(partial.graph.layout_mode, GraphLayoutMode::Crescent);
    assert_eq!(partial.graph.view_mode, GraphViewMode::Canvas);
    assert!(partial.graph.show_minimap);
    assert!(partial.graph.inspector_open);
    assert_eq!(partial.graph.inspector_width_px, DEFAULT_INSPECTOR_WIDTH_PX);
    assert!(partial.graph.hint_dismissed);

    // Default graph preferences are omitted on serialization to stay compatible with v0.1.2.
    let default_val = serde_json::to_value(AppSettings::default()).expect("default json");
    assert!(default_val.get("graph").is_none());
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

// ---------------------------------------------------------------------------
// Task 3: Pure Explorer Projection, Quick Filters, Tree Mode & Diff Helpers
// ---------------------------------------------------------------------------

fn make_explorer_proc(
    pid: u32,
    creation_time_ms: Option<i64>,
    ppid: u32,
    name: &str,
    cpu: Field<f32>,
    access: AccessStatus,
) -> ProcessRecord {
    ProcessRecord {
        key: ProcessKey {
            pid,
            creation_time_ms,
        },
        ppid,
        name: name.to_string(),
        image_path: Field::Available(format!("C:\\{name}")),
        private_working_set_bytes: Field::Available(1024 * 1024),
        working_set_bytes: Field::Available(2 * 1024 * 1024),
        cpu_percent: cpu,
        access,
        identity_verified: creation_time_ms.is_some(),
        thread_count: 4,
    }
}

fn by_id_from(records: Vec<ProcessRecord>) -> BTreeMap<String, ProcessRecord> {
    records.into_iter().map(|r| (r.key.id(), r)).collect()
}

#[test]
fn explorer_apply_diff_separates_metrics_only_from_topology() {
    let p1 = make_explorer_proc(
        100,
        Some(1_000),
        1,
        "alpha.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    let id1 = p1.key.id();
    let mut map = by_id_from(vec![p1]);

    let res: DiffApplyResult = apply_diff_to_map(
        &mut map,
        &SnapshotDiff {
            added: Vec::new(),
            removed: Vec::new(),
            topology_changed: Vec::new(),
            metrics_updated: vec![MetricDelta {
                id: id1.clone(),
                cpu_percent: Field::Available(4.5),
                private_working_set_bytes: Field::Available(3 * 1024 * 1024),
                working_set_bytes: Field::Available(4 * 1024 * 1024),
                thread_count: 6,
            }],
        },
    );

    assert!(!res.topology_changed);
    assert!(res.metrics_changed);
    assert!(res.removed_ids.is_empty());
    assert!(res.added_ids.is_empty());
    assert_eq!(map[&id1].cpu_percent, Field::Available(4.5));
    assert_eq!(map[&id1].thread_count, 6);
}

#[test]
fn explorer_apply_diff_handles_add_remove_and_pid_reuse() {
    let old_proc = make_explorer_proc(
        555,
        Some(1_000),
        1,
        "old.exe",
        Field::Available(0.5),
        AccessStatus::Accessible,
    );
    let old_id = old_proc.key.id();
    let mut map = by_id_from(vec![old_proc.clone()]);

    let reused_proc = make_explorer_proc(
        555,
        Some(9_000),
        1,
        "new.exe",
        Field::Available(0.5),
        AccessStatus::Accessible,
    );
    let reused_id = reused_proc.key.id();

    let res = apply_diff_to_map(
        &mut map,
        &SnapshotDiff {
            added: vec![reused_proc],
            removed: vec![RemovedRow {
                id: old_id.clone(),
                key: old_proc.key,
                name: old_proc.name,
            }],
            topology_changed: Vec::new(),
            metrics_updated: Vec::new(),
        },
    );

    assert!(res.topology_changed);
    assert!(!res.metrics_changed);
    assert_eq!(res.removed_ids, vec![old_id.clone()]);
    assert_eq!(res.added_ids, vec![reused_id.clone()]);
    assert!(!map.contains_key(&old_id));
    assert_eq!(map[&reused_id].name, "new.exe");
}

#[test]
fn explorer_apply_diff_detects_topology_changed_and_ignores_missing_delta() {
    let mut p1 = make_explorer_proc(
        200,
        Some(2_000),
        1,
        "worker.exe",
        Field::Available(0.5),
        AccessStatus::Accessible,
    );
    let id1 = p1.key.id();
    let mut map = by_id_from(vec![p1.clone()]);

    p1.ppid = 400;
    let res = apply_diff_to_map(
        &mut map,
        &SnapshotDiff {
            added: Vec::new(),
            removed: Vec::new(),
            topology_changed: vec![p1],
            metrics_updated: Vec::new(),
        },
    );
    assert!(res.topology_changed);
    assert_eq!(map[&id1].ppid, 400);

    let noop = apply_diff_to_map(
        &mut map,
        &SnapshotDiff {
            added: Vec::new(),
            removed: vec![RemovedRow {
                id: "999:999".to_string(),
                key: ProcessKey {
                    pid: 999,
                    creation_time_ms: Some(999),
                },
                name: "gone.exe".to_string(),
            }],
            topology_changed: Vec::new(),
            metrics_updated: vec![MetricDelta {
                id: "888:888".to_string(),
                cpu_percent: Field::Available(1.0),
                private_working_set_bytes: Field::Available(1),
                working_set_bytes: Field::Available(1),
                thread_count: 1,
            }],
        },
    );
    assert!(!noop.topology_changed);
    assert!(!noop.metrics_changed);
}

#[test]
fn explorer_tree_pid_reuse_routes_to_orphans() {
    let child = make_explorer_proc(
        300,
        Some(1_000),
        200,
        "child.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    // Newer process reusing ppid 200 started at 5000 (> 1000 + 1000).
    let reused_ppid_proc = make_explorer_proc(
        200,
        Some(5_000),
        0,
        "reused.exe",
        Field::Available(2.0),
        AccessStatus::Accessible,
    );
    let by_id = by_id_from(vec![child.clone(), reused_ppid_proc.clone()]);

    let (rows, _counts) = project_explorer_rows(
        &by_id,
        "",
        QuickFilter::All,
        true,
        SortColumn::StartTime,
        SortDirection::Asc,
        &BTreeSet::new(),
    );

    // reused_ppid_proc is a root at depth 0, child must be inside ORPHAN_GROUP_ID at depth 1.
    assert_eq!(rows.len(), 3);
    assert!(matches!(
        &rows[0],
        TableDisplayRow::Process { id, depth: 0, has_children: false, .. }
            if id == &reused_ppid_proc.key.id()
    ));
    assert!(matches!(
        &rows[1],
        TableDisplayRow::Group { id, count: 1, expanded: true, .. }
            if id == ORPHAN_GROUP_ID
    ));
    assert!(matches!(
        &rows[2],
        TableDisplayRow::Process { id, depth: 1, .. }
            if id == &child.key.id()
    ));
}

#[test]
fn explorer_tree_search_promotes_child_when_parent_filtered() {
    let parent = make_explorer_proc(
        100,
        Some(500),
        0,
        "explorer.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    let child = make_explorer_proc(
        200,
        Some(2_000),
        100,
        "target-worker.exe",
        Field::Available(3.0),
        AccessStatus::Accessible,
    );
    let by_id = by_id_from(vec![parent, child.clone()]);

    let (rows, counts) = project_explorer_rows(
        &by_id,
        "target-worker",
        QuickFilter::All,
        true,
        SortColumn::Name,
        SortDirection::Asc,
        &BTreeSet::new(),
    );

    assert_eq!(counts.total_count, 2);
    assert_eq!(rows.len(), 1);
    assert!(matches!(
        &rows[0],
        TableDisplayRow::Process { id, depth: 0, has_children: false, .. }
            if id == &child.key.id()
    ));
}

#[test]
fn explorer_quick_filter_flattens_depth_to_zero() {
    let parent = make_explorer_proc(
        100,
        Some(500),
        0,
        "parent.exe",
        Field::Available(0.05),
        AccessStatus::Accessible,
    );
    let active_child = make_explorer_proc(
        200,
        Some(2_000),
        100,
        "busy-child.exe",
        Field::Available(0.1),
        AccessStatus::Accessible,
    );
    let orphan_active = make_explorer_proc(
        300,
        Some(3_000),
        999,
        "busy-orphan.exe",
        Field::Available(12.5),
        AccessStatus::Accessible,
    );
    let by_id = by_id_from(vec![parent, active_child.clone(), orphan_active.clone()]);

    let (rows, _counts) = project_explorer_rows(
        &by_id,
        "",
        QuickFilter::ActiveCpu,
        true,
        SortColumn::Cpu,
        SortDirection::Desc,
        &BTreeSet::new(),
    );

    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert!(matches!(
            row,
            TableDisplayRow::Process {
                depth: 0,
                has_children: false,
                expanded: false,
                ..
            }
        ));
    }
    assert!(matches!(
        &rows[0],
        TableDisplayRow::Process { id, .. } if id == &orphan_active.key.id()
    ));
    assert!(matches!(
        &rows[1],
        TableDisplayRow::Process { id, .. } if id == &active_child.key.id()
    ));
}

#[test]
fn explorer_restricted_count_is_post_search() {
    let ok_match = make_explorer_proc(
        101,
        Some(1_000),
        0,
        "worker-ok.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    let denied_match = make_explorer_proc(
        102,
        Some(1_000),
        0,
        "worker-denied.exe",
        Field::Unavailable(UnavailableReason::AccessDenied),
        AccessStatus::AccessDenied,
    );
    let denied_other = make_explorer_proc(
        103,
        Some(1_000),
        0,
        "system-other.exe",
        Field::Unavailable(UnavailableReason::ProtectedProcess),
        AccessStatus::AccessDenied,
    );
    let exited_match = make_explorer_proc(
        104,
        Some(1_000),
        0,
        "worker-exited.exe",
        Field::Unavailable(UnavailableReason::ProcessExited),
        AccessStatus::ExitedDuringEnumeration,
    );
    let by_id = by_id_from(vec![ok_match, denied_match, denied_other, exited_match]);

    let (rows, counts) = project_explorer_rows(
        &by_id,
        "worker",
        QuickFilter::Inspectable,
        false,
        SortColumn::Name,
        SortDirection::Asc,
        &BTreeSet::new(),
    );

    assert_eq!(rows.len(), 1);
    assert_eq!(
        counts,
        ExplorerCounts {
            total_count: 4,
            restricted_count: 2,
        }
    );
}

#[test]
fn explorer_sort_unavailable_positions_and_ascii_tie_break() {
    // CPU unavailable (-1.0) sorts first in Asc.
    let cpu_unavail = make_explorer_proc(
        10,
        Some(1_000),
        0,
        "a.exe",
        Field::Unavailable(UnavailableReason::AccessDenied),
        AccessStatus::AccessDenied,
    );
    let cpu_zero = make_explorer_proc(
        20,
        Some(1_000),
        0,
        "b.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let by_cpu = by_id_from(vec![cpu_zero.clone(), cpu_unavail.clone()]);
    let (cpu_rows, _) = project_explorer_rows(
        &by_cpu,
        "",
        QuickFilter::All,
        false,
        SortColumn::Cpu,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert!(matches!(
        &cpu_rows[0],
        TableDisplayRow::Process { id, .. } if id == &cpu_unavail.key.id()
    ));
    assert!(matches!(
        &cpu_rows[1],
        TableDisplayRow::Process { id, .. } if id == &cpu_zero.key.id()
    ));

    // Memory unavailable (-1) sorts first in Asc; falls back to working_set_bytes.
    let mut mem_unavail = cpu_unavail.clone();
    mem_unavail.private_working_set_bytes = Field::Unavailable(UnavailableReason::AccessDenied);
    mem_unavail.working_set_bytes = Field::Unavailable(UnavailableReason::AccessDenied);
    let mut mem_fallback = cpu_zero.clone();
    mem_fallback.private_working_set_bytes = Field::Unavailable(UnavailableReason::AccessDenied);
    mem_fallback.working_set_bytes = Field::Available(512);
    let by_mem = by_id_from(vec![mem_fallback.clone(), mem_unavail.clone()]);
    let (mem_rows, _) = project_explorer_rows(
        &by_mem,
        "",
        QuickFilter::All,
        false,
        SortColumn::Memory,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert!(matches!(
        &mem_rows[0],
        TableDisplayRow::Process { id, .. } if id == &mem_unavail.key.id()
    ));
    assert!(matches!(
        &mem_rows[1],
        TableDisplayRow::Process { id, .. } if id == &mem_fallback.key.id()
    ));

    // Missing creation_time_ms sorts as i64::MAX (last in Asc).
    let no_start = make_explorer_proc(
        10,
        None,
        0,
        "nostart.exe",
        Field::Available(0.0),
        AccessStatus::AccessDenied,
    );
    let has_start = make_explorer_proc(
        20,
        Some(1_000),
        0,
        "started.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let by_start = by_id_from(vec![no_start.clone(), has_start.clone()]);
    let (start_rows, _) = project_explorer_rows(
        &by_start,
        "",
        QuickFilter::All,
        false,
        SortColumn::StartTime,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert!(matches!(
        &start_rows[0],
        TableDisplayRow::Process { id, .. } if id == &has_start.key.id()
    ));
    assert!(matches!(
        &start_rows[1],
        TableDisplayRow::Process { id, .. } if id == &no_start.key.id()
    ));

    // Name uses ASCII case-insensitive comparison with ascending PID tie-break even in Desc.
    let upper_high_pid = make_explorer_proc(
        300,
        Some(1_000),
        0,
        "App.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let lower_low_pid = make_explorer_proc(
        50,
        Some(1_000),
        0,
        "app.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let zed = make_explorer_proc(
        10,
        Some(1_000),
        0,
        "zed.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let by_name = by_id_from(vec![
        upper_high_pid.clone(),
        lower_low_pid.clone(),
        zed.clone(),
    ]);
    let (name_desc, _) = project_explorer_rows(
        &by_name,
        "",
        QuickFilter::All,
        false,
        SortColumn::Name,
        SortDirection::Desc,
        &BTreeSet::new(),
    );
    assert!(matches!(
        &name_desc[0],
        TableDisplayRow::Process { id, .. } if id == &zed.key.id()
    ));
    assert!(matches!(
        &name_desc[1],
        TableDisplayRow::Process { id, .. } if id == &lower_low_pid.key.id()
    ));
    assert!(matches!(
        &name_desc[2],
        TableDisplayRow::Process { id, .. } if id == &upper_high_pid.key.id()
    ));

    assert_eq!(default_sort_direction(SortColumn::Name), SortDirection::Asc);
    assert_eq!(default_sort_direction(SortColumn::Pid), SortDirection::Asc);
    assert_eq!(default_sort_direction(SortColumn::Ppid), SortDirection::Asc);
    assert_eq!(default_sort_direction(SortColumn::Cpu), SortDirection::Desc);
    assert_eq!(
        default_sort_direction(SortColumn::Memory),
        SortDirection::Desc
    );
    assert_eq!(
        default_sort_direction(SortColumn::StartTime),
        SortDirection::Desc
    );
}

#[test]
fn explorer_pick_initial_selection_skips_system_and_denied() {
    let idle = make_explorer_proc(
        0,
        Some(0),
        0,
        "System Idle Process",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let system = make_explorer_proc(
        4,
        Some(10),
        0,
        "System",
        Field::Available(0.1),
        AccessStatus::Accessible,
    );
    let denied = make_explorer_proc(
        500,
        Some(100),
        4,
        "csrss.exe",
        Field::Unavailable(UnavailableReason::ProtectedProcess),
        AccessStatus::AccessDenied,
    );
    let explorer = make_explorer_proc(
        1200,
        Some(200),
        4,
        "explorer.exe",
        Field::Available(1.5),
        AccessStatus::Accessible,
    );

    let to_row = |record: &ProcessRecord| TableDisplayRow::Process {
        id: record.key.id(),
        depth: 0,
        has_children: false,
        expanded: false,
        record: record.clone(),
    };

    let rows = vec![
        TableDisplayRow::Group {
            id: ORPHAN_GROUP_ID.to_string(),
            label: "Parent exited or unknown".to_string(),
            count: 1,
            expanded: true,
        },
        to_row(&idle),
        to_row(&system),
        to_row(&denied),
        to_row(&explorer),
    ];
    assert_eq!(pick_initial_selection(&rows), Some(explorer.key));

    // Falls back to first process row when no accessible pid > 4 exists.
    let fallback_rows = vec![to_row(&idle), to_row(&denied)];
    assert_eq!(pick_initial_selection(&fallback_rows), Some(idle.key));
    assert_eq!(pick_initial_selection(&[]), None);
}

#[test]
fn explorer_tree_depth_clamp_collapse_and_search_fields() {
    // 13-node chain: root at depth 0, last node clamped at depth 10.
    let mut chain = Vec::new();
    for i in 0..13u32 {
        let pid = 100 + i;
        let ppid = if i == 0 { 0 } else { pid - 1 };
        chain.push(make_explorer_proc(
            pid,
            Some(1_000 + i64::from(i) * 2_000),
            ppid,
            &format!("node-{i:02}.exe"),
            Field::Available(0.0),
            AccessStatus::Accessible,
        ));
    }
    // Add an orphan so we also verify orphan group collapse.
    let orphan = make_explorer_proc(
        900,
        Some(5_000),
        9999,
        "orphan.exe",
        Field::Unavailable(UnavailableReason::AccessDenied),
        AccessStatus::AccessDenied,
    );
    chain.push(orphan.clone());

    let by_id = by_id_from(chain.clone());
    let (rows, _) = project_explorer_rows(
        &by_id,
        "",
        QuickFilter::All,
        true,
        SortColumn::Pid,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert_eq!(rows.len(), 15);
    assert!(matches!(
        &rows[10],
        TableDisplayRow::Process { depth: 10, .. }
    ));
    assert!(matches!(
        &rows[11],
        TableDisplayRow::Process { depth: 10, .. }
    ));
    assert!(matches!(
        &rows[12],
        TableDisplayRow::Process { depth: 10, .. }
    ));

    // Collapse node-01 (pid 101) and ORPHAN_GROUP_ID.
    let collapsed = BTreeSet::from([chain[1].key.id(), ORPHAN_GROUP_ID.to_string()]);
    let (collapsed_rows, counts) = project_explorer_rows(
        &by_id,
        "",
        QuickFilter::All,
        true,
        SortColumn::Pid,
        SortDirection::Asc,
        &collapsed,
    );
    assert_eq!(
        counts,
        ExplorerCounts {
            total_count: 14,
            restricted_count: 1,
        }
    );
    // Visible: node-00 (0), node-01 (1, collapsed), orphan group (0, collapsed).
    assert_eq!(collapsed_rows.len(), 3);
    assert!(matches!(
        &collapsed_rows[1],
        TableDisplayRow::Process {
            has_children: true,
            expanded: false,
            ..
        }
    ));
    assert!(matches!(
        &collapsed_rows[2],
        TableDisplayRow::Group {
            id,
            count: 1,
            expanded: false,
            ..
        } if id == ORPHAN_GROUP_ID
    ));

    // Search matches by image_path, pid, and ppid; QuickFilter::Protected keeps non-accessible.
    let (by_path, _) = project_explorer_rows(
        &by_id,
        "c:\\orphan.exe",
        QuickFilter::Protected,
        true,
        SortColumn::Pid,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert_eq!(by_path.len(), 1);
    assert!(matches!(
        &by_path[0],
        TableDisplayRow::Process { id, depth: 0, .. } if id == &orphan.key.id()
    ));

    let (by_ppid, _) = project_explorer_rows(
        &by_id,
        "9999",
        QuickFilter::All,
        false,
        SortColumn::Pid,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert_eq!(by_ppid.len(), 1);
    assert!(matches!(
        &by_ppid[0],
        TableDisplayRow::Process { id, .. } if id == &orphan.key.id()
    ));
}

#[test]
fn explorer_tree_first_record_wins_for_duplicate_pid() {
    // Two records with pid 200 in BTreeMap order: "200:1000" precedes "200:9000".
    // Child started at 2000 with ppid 200: first-record-wins links to 200:1000 (valid),
    // rather than 200:9000 (which would have falsely triggered PID reuse).
    let older_parent = make_explorer_proc(
        200,
        Some(1_000),
        0,
        "older.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let newer_dup = make_explorer_proc(
        200,
        Some(9_000),
        0,
        "newer.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let child = make_explorer_proc(
        300,
        Some(2_000),
        200,
        "child.exe",
        Field::Available(0.0),
        AccessStatus::Accessible,
    );
    let by_id = by_id_from(vec![older_parent.clone(), newer_dup.clone(), child.clone()]);
    let (rows, _) = project_explorer_rows(
        &by_id,
        "",
        QuickFilter::All,
        true,
        SortColumn::StartTime,
        SortDirection::Asc,
        &BTreeSet::new(),
    );

    assert_eq!(rows.len(), 3);
    assert!(matches!(
        &rows[0],
        TableDisplayRow::Process { id, depth: 0, has_children: true, .. }
            if id == &older_parent.key.id()
    ));
    assert!(matches!(
        &rows[1],
        TableDisplayRow::Process { id, depth: 1, .. } if id == &child.key.id()
    ));
    assert!(matches!(
        &rows[2],
        TableDisplayRow::Process { id, depth: 0, has_children: false, .. }
            if id == &newer_dup.key.id()
    ));
}

// ---------------------------------------------------------------------------
// Task 4: Roadmap Runtime Cache, Tick Reconciliation, Why, Search & Glossary
// ---------------------------------------------------------------------------

fn fmt_test_time(ts: TimestampMs) -> String {
    format!("T+{ts}")
}

fn make_runtime_proc(
    pid: u32,
    creation_time_ms: Option<TimestampMs>,
    ppid: u32,
    name: &str,
    access: AccessStatus,
    identity_verified: bool,
) -> ProcessRecord {
    ProcessRecord {
        key: ProcessKey {
            pid,
            creation_time_ms,
        },
        ppid,
        name: name.to_string(),
        image_path: Field::Available(format!("C:\\App\\{name}")),
        private_working_set_bytes: Field::Available(4 * 1024 * 1024),
        working_set_bytes: Field::Available(8 * 1024 * 1024),
        cpu_percent: Field::Available(1.0),
        access,
        identity_verified,
        thread_count: 4,
    }
}

#[test]
fn roadmap_cache_lru_and_historical_fallback() {
    assert_eq!(ROADMAP_LRU_CAP, 10);

    let (inspector, focus) = MockInspector::synthetic_fixture(12, 3, 4, 2, 10_000);
    let records = inspector.sample_processes().expect("fixture sample");
    let mut cache = RoadmapCache::new(2);

    let live = cache
        .build_or_get(
            &inspector,
            &records,
            &focus,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            10_000,
            5_000,
            false,
        )
        .expect("initial build should succeed");
    assert_eq!(live.mode, RoadmapMode::Live);
    assert_eq!(live.focus.key, Some(focus));

    // Cached exited focus falls back to Historical when absent from snapshot.
    let historical = cache
        .build_or_get(
            &inspector,
            &[],
            &focus,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            11_000,
            5_000,
            false,
        )
        .expect("cached exited focus should return historical");
    assert_eq!(historical.mode, RoadmapMode::Historical);

    // Insert 2 more distinct keys -> evicts oldest (focus).
    for rec in records.iter().filter(|r| r.key != focus).take(2) {
        cache
            .build_or_get(
                &inspector,
                &records,
                &rec.key,
                RoadmapOptions::default(),
                RoadmapMode::Live,
                12_000,
                5_000,
                false,
            )
            .expect("other build should succeed");
    }

    let err = cache
        .build_or_get(
            &inspector,
            &[],
            &focus,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            13_000,
            5_000,
            false,
        )
        .unwrap_err();
    assert_eq!(err, RoadmapError::FocusNotFound);

    // invalidate() clears remaining cached entries.
    cache.invalidate();
    let first_other = records.iter().find(|r| r.key != focus).unwrap().key;
    let err_after_invalidate = cache
        .build_or_get(
            &inspector,
            &[],
            &first_other,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            14_000,
            5_000,
            false,
        )
        .unwrap_err();
    assert_eq!(err_after_invalidate, RoadmapError::FocusNotFound);
}

#[test]
fn apply_tick_focus_exit_and_ancestor_ghost() {
    let (inspector, focus) = MockInspector::synthetic_fixture(10, 2, 2, 1, 10_000);
    let records = inspector.sample_processes().expect("fixture sample");
    let mut cache = RoadmapCache::new(ROADMAP_LRU_CAP);
    let mut model = cache
        .build_or_get(
            &inspector,
            &records,
            &focus,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            10_000,
            5_000,
            false,
        )
        .expect("roadmap should build");

    let parent_node = model.ancestors[0].clone();
    let parent_orig_label = parent_node.label.clone();

    // First tick: nearest ancestor exits -> MissingParent ghost + Inferred/ParentExited edge.
    let diff_anc = SnapshotDiff {
        removed: vec![RemovedRow {
            id: parent_node.id.clone(),
            key: parent_node.key.unwrap(),
            name: parent_orig_label.clone(),
        }],
        ..Default::default()
    };
    let anc_outcome: TickRoadmapOutcome =
        apply_tick_to_roadmap(&mut model, &diff_anc, 20_000, true, fmt_test_time);
    assert!(anc_outcome.changed);
    assert_eq!(anc_outcome.focus_exited_at_ms, None);
    assert_eq!(model.mode, RoadmapMode::Live);

    let ghost = &model.ancestors[0];
    assert_eq!(ghost.kind, NodeKind::MissingParent);
    assert_eq!(ghost.key, None);
    assert!(!ghost.is_alive);
    assert_eq!(ghost.exited_at_ms, Some(20_000));
    assert_eq!(ghost.state, RelationState::Inferred);
    assert_eq!(ghost.inference, Some(InferenceReason::ParentExited));
    assert_ne!(ghost.label, parent_orig_label);
    assert_eq!(ghost.subtitle, "Exited at T+20000");
    assert_eq!(ghost.evidence.observed_at_ms, 20_000);

    let edge_to_focus = model
        .ancestor_edges
        .iter()
        .find(|e| e.source == ghost.id)
        .expect("edge from exited ancestor should exist");
    assert_eq!(edge_to_focus.state, RelationState::Inferred);
    assert_eq!(edge_to_focus.inference, Some(InferenceReason::ParentExited));

    // Second tick: focus exits -> Historical mode + focus_exited_at_ms.
    let diff_focus = SnapshotDiff {
        removed: vec![RemovedRow {
            id: model.focus.id.clone(),
            key: focus,
            name: model.focus.label.clone(),
        }],
        ..Default::default()
    };
    let focus_outcome = apply_tick_to_roadmap(&mut model, &diff_focus, 21_000, true, fmt_test_time);
    assert!(focus_outcome.changed);
    assert_eq!(focus_outcome.focus_exited_at_ms, Some(21_000));
    assert_eq!(model.mode, RoadmapMode::Historical);
    assert!(!model.focus.is_alive);
    assert_eq!(model.focus.exited_at_ms, Some(21_000));

    // Subsequent tick while Historical is a no-op.
    let noop_outcome = apply_tick_to_roadmap(&mut model, &diff_focus, 22_000, true, fmt_test_time);
    assert!(!noop_outcome.changed);
    assert_eq!(noop_outcome.focus_exited_at_ms, None);
}

#[test]
fn apply_tick_show_exited_children_true_vs_false() {
    let (inspector, focus) = MockInspector::synthetic_fixture(12, 5, 2, 1, 10_000);
    let records = inspector.sample_processes().expect("fixture sample");
    let options = RoadmapOptions {
        ancestor_depth: 5,
        max_children: 3,
    };
    let mut cache = RoadmapCache::new(ROADMAP_LRU_CAP);
    let base_model = cache
        .build_or_get(
            &inspector,
            &records,
            &focus,
            options,
            RoadmapMode::Live,
            10_000,
            5_000,
            false,
        )
        .expect("roadmap should build");
    assert_eq!(base_model.children.len(), 3);
    assert_eq!(base_model.overflow_children.len(), 2);
    assert_eq!(base_model.total_children_count, 5);

    let middle_child = base_model.children[1].clone();
    let diff = SnapshotDiff {
        removed: vec![RemovedRow {
            id: middle_child.id.clone(),
            key: middle_child.key.unwrap(),
            name: middle_child.label.clone(),
        }],
        ..Default::default()
    };

    // show_exited_children = true: exited child remains dimmed with exited_at_ms.
    let mut kept_model = base_model.clone();
    let out_true = apply_tick_to_roadmap(&mut kept_model, &diff, 30_000, true, fmt_test_time);
    assert!(out_true.changed);
    assert_eq!(kept_model.children.len(), 3);
    assert_eq!(kept_model.child_edges.len(), 3);
    assert_eq!(kept_model.total_children_count, 5);
    assert!(!kept_model.children[1].is_alive);
    assert_eq!(kept_model.children[1].exited_at_ms, Some(30_000));
    assert_eq!(kept_model.children[1].subtitle, "Exited at T+30000");

    // show_exited_children = false: omitted along with edge, counts & summary update, no overflow promotion.
    let mut pruned_model = base_model;
    let first_id = pruned_model.children[0].id.clone();
    let third_id = pruned_model.children[2].id.clone();
    let out_false = apply_tick_to_roadmap(&mut pruned_model, &diff, 30_000, false, fmt_test_time);
    assert!(out_false.changed);
    let remaining_ids: Vec<&str> = pruned_model
        .children
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(remaining_ids, vec![first_id.as_str(), third_id.as_str()]);
    assert!(
        pruned_model
            .child_edges
            .iter()
            .all(|e| e.target != middle_child.id)
    );
    assert_eq!(pruned_model.child_edges.len(), 2);
    assert_eq!(pruned_model.overflow_children.len(), 2);
    assert_eq!(pruned_model.total_children_count, 4);
    assert!(pruned_model.summary_sentence.contains("4 child processes"));
}

#[test]
fn apply_tick_pid_reuse_does_not_merge_identity() {
    let focus_rec = make_runtime_proc(
        100,
        Some(500),
        0,
        "parent.exe",
        AccessStatus::Accessible,
        true,
    );
    let orig_child = make_runtime_proc(
        555,
        Some(1_000),
        100,
        "orig-child.exe",
        AccessStatus::Accessible,
        true,
    );
    let reused_proc = make_runtime_proc(
        555,
        Some(9_000),
        100,
        "reused-child.exe",
        AccessStatus::Accessible,
        true,
    );

    let inspector = MockInspector::new(vec![focus_rec.clone(), orig_child.clone()], 10_000);
    let mut cache = RoadmapCache::new(ROADMAP_LRU_CAP);
    let mut model = cache
        .build_or_get(
            &inspector,
            inspector.records(),
            &focus_rec.key,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            10_000,
            5_000,
            false,
        )
        .expect("roadmap should build");
    assert_eq!(model.children.len(), 1);
    assert_eq!(model.children[0].id, "555:1000");

    let diff = SnapshotDiff {
        removed: vec![RemovedRow {
            id: "555:1000".to_string(),
            key: orig_child.key,
            name: orig_child.name.clone(),
        }],
        added: vec![reused_proc],
        ..Default::default()
    };

    let outcome = apply_tick_to_roadmap(&mut model, &diff, 15_000, true, fmt_test_time);
    assert!(outcome.changed);
    assert_eq!(model.children.len(), 1);
    assert_eq!(model.children[0].id, "555:1000");
    assert_eq!(model.children[0].key, Some(orig_child.key));
    assert_eq!(model.children[0].label, "orig-child.exe");
    assert!(!model.children[0].is_alive);
    assert_eq!(model.children[0].exited_at_ms, Some(15_000));
}

#[test]
fn apply_tick_focus_subtitle_preserves_access_suffix() {
    let denied_proc = make_runtime_proc(
        200,
        Some(1_000),
        0,
        "protected.exe",
        AccessStatus::AccessDenied,
        true,
    );
    let unverified_proc = make_runtime_proc(
        201,
        None,
        0,
        "unverified.exe",
        AccessStatus::Accessible,
        false,
    );

    let inspector = MockInspector::new(vec![denied_proc.clone(), unverified_proc.clone()], 10_000);
    let mut cache = RoadmapCache::new(ROADMAP_LRU_CAP);

    let mut denied_model = cache
        .build_or_get(
            &inspector,
            inspector.records(),
            &denied_proc.key,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            10_000,
            5_000,
            false,
        )
        .expect("denied roadmap should build");
    let denied_diff = SnapshotDiff {
        metrics_updated: vec![MetricDelta {
            id: denied_model.focus.id.clone(),
            cpu_percent: Field::Unavailable(UnavailableReason::AccessDenied),
            private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
            working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
            thread_count: 4,
        }],
        ..Default::default()
    };
    let out1 = apply_tick_to_roadmap(&mut denied_model, &denied_diff, 11_000, true, fmt_test_time);
    assert!(out1.changed);
    assert!(denied_model.focus.subtitle.contains("(access denied)"));
    assert!(denied_model.focus.subtitle.contains("—"));

    let mut unverified_model = cache
        .build_or_get(
            &inspector,
            inspector.records(),
            &unverified_proc.key,
            RoadmapOptions::default(),
            RoadmapMode::Live,
            10_000,
            5_000,
            false,
        )
        .expect("unverified roadmap should build");
    let unverified_diff = SnapshotDiff {
        metrics_updated: vec![MetricDelta {
            id: unverified_model.focus.id.clone(),
            cpu_percent: Field::Available(12.5),
            private_working_set_bytes: Field::Available(4 * 1024 * 1024),
            working_set_bytes: Field::Available(8 * 1024 * 1024),
            thread_count: 4,
        }],
        ..Default::default()
    };
    let out2 = apply_tick_to_roadmap(
        &mut unverified_model,
        &unverified_diff,
        11_000,
        true,
        fmt_test_time,
    );
    assert!(out2.changed);
    assert!(
        unverified_model
            .focus
            .subtitle
            .contains("(identity unverified)")
    );
    assert!(unverified_model.focus.subtitle.contains("12.5%"));
}

#[test]
fn roadmap_why_synthesis_and_search_extended_fields() {
    let focus_rec = make_runtime_proc(
        400,
        Some(1_000),
        0,
        "search-host.exe",
        AccessStatus::Accessible,
        true,
    );
    let mut records = vec![focus_rec.clone()];
    for i in 0..3 {
        records.push(make_runtime_proc(
            500 + i,
            Some(2_000 + i as i64),
            400,
            &format!("child-{i}.exe"),
            AccessStatus::Accessible,
            true,
        ));
    }

    // 50 modules so item > MAX_HUB_PREVIEW_ITEMS (12) and cap at 40 are both exercised.
    let mut modules = Vec::new();
    for i in 0..50 {
        modules.push(ModuleEntry {
            name: format!("mod_{i}.dll"),
            path: format!("C:\\Sys\\mod_{i}.dll"),
            base_address: 0x1000_0000 + (i as u64) * 0x1000,
            size_bytes: 4096,
            company_name: if i == 15 {
                Some("Contoso Security".to_string())
            } else {
                Some("BulkVendor".to_string())
            },
        });
    }

    let endpoints = vec![NetworkEndpoint {
        protocol: NetProtocol::Tcp4,
        local_addr: "10.0.0.5".to_string(),
        local_port: 51_234,
        remote_addr: Some("203.0.113.9".to_string()),
        remote_port: Some(8443),
        state: Some("ESTABLISHED".to_string()),
    }];

    let services = vec![ServiceEntry {
        service_name: "AuditAgent".to_string(),
        display_name: "Audit Helper".to_string(),
        state: "PAUSED".to_string(),
        start_type: Some("MANUAL".to_string()),
    }];

    let inspector = MockInspector::new(records.clone(), 10_000)
        .with_modules(
            focus_rec.key,
            Field::Available(ModuleList {
                items: modules,
                checked_at_ms: 10_000,
                source: "Mock".to_string(),
            }),
        )
        .with_endpoints(
            focus_rec.key,
            Field::Available(EndpointList {
                items: endpoints,
                checked_at_ms: 10_000,
                source: "Mock".to_string(),
            }),
        )
        .with_services(
            focus_rec.key,
            Field::Available(ServiceList {
                items: services,
                checked_at_ms: 10_000,
                source: "Mock".to_string(),
            }),
        );

    let model = build_roadmap(RoadmapInputs {
        records,
        focus_key: focus_rec.key,
        options: RoadmapOptions {
            ancestor_depth: 5,
            max_children: 1,
        },
        mode: RoadmapMode::Live,
        observed_at_ms: 10_000,
        monitoring_started_at_ms: 5_000,
        detail: inspector.quick_detail(&focus_rec.key),
        modules: inspector.modules(&focus_rec.key, false),
        endpoints: inspector.network_endpoints(&focus_rec.key, false),
        services: inspector.services(&focus_rec.key, false),
    })
    .expect("roadmap should build");

    const { assert!(MAX_HUB_PREVIEW_ITEMS == 12) };
    assert_eq!(model.modules_hub.preview_items.len(), 12);
    assert_eq!(model.modules_hub.items.len(), 50);

    // get_node_by_id resolves virtual hub and overflow nodes.
    let hub_node = get_node_by_id(&model, &model.modules_hub.id, &fmt_test_time)
        .expect("hub node should resolve");
    assert_eq!(hub_node.kind, NodeKind::ResourceHub);
    assert_eq!(hub_node.subtitle, "Checked T+10000");

    let overflow_id = format!("overflow:{}", model.focus.id);
    let overflow_node =
        get_node_by_id(&model, &overflow_id, &fmt_test_time).expect("overflow node should resolve");
    assert_eq!(overflow_node.kind, NodeKind::ChildrenOverflow);

    // WhyTarget check on synthesized node.
    let why = WhyTarget {
        title: hub_node.label.clone(),
        subtitle: Some(hub_node.subtitle.clone()),
        state: hub_node.state,
        inference: hub_node.inference,
        evidence: hub_node.evidence.clone(),
        exited_at_ms: hub_node.exited_at_ms,
    };
    assert_eq!(why.state, RelationState::ReportedByWindows);

    // get_edge_by_id resolves both `e:` model edges and `edge:` hub/item/overflow edges.
    let model_edge_id = model.child_edges[0].id.clone();
    assert!(model_edge_id.starts_with("e:"));
    assert!(get_edge_by_id(&model, &model_edge_id).is_some());

    let hub_edge_id = format!("edge:{}->{}", model.focus.id, model.modules_hub.id);
    assert!(get_edge_by_id(&model, &hub_edge_id).is_some());

    let item_edge_id = format!("edge:{}->mod:0", model.modules_hub.id);
    let item_edge = get_edge_by_id(&model, &item_edge_id).expect("hub item edge should resolve");
    assert_eq!(item_edge.source, model.modules_hub.id);
    assert_eq!(item_edge.target, "mod:0");

    let overflow_edge_id = format!("edge:{}->{}", model.focus.id, overflow_id);
    assert!(get_edge_by_id(&model, &overflow_edge_id).is_some());

    // NotVisible hub maps edge state to Unavailable.
    let mut not_visible_model = model.clone();
    not_visible_model.network_hub.state = HubState::NotVisible;
    let nv_edge = get_edge_by_id(
        &not_visible_model,
        &format!("edge:{}->{}", model.focus.id, model.network_hub.id),
    )
    .expect("not visible hub edge should resolve");
    assert_eq!(nv_edge.state, RelationState::Unavailable);

    // Search matches remote_port, company_name (even beyond preview cap 12!), and service state.
    let collapsed = BTreeSet::new();
    let net_matches: Vec<NodeSearchMatch> = search_roadmap_nodes(&model, "8443", &collapsed, false);
    assert_eq!(net_matches.len(), 1);
    assert_eq!(net_matches[0].region, LayoutRegion::Network);
    assert_eq!(
        net_matches[0].collapsed_hub_id.as_deref(),
        Some(model.network_hub.id.as_str())
    );
    assert_eq!(net_matches[0].inspect_tab, Some(HubKind::Network));

    let mod_matches = search_roadmap_nodes(&model, "contoso security", &collapsed, false);
    assert_eq!(mod_matches.len(), 1);
    assert_eq!(mod_matches[0].region, LayoutRegion::Modules);
    assert_eq!(
        mod_matches[0].collapsed_hub_id.as_deref(),
        Some(model.modules_hub.id.as_str())
    );
    assert_eq!(mod_matches[0].inspect_tab, Some(HubKind::Modules));

    // When expanded, collapsed_hub_id is None while inspect_tab stays set even beyond item 12.
    let expanded = BTreeSet::from([model.modules_hub.id.clone()]);
    let mod_expanded_matches = search_roadmap_nodes(&model, "contoso security", &expanded, false);
    assert_eq!(mod_expanded_matches.len(), 1);
    assert_eq!(mod_expanded_matches[0].collapsed_hub_id, None);
    assert_eq!(mod_expanded_matches[0].inspect_tab, Some(HubKind::Modules));

    let svc_matches = search_roadmap_nodes(&model, "paused", &collapsed, false);
    assert_eq!(svc_matches.len(), 1);
    assert_eq!(svc_matches[0].region, LayoutRegion::Services);
    assert_eq!(svc_matches[0].inspect_tab, Some(HubKind::Services));

    // Cap at 40 results.
    let bulk_matches = search_roadmap_nodes(&model, "BulkVendor", &collapsed, false);
    assert_eq!(bulk_matches.len(), 40);
}

#[test]
fn glossary_contains_20_entries_and_filters() {
    let entries: &[GlossaryEntry] = GLOSSARY_ENTRIES;
    assert_eq!(entries.len(), 20);
    assert_eq!(entries[0].term, "PID (Process Identifier)");
    assert_eq!(entries[19].term, "Read-only & offline");

    assert_eq!(filter_glossary("").len(), 20);
    assert_eq!(filter_glossary("   ").len(), 20);

    let auth = filter_glossary("AUTHENTICODE");
    assert_eq!(auth.len(), 1);
    assert_eq!(auth[0].term, "Embedded Authenticode signature");

    let svchost = filter_glossary("svchost");
    assert_eq!(svchost.len(), 1);
    assert_eq!(svchost[0].term, "Shared service host (svchost)");

    assert!(filter_glossary("no_such_glossary_term_xyz").is_empty());
}

#[test]
fn explorer_tree_sweeps_disconnected_parent_cycles_without_sweeping_collapsed_children() {
    let root = make_explorer_proc(
        100,
        Some(1_000),
        0,
        "root.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    let child_of_root = make_explorer_proc(
        101,
        Some(2_000),
        100,
        "child.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    // Disconnected 2-node parent cycle: 200 -> 201 -> 200.
    let cycle_a = make_explorer_proc(
        200,
        Some(3_000),
        201,
        "cycle_a.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    let cycle_b = make_explorer_proc(
        201,
        Some(4_000),
        200,
        "cycle_b.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    let records = by_id_from(vec![root.clone(), child_of_root, cycle_a, cycle_b]);

    // Collapse root so child_of_root is hidden — it must NOT be swept into orphans.
    let mut collapsed = BTreeSet::new();
    collapsed.insert(root.key.id());
    let (rows, counts) = project_explorer_rows(
        &records,
        "",
        QuickFilter::All,
        true,
        SortColumn::Name,
        SortDirection::Asc,
        &collapsed,
    );
    assert_eq!(counts.total_count, 4);

    let orphan_group = rows
        .iter()
        .find_map(|row| match row {
            TableDisplayRow::Group { id, count, .. } if id == ORPHAN_GROUP_ID => Some(*count),
            _ => None,
        })
        .expect("cycle nodes must create orphan group");
    assert_eq!(
        orphan_group, 2,
        "only cycle_a and cycle_b belong in orphans"
    );

    let names: Vec<&str> = rows
        .iter()
        .filter_map(|row| match row {
            TableDisplayRow::Process { record, .. } => Some(record.name.as_str()),
            _ => None,
        })
        .collect();
    assert!(names.contains(&"root.exe"));
    assert!(names.contains(&"cycle_a.exe"));
    assert!(names.contains(&"cycle_b.exe"));
    assert!(
        !names.contains(&"child.exe"),
        "child of collapsed root must stay hidden, not leak into orphans"
    );
}

#[test]
fn search_roadmap_nodes_respects_hide_sensitive_on_module_paths() {
    let focus_rec = make_explorer_proc(
        500,
        Some(5_000),
        0,
        "app.exe",
        Field::Available(1.0),
        AccessStatus::Accessible,
    );
    let records = vec![focus_rec.clone()];
    let inspector = MockInspector::new(records.clone(), 10_000)
        .with_modules(
            focus_rec.key,
            Field::Available(ModuleList {
                items: vec![ModuleEntry {
                    name: "plugin.dll".to_string(),
                    path: r"C:\Users\SecretAlice\plugins\plugin.dll".to_string(),
                    base_address: 0x1000_0000,
                    size_bytes: 4096,
                    company_name: Some("Acme".to_string()),
                }],
                checked_at_ms: 10_000,
                source: "Mock".to_string(),
            }),
        )
        .with_endpoints(
            focus_rec.key,
            Field::Available(EndpointList {
                items: vec![],
                checked_at_ms: 10_000,
                source: "Mock".to_string(),
            }),
        )
        .with_services(
            focus_rec.key,
            Field::Available(ServiceList {
                items: vec![],
                checked_at_ms: 10_000,
                source: "Mock".to_string(),
            }),
        );
    let model = build_roadmap(RoadmapInputs {
        records,
        focus_key: focus_rec.key,
        options: RoadmapOptions::default(),
        mode: RoadmapMode::Live,
        observed_at_ms: 10_000,
        monitoring_started_at_ms: 5_000,
        detail: inspector.quick_detail(&focus_rec.key),
        modules: inspector.modules(&focus_rec.key, false),
        endpoints: inspector.network_endpoints(&focus_rec.key, false),
        services: inspector.services(&focus_rec.key, false),
    })
    .expect("build roadmap");
    let collapsed = BTreeSet::new();

    assert!(
        search_roadmap_nodes(&model, "SecretAlice", &collapsed, true).is_empty(),
        "masked path segments must not be searchable when hide_sensitive is true"
    );
    assert_eq!(
        search_roadmap_nodes(&model, "SecretAlice", &collapsed, false).len(),
        1
    );
    let by_name = search_roadmap_nodes(&model, "plugin.dll", &collapsed, true);
    assert_eq!(by_name.len(), 1);
    assert!(!by_name[0].subtitle.contains("SecretAlice"));
}
