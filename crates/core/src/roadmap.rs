//! Egocentric process relationship roadmap builder with honest evidence caps.

use crate::availability::{
    Evidence, Field, InferenceReason, RelationState, TIMESTAMP_TOLERANCE_MS, TimestampMs,
    UnavailableReason,
};
use crate::detail::{
    ElevationLevel, EndpointList, FileMetadata, ModuleEntry, ModuleList, NetworkEndpoint,
    QuickDetail, ServiceEntry, ServiceList, SignatureInfo,
};
use crate::identity::{AccessStatus, ProcessKey, ProcessRecord};
use crate::tree::{
    PARENT_EVIDENCE_LIMIT, PARENT_EVIDENCE_SOURCE, build_children_index, build_pid_index,
    classify_parent_link,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use thiserror::Error;

pub const DEFAULT_ANCESTOR_DEPTH: usize = 5;
pub const DEFAULT_MAX_CHILDREN: usize = 8;
pub const MAX_HUB_PREVIEW_ITEMS: usize = 12;

/// Capture mode associated with a rendered roadmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoadmapMode {
    Live,
    Paused,
    Historical,
}

/// Traversal and visual capping options for [`build_roadmap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RoadmapOptions {
    pub ancestor_depth: usize,
    pub max_children: usize,
}

impl Default for RoadmapOptions {
    fn default() -> Self {
        Self {
            ancestor_depth: DEFAULT_ANCESTOR_DEPTH,
            max_children: DEFAULT_MAX_CHILDREN,
        }
    }
}

impl RoadmapOptions {
    /// Clamps options into safe display/traversal bounds (`depth 1..=32`,
    /// `max_children 1..=24`).
    pub fn sanitized(&self) -> Self {
        Self {
            ancestor_depth: self.ancestor_depth.clamp(1, 32),
            max_children: self.max_children.clamp(1, 24),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    Process,
    MissingParent,
    ChildrenOverflow,
    ResourceHub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeRole {
    Focus,
    Ancestor,
    Child,
    Overflow,
    Hub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HubKind {
    Modules,
    Network,
    Services,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HubState {
    Observed,
    NoneObserved,
    NotVisible,
}

/// Compact two-line preview entry displayed inside a resource hub card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPreviewItem {
    pub id: String,
    pub primary: String,
    pub secondary: Option<String>,
}

/// Aggregated hub of modules, network endpoints, or services attached to focus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceHub<T> {
    pub id: String,
    pub kind: HubKind,
    pub label: String,
    pub state: HubState,
    pub unavailable_reason: Option<UnavailableReason>,
    pub count: usize,
    pub checked_at_ms: TimestampMs,
    pub preview_items: Vec<HubPreviewItem>,
    pub items: Vec<T>,
    pub edge_state: RelationState,
    pub evidence: Evidence,
}

/// Single node in the rendered roadmap model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapNode {
    pub id: String,
    pub kind: NodeKind,
    pub role: NodeRole,
    pub key: Option<ProcessKey>,
    pub pid: Option<u32>,
    pub label: String,
    pub subtitle: String,
    pub access: Option<AccessStatus>,
    pub identity_verified: bool,
    pub is_alive: bool,
    pub exited_at_ms: Option<TimestampMs>,
    pub state: RelationState,
    pub inference: Option<InferenceReason>,
    pub evidence: Evidence,
}

/// Directed edge connecting two roadmap nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub state: RelationState,
    pub inference: Option<InferenceReason>,
    pub label: String,
    pub evidence: Evidence,
}

/// Launch-context facts gathered for the focus process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchFacts {
    pub image_path: Field<String>,
    pub command_line: Field<String>,
    pub user: Field<String>,
    pub session_id: Field<u32>,
    pub start_time_ms: Field<TimestampMs>,
    pub elevation: Field<ElevationLevel>,
    pub signature: Option<Field<SignatureInfo>>,
    pub file_metadata: Field<FileMetadata>,
}

/// Complete egocentric roadmap view model returned to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapModel {
    pub mode: RoadmapMode,
    pub generated_at_ms: TimestampMs,
    pub monitoring_started_at_ms: TimestampMs,
    pub summary_sentence: String,
    pub focus: RoadmapNode,
    pub launch_facts: LaunchFacts,
    pub ancestors: Vec<RoadmapNode>,
    pub ancestor_edges: Vec<RoadmapEdge>,
    pub children: Vec<RoadmapNode>,
    pub child_edges: Vec<RoadmapEdge>,
    pub total_children_count: usize,
    pub overflow_children: Vec<RoadmapNode>,
    pub modules_hub: ResourceHub<ModuleEntry>,
    pub network_hub: ResourceHub<NetworkEndpoint>,
    pub services_hub: ResourceHub<ServiceEntry>,
    pub limits: Vec<String>,
    pub can_extend_ancestors: bool,
}

/// Error returned when a roadmap cannot be constructed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RoadmapError {
    #[error("the focus process is not in the current snapshot")]
    FocusNotFound,
}

/// Input bundle for [`build_roadmap`].
#[derive(Debug, Clone)]
pub struct RoadmapInputs {
    pub records: Vec<ProcessRecord>,
    pub focus_key: ProcessKey,
    pub options: RoadmapOptions,
    pub mode: RoadmapMode,
    pub observed_at_ms: TimestampMs,
    pub monitoring_started_at_ms: TimestampMs,
    pub detail: QuickDetail,
    pub modules: Field<ModuleList>,
    pub endpoints: Field<EndpointList>,
    pub services: Field<ServiceList>,
}

fn process_subtitle(record: &ProcessRecord) -> String {
    match record.access {
        AccessStatus::Accessible => {
            if record.identity_verified && record.key.is_verified() {
                format!("PID {}", record.pid())
            } else {
                format!("PID {} (identity unverified)", record.pid())
            }
        }
        AccessStatus::AccessDenied => format!("PID {} (access denied)", record.pid()),
        AccessStatus::ExitedDuringEnumeration => {
            format!("PID {} (exited during scan)", record.pid())
        }
    }
}

fn edge_label(state: RelationState, inference: Option<InferenceReason>) -> String {
    match inference {
        Some(reason) => format!("{} ({})", state.label(), reason.short_label()),
        None => state.label().to_string(),
    }
}

fn build_focus_evidence(focus: &ProcessRecord, observed_at_ms: TimestampMs) -> Evidence {
    let note = if focus.key.is_verified() {
        format!(
            "Focused on {} (PID {}) from the current snapshot.",
            focus.name,
            focus.pid()
        )
    } else {
        format!(
            "Focused on {} (PID {}) with unavailable creation time; PID-reuse protection is limited.",
            focus.name,
            focus.pid()
        )
    };
    Evidence {
        source: PARENT_EVIDENCE_SOURCE.into(),
        observed_at_ms,
        note,
        limit: PARENT_EVIDENCE_LIMIT.into(),
        technical_detail: None,
    }
}

fn build_launch_facts(focus: &ProcessRecord, detail: QuickDetail) -> LaunchFacts {
    let start_time_ms = match focus.key.creation_time_ms {
        Some(ts) => Field::Available(ts),
        None => match focus.access {
            AccessStatus::ExitedDuringEnumeration => {
                Field::Unavailable(UnavailableReason::ProcessExited)
            }
            _ => Field::Unavailable(UnavailableReason::AccessDenied),
        },
    };

    LaunchFacts {
        image_path: detail.image_path,
        command_line: detail.command_line,
        user: detail.user,
        session_id: detail.session_id,
        start_time_ms,
        elevation: detail.elevation,
        signature: detail.signature,
        file_metadata: detail.file_metadata,
    }
}

struct HubSpec<'a> {
    id: &'a str,
    kind: HubKind,
    label: &'a str,
    default_source: &'a str,
    default_limit: &'a str,
    observed_at_ms: TimestampMs,
}

fn build_hub<T, F>(
    spec: HubSpec<'_>,
    data: Field<(Vec<T>, TimestampMs, String)>,
    preview_fn: F,
) -> ResourceHub<T>
where
    F: Fn(&T, usize) -> HubPreviewItem,
{
    let HubSpec {
        id,
        kind,
        label,
        default_source,
        default_limit,
        observed_at_ms,
    } = spec;
    match data {
        Field::Available((items, checked_at_ms, source)) => {
            let count = items.len();
            let state = if count == 0 {
                HubState::NoneObserved
            } else {
                HubState::Observed
            };
            let preview_items: Vec<HubPreviewItem> = items
                .iter()
                .take(MAX_HUB_PREVIEW_ITEMS)
                .enumerate()
                .map(|(idx, item)| preview_fn(item, idx))
                .collect();
            let note = if count == 0 {
                format!("No {label} were observed for this process in the snapshot.")
            } else if count > MAX_HUB_PREVIEW_ITEMS {
                format!(
                    "Observed {count} {label}; showing the first {MAX_HUB_PREVIEW_ITEMS} in preview."
                )
            } else {
                format!("Observed {count} {label} for this process.")
            };

            ResourceHub {
                id: id.to_string(),
                kind,
                label: label.to_string(),
                state,
                unavailable_reason: None,
                count,
                checked_at_ms,
                preview_items,
                items,
                edge_state: RelationState::ReportedByWindows,
                evidence: Evidence {
                    source,
                    observed_at_ms: checked_at_ms,
                    note,
                    limit: default_limit.to_string(),
                    technical_detail: Some(format!("count={count}")),
                },
            }
        }
        Field::Unavailable(reason) => ResourceHub {
            id: id.to_string(),
            kind,
            label: label.to_string(),
            state: HubState::NotVisible,
            unavailable_reason: Some(reason),
            count: 0,
            checked_at_ms: observed_at_ms,
            preview_items: Vec::new(),
            items: Vec::new(),
            edge_state: RelationState::Unavailable,
            evidence: Evidence {
                source: default_source.to_string(),
                observed_at_ms,
                note: reason.plain_text(),
                limit: default_limit.to_string(),
                technical_detail: reason
                    .technical_code()
                    .map(|code| format!("Windows error {code}")),
            },
        },
    }
}

fn format_endpoint_preview(ep: &NetworkEndpoint, idx: usize) -> HubPreviewItem {
    let proto = match ep.protocol {
        crate::detail::NetProtocol::Tcp4 => "TCP4",
        crate::detail::NetProtocol::Tcp6 => "TCP6",
        crate::detail::NetProtocol::Udp4 => "UDP4",
        crate::detail::NetProtocol::Udp6 => "UDP6",
    };
    let primary = format!("{proto} {}:{}", ep.local_addr, ep.local_port);
    let secondary = match (&ep.remote_addr, ep.remote_port, &ep.state) {
        (Some(addr), Some(port), Some(state)) => Some(format!("{addr}:{port} ({state})")),
        (Some(addr), Some(port), None) => Some(format!("{addr}:{port}")),
        (_, _, Some(state)) => Some(state.clone()),
        _ => None,
    };
    HubPreviewItem {
        id: format!("net:{idx}"),
        primary,
        secondary,
    }
}

fn build_summary_sentence(
    focus: &ProcessRecord,
    first_parent: Option<(&RoadmapNode, &RoadmapEdge)>,
    total_children_count: usize,
    modules_hub: &ResourceHub<ModuleEntry>,
    network_hub: &ResourceHub<NetworkEndpoint>,
    services_hub: &ResourceHub<ServiceEntry>,
) -> String {
    let parent_clause = match first_parent {
        None => "has no reported parent".to_string(),
        Some((node, edge)) => match (node.kind, edge.inference) {
            (NodeKind::MissingParent, Some(InferenceReason::PidReused)) => format!(
                "reports PID {} as its parent, but that PID was reused after the original parent exited",
                node.pid.unwrap_or(focus.ppid)
            ),
            (NodeKind::MissingParent, _) => format!(
                "reports PID {} as its parent, which has already exited",
                node.pid.unwrap_or(focus.ppid)
            ),
            (_, Some(reason)) => format!(
                "links to {} (PID {}) as an inferred parent ({})",
                node.label,
                node.pid.unwrap_or(focus.ppid),
                reason.short_label()
            ),
            (_, None) => format!(
                "has reported parent {} (PID {})",
                node.label,
                node.pid.unwrap_or(focus.ppid)
            ),
        },
    };

    let children_clause = match total_children_count {
        0 => "no child processes observed".to_string(),
        1 => "1 child process".to_string(),
        n => format!("{n} child processes"),
    };

    let hub_part = |singular: &str, plural: &str, state: HubState, count: usize| match state {
        HubState::Observed if count == 1 => format!("1 {singular}"),
        HubState::Observed => format!("{count} {plural}"),
        HubState::NoneObserved => format!("no {plural} observed"),
        HubState::NotVisible => format!("{plural} not visible"),
    };

    format!(
        "{} (PID {}) {parent_clause}, {children_clause}, {}, {}, and {}.",
        focus.name,
        focus.pid(),
        hub_part("module", "modules", modules_hub.state, modules_hub.count),
        hub_part(
            "network endpoint",
            "network endpoints",
            network_hub.state,
            network_hub.count
        ),
        hub_part(
            "service",
            "services",
            services_hub.state,
            services_hub.count
        ),
    )
}

/// Builds the egocentric [`RoadmapModel`] for a single focus process.
pub fn build_roadmap(inputs: RoadmapInputs) -> Result<RoadmapModel, RoadmapError> {
    let options = inputs.options.sanitized();
    let by_pid = build_pid_index(&inputs.records);
    let children_idx = build_children_index(&inputs.records);

    let focus = inputs
        .records
        .iter()
        .find(|r| r.key == inputs.focus_key)
        .ok_or(RoadmapError::FocusNotFound)?;
    let focus_id = focus.key.id();

    let focus_node = RoadmapNode {
        id: focus_id.clone(),
        kind: NodeKind::Process,
        role: NodeRole::Focus,
        key: Some(focus.key),
        pid: Some(focus.pid()),
        label: focus.name.clone(),
        subtitle: process_subtitle(focus),
        access: Some(focus.access),
        identity_verified: focus.identity_verified,
        is_alive: focus.access != AccessStatus::ExitedDuringEnumeration,
        exited_at_ms: None,
        state: RelationState::ReportedByWindows,
        inference: None,
        evidence: build_focus_evidence(focus, inputs.observed_at_ms),
    };

    let mut limits = vec![
        format!(
            "Observed at {} ms (monitoring started at {} ms). Processes that started and exited between samples may be missed.",
            inputs.observed_at_ms, inputs.monitoring_started_at_ms
        ),
        "File handles and live file/registry activity are not collected in ProcessLens v0.2.0-alpha.1."
            .to_string(),
    ];

    match inputs.mode {
        RoadmapMode::Paused => {
            limits.push("Updates are paused; showing the last captured snapshot.".to_string());
        }
        RoadmapMode::Historical => {
            limits.push(
                "Historical view of an earlier snapshot; live process states may have changed."
                    .to_string(),
            );
        }
        RoadmapMode::Live => {}
    }

    if !focus.key.is_verified() {
        limits.push(
            "Focus creation time is unavailable; PID-reuse protection cannot be guaranteed for this process."
                .to_string(),
        );
    }

    // ---- Ancestor chain (nearest parent first) with O(N) lookup & cycle guard.
    let mut ancestors = Vec::new();
    let mut ancestor_edges = Vec::new();
    let mut visited_pids: HashSet<u32> = HashSet::from([focus.pid()]);
    let mut can_extend_ancestors = false;

    let mut current = focus;
    let mut current_id = focus_id.clone();

    for step in 0..options.ancestor_depth {
        let parent_pid = current.ppid;
        if parent_pid == 0 {
            break;
        }
        if visited_pids.contains(&parent_pid) {
            limits.push(
                "Parent chain stopped: a cycle was detected in the reported PPIDs.".to_string(),
            );
            break;
        }

        let Some(summary) =
            classify_parent_link(current, &by_pid, &inputs.records, inputs.observed_at_ms)
        else {
            break;
        };

        match summary.parent_key {
            Some(parent_key) => {
                let Some(&parent_idx) = by_pid.get(&parent_key.pid) else {
                    break;
                };
                let parent = &inputs.records[parent_idx];
                let parent_id = parent.key.id();

                ancestors.push(RoadmapNode {
                    id: parent_id.clone(),
                    kind: NodeKind::Process,
                    role: NodeRole::Ancestor,
                    key: Some(parent.key),
                    pid: Some(parent.pid()),
                    label: parent.name.clone(),
                    subtitle: process_subtitle(parent),
                    access: Some(parent.access),
                    identity_verified: parent.identity_verified,
                    is_alive: parent.access != AccessStatus::ExitedDuringEnumeration,
                    exited_at_ms: None,
                    state: summary.state,
                    inference: summary.inference,
                    evidence: summary.evidence.clone(),
                });

                ancestor_edges.push(RoadmapEdge {
                    id: format!("e:{parent_id}->{current_id}"),
                    source: parent_id.clone(),
                    target: current_id.clone(),
                    state: summary.state,
                    inference: summary.inference,
                    label: edge_label(summary.state, summary.inference),
                    evidence: summary.evidence,
                });

                visited_pids.insert(parent.pid());
                current = parent;
                current_id = parent_id;

                if step + 1 == options.ancestor_depth
                    && current.key.is_verified()
                    && current.ppid != 0
                    && !visited_pids.contains(&current.ppid)
                {
                    can_extend_ancestors = true;
                }
            }
            None => {
                let ghost_id = format!("ghost:{current_id}");
                let ghost_label = match summary.inference {
                    Some(InferenceReason::PidReused) => {
                        format!("Original parent exited (PID {parent_pid} reused)")
                    }
                    _ => format!("Parent exited (PID {parent_pid})"),
                };
                let ghost_subtitle = match summary.inference {
                    Some(InferenceReason::PidReused) => {
                        format!("PID {parent_pid} belongs to a newer process")
                    }
                    _ => format!("PID {parent_pid} not in snapshot"),
                };

                ancestors.push(RoadmapNode {
                    id: ghost_id.clone(),
                    kind: NodeKind::MissingParent,
                    role: NodeRole::Ancestor,
                    key: None,
                    pid: Some(parent_pid),
                    label: ghost_label,
                    subtitle: ghost_subtitle,
                    access: None,
                    identity_verified: false,
                    is_alive: false,
                    exited_at_ms: None,
                    state: summary.state,
                    inference: summary.inference,
                    evidence: summary.evidence.clone(),
                });

                ancestor_edges.push(RoadmapEdge {
                    id: format!("e:{ghost_id}->{current_id}"),
                    source: ghost_id,
                    target: current_id,
                    state: summary.state,
                    inference: summary.inference,
                    label: edge_label(summary.state, summary.inference),
                    evidence: summary.evidence,
                });
                break;
            }
        }
    }

    // ---- Direct children of focus via O(N) children index.
    let mut reused_ppid_count = 0usize;
    let mut filtered_children: Vec<&ProcessRecord> = Vec::new();

    if let Some(indices) = children_idx.get(&focus.pid()) {
        for &idx in indices {
            let child = &inputs.records[idx];
            if child.key == focus.key || child.pid() == focus.pid() {
                continue;
            }
            if visited_pids.contains(&child.pid()) {
                continue;
            }
            if let (Some(focus_ts), Some(child_ts)) =
                (focus.key.creation_time_ms, child.key.creation_time_ms)
                && focus_ts - child_ts > TIMESTAMP_TOLERANCE_MS
            {
                reused_ppid_count += 1;
                continue;
            }
            filtered_children.push(child);
        }
    }

    filtered_children.sort_by(|a, b| {
        (
            a.key.creation_time_ms.unwrap_or(i64::MAX),
            a.pid(),
            a.name.as_str(),
        )
            .cmp(&(
                b.key.creation_time_ms.unwrap_or(i64::MAX),
                b.pid(),
                b.name.as_str(),
            ))
    });

    if reused_ppid_count > 0 {
        limits.push(format!(
            "{reused_ppid_count} process(es) report PID {} as parent but started before the focus process. They likely belong to an earlier owner of this PID and are not shown as children.",
            focus.pid()
        ));
    }

    let total_children_count = filtered_children.len();
    let mut children = Vec::new();
    let mut child_edges = Vec::new();
    let mut overflow_children = Vec::new();

    for (pos, child) in filtered_children.into_iter().enumerate() {
        let link = classify_parent_link(child, &by_pid, &inputs.records, inputs.observed_at_ms);
        let (state, inference, evidence) = match link {
            Some(summary) => (summary.state, summary.inference, summary.evidence),
            None => (
                RelationState::Inferred,
                Some(InferenceReason::TimestampsUnavailable),
                Evidence {
                    source: PARENT_EVIDENCE_SOURCE.into(),
                    observed_at_ms: inputs.observed_at_ms,
                    note: format!(
                        "{} (PID {}) reports PID {} as its parent.",
                        child.name,
                        child.pid(),
                        focus.pid()
                    ),
                    limit: PARENT_EVIDENCE_LIMIT.into(),
                    technical_detail: None,
                },
            ),
        };

        let child_id = child.key.id();
        if pos < options.max_children {
            children.push(RoadmapNode {
                id: child_id.clone(),
                kind: NodeKind::Process,
                role: NodeRole::Child,
                key: Some(child.key),
                pid: Some(child.pid()),
                label: child.name.clone(),
                subtitle: process_subtitle(child),
                access: Some(child.access),
                identity_verified: child.identity_verified,
                is_alive: child.access != AccessStatus::ExitedDuringEnumeration,
                exited_at_ms: None,
                state,
                inference,
                evidence: evidence.clone(),
            });
            child_edges.push(RoadmapEdge {
                id: format!("e:{focus_id}->{child_id}"),
                source: focus_id.clone(),
                target: child_id,
                state,
                inference,
                label: edge_label(state, inference),
                evidence,
            });
        } else {
            overflow_children.push(RoadmapNode {
                id: child_id,
                kind: NodeKind::Process,
                role: NodeRole::Overflow,
                key: Some(child.key),
                pid: Some(child.pid()),
                label: child.name.clone(),
                subtitle: process_subtitle(child),
                access: Some(child.access),
                identity_verified: child.identity_verified,
                is_alive: child.access != AccessStatus::ExitedDuringEnumeration,
                exited_at_ms: None,
                state,
                inference,
                evidence,
            });
        }
    }

    if !overflow_children.is_empty() {
        limits.push(format!(
            "Showing {} of {total_children_count} children; {} additional child process(es) are in overflow.",
            children.len(),
            overflow_children.len()
        ));
    }

    // ---- Resource hubs.
    let modules_hub = build_hub(
        HubSpec {
            id: &format!("hub:modules:{focus_id}"),
            kind: HubKind::Modules,
            label: "modules",
            default_source: "CreateToolhelp32Snapshot (TH32CS_SNAPMODULE)",
            default_limit: "Modules reflect DLLs mapped at observation time; dynamically loaded or unloaded libraries between samples can be missed.",
            observed_at_ms: inputs.observed_at_ms,
        },
        inputs.modules.map(|m| (m.items, m.checked_at_ms, m.source)),
        |entry, idx| HubPreviewItem {
            id: format!("mod:{idx}"),
            primary: entry.name.clone(),
            secondary: entry
                .company_name
                .clone()
                .or_else(|| Some(entry.path.clone())),
        },
    );

    let network_hub = build_hub(
        HubSpec {
            id: &format!("hub:network:{focus_id}"),
            kind: HubKind::Network,
            label: "network endpoints",
            default_source: "GetExtendedTcpTable / GetExtendedUdpTable",
            default_limit: "Shows open sockets attributed to this PID at observation time, not packet contents or historical connections.",
            observed_at_ms: inputs.observed_at_ms,
        },
        inputs
            .endpoints
            .map(|e| (e.items, e.checked_at_ms, e.source)),
        format_endpoint_preview,
    );

    let services_hub = build_hub(
        HubSpec {
            id: &format!("hub:services:{focus_id}"),
            kind: HubKind::Services,
            label: "services",
            default_source: "EnumServicesStatusExW (SCM)",
            default_limit: "Shows Windows services hosted inside this process at observation time.",
            observed_at_ms: inputs.observed_at_ms,
        },
        inputs
            .services
            .map(|s| (s.items, s.checked_at_ms, s.source)),
        |entry, idx| HubPreviewItem {
            id: format!("svc:{idx}"),
            primary: entry.display_name.clone(),
            secondary: Some(format!("{} ({})", entry.service_name, entry.state)),
        },
    );

    let first_parent = ancestors.first().zip(ancestor_edges.first());
    let summary_sentence = build_summary_sentence(
        focus,
        first_parent,
        total_children_count,
        &modules_hub,
        &network_hub,
        &services_hub,
    );

    Ok(RoadmapModel {
        mode: inputs.mode,
        generated_at_ms: inputs.observed_at_ms,
        monitoring_started_at_ms: inputs.monitoring_started_at_ms,
        summary_sentence,
        focus: focus_node,
        launch_facts: build_launch_facts(focus, inputs.detail),
        ancestors,
        ancestor_edges,
        children,
        child_edges,
        total_children_count,
        overflow_children,
        modules_hub,
        network_hub,
        services_hub,
        limits,
        can_extend_ancestors,
    })
}
