//! Pure roadmap runtime cache, live-tick reconciliation, Why? target lookup, and search.

use crate::availability::{Evidence, InferenceReason, RelationState, TimestampMs};
use crate::detail::NetProtocol;
use crate::format::{format_cpu, state_label};
use crate::identity::{AccessStatus, ProcessKey, ProcessRecord, SnapshotDiff};
use crate::inspector::SystemInspector;
use crate::layout::LayoutRegion;
use crate::roadmap::{
    HubKind, HubState, NodeKind, NodeRole, ResourceHub, RoadmapEdge, RoadmapError, RoadmapInputs,
    RoadmapMode, RoadmapModel, RoadmapNode, RoadmapOptions, build_roadmap,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

/// Default LRU capacity for [`RoadmapCache`].
pub const ROADMAP_LRU_CAP: usize = 10;

const MAX_SEARCH_MATCHES: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    process: ProcessKey,
    ancestor_depth: usize,
    max_children: usize,
}

/// Bounded LRU cache for semantic [`RoadmapModel`] instances with historical fallback.
#[derive(Debug, Clone)]
pub struct RoadmapCache {
    capacity: usize,
    entries: HashMap<CacheKey, RoadmapModel>,
    order: VecDeque<CacheKey>,
}

impl Default for RoadmapCache {
    fn default() -> Self {
        Self::new(ROADMAP_LRU_CAP)
    }
}

impl RoadmapCache {
    /// Creates a cache bounded to at least 1 entry.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Clears all cached roadmaps.
    pub fn invalidate(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    fn touch(&mut self, key: &CacheKey) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.clone());
    }

    fn insert(&mut self, key: CacheKey, model: RoadmapModel) {
        self.touch(&key);
        self.entries.insert(key, model);
        while self.entries.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }

    /// Returns a cached roadmap when `!refresh` (falling back to [`RoadmapMode::Historical`]
    /// if the focus exited), or builds and caches a fresh one from `inspector`.
    #[allow(clippy::too_many_arguments)]
    pub fn build_or_get<I: SystemInspector + ?Sized>(
        &mut self,
        inspector: &I,
        records: &[ProcessRecord],
        focus_key: &ProcessKey,
        options: RoadmapOptions,
        mode: RoadmapMode,
        observed_at_ms: TimestampMs,
        monitoring_started_at_ms: TimestampMs,
        refresh: bool,
    ) -> Result<RoadmapModel, RoadmapError> {
        let sanitized = options.sanitized();
        let cache_key = CacheKey {
            process: *focus_key,
            ancestor_depth: sanitized.ancestor_depth,
            max_children: sanitized.max_children,
        };

        let exists_in_snapshot = records.iter().any(|r| &r.key == focus_key);

        if !refresh && let Some(cached) = self.entries.get(&cache_key).cloned() {
            self.touch(&cache_key);
            let mut updated = cached;
            updated.mode = if exists_in_snapshot {
                mode
            } else {
                RoadmapMode::Historical
            };
            return Ok(updated);
        }

        if !exists_in_snapshot {
            return Err(RoadmapError::FocusNotFound);
        }

        let detail = inspector.quick_detail(focus_key);
        let modules = inspector.modules(focus_key, refresh);
        let endpoints = inspector.network_endpoints(focus_key, refresh);
        let services = inspector.services(focus_key, refresh);

        let model = build_roadmap(RoadmapInputs {
            records: records.to_vec(),
            focus_key: *focus_key,
            options: sanitized,
            mode,
            observed_at_ms,
            monitoring_started_at_ms,
            detail,
            modules,
            endpoints,
            services,
        })?;

        self.insert(cache_key, model.clone());
        Ok(model)
    }
}

/// Evidence payload displayed in the "Why?" provenance drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhyTarget {
    pub title: String,
    pub subtitle: Option<String>,
    pub state: RelationState,
    pub inference: Option<InferenceReason>,
    pub evidence: Evidence,
    pub exited_at_ms: Option<TimestampMs>,
}

impl WhyTarget {
    /// Builds a [`WhyTarget`] for a resolved roadmap node.
    pub fn from_node(node: &RoadmapNode) -> Self {
        Self {
            title: node.label.clone(),
            subtitle: Some(node.subtitle.clone()),
            state: node.state,
            inference: node.inference,
            evidence: node.evidence.clone(),
            exited_at_ms: node.exited_at_ms,
        }
    }

    /// Builds a [`WhyTarget`] for a resolved roadmap edge.
    pub fn from_edge(edge: &RoadmapEdge) -> Self {
        Self {
            title: if edge.label.is_empty() {
                "Relationship link".to_string()
            } else {
                edge.label.clone()
            },
            subtitle: None,
            state: edge.state,
            inference: edge.inference,
            evidence: edge.evidence.clone(),
            exited_at_ms: None,
        }
    }
}

/// Single search hit inside an open [`RoadmapModel`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeSearchMatch {
    pub id: String,
    pub label: String,
    pub subtitle: String,
    pub region: LayoutRegion,
    pub collapsed_hub_id: Option<String>,
    pub inspect_tab: Option<HubKind>,
}

/// Result summary returned by [`apply_tick_to_roadmap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TickRoadmapOutcome {
    pub changed: bool,
    pub focus_exited_at_ms: Option<TimestampMs>,
}

fn focus_access_suffix(focus: &RoadmapNode) -> &'static str {
    match focus.access {
        Some(AccessStatus::AccessDenied) => " (access denied)",
        Some(AccessStatus::ExitedDuringEnumeration) => " (exited during scan)",
        Some(AccessStatus::Accessible) => {
            if focus.identity_verified && focus.key.is_some_and(|k| k.is_verified()) {
                ""
            } else {
                " (identity unverified)"
            }
        }
        None => {
            if focus.subtitle.contains("(access denied)") {
                " (access denied)"
            } else if focus.subtitle.contains("(identity unverified)") {
                " (identity unverified)"
            } else if focus.subtitle.contains("(exited during scan)") {
                " (exited during scan)"
            } else {
                ""
            }
        }
    }
}

fn rebuild_summary_sentence(model: &RoadmapModel) -> String {
    let first_parent = model.ancestors.first().zip(model.ancestor_edges.first());
    let focus_pid = model.focus.pid.unwrap_or(0);
    let parent_clause = match first_parent {
        None => "has no reported parent".to_string(),
        Some((node, edge)) => match (node.kind, edge.inference) {
            (NodeKind::MissingParent, Some(InferenceReason::PidReused)) => format!(
                "reports PID {} as its parent, but that PID was reused after the original parent exited",
                node.pid.unwrap_or(0)
            ),
            (NodeKind::MissingParent, _) => format!(
                "reports PID {} as its parent, which has already exited",
                node.pid.unwrap_or(0)
            ),
            (_, Some(reason)) => format!(
                "links to {} (PID {}) as an inferred parent ({})",
                node.label,
                node.pid.unwrap_or(0),
                reason.short_label()
            ),
            (_, None) => format!(
                "has reported parent {} (PID {})",
                node.label,
                node.pid.unwrap_or(0)
            ),
        },
    };

    let children_clause = match model.total_children_count {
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
        "{} (PID {focus_pid}) {parent_clause}, {children_clause}, {}, {}, and {}.",
        model.focus.label,
        hub_part(
            "module",
            "modules",
            model.modules_hub.state,
            model.modules_hub.count
        ),
        hub_part(
            "network endpoint",
            "network endpoints",
            model.network_hub.state,
            model.network_hub.count
        ),
        hub_part(
            "service",
            "services",
            model.services_hub.state,
            model.services_hub.count
        ),
    )
}

/// Applies live snapshot diff updates to an open [`RoadmapModel`] in place without
/// shifting surviving nodes or merging reused-PID identities.
pub fn apply_tick_to_roadmap<F: Fn(TimestampMs) -> String>(
    model: &mut RoadmapModel,
    diff: &SnapshotDiff,
    sampled_at_ms: TimestampMs,
    show_exited_children: bool,
    format_time: F,
) -> TickRoadmapOutcome {
    if model.mode == RoadmapMode::Historical {
        return TickRoadmapOutcome {
            changed: false,
            focus_exited_at_ms: None,
        };
    }

    let removed_ids: HashSet<&str> = diff.removed.iter().map(|r| r.id.as_str()).collect();
    let mut changed = false;
    let mut focus_exited_at_ms = None;

    if removed_ids.contains(model.focus.id.as_str()) {
        model.mode = RoadmapMode::Historical;
        model.focus.is_alive = false;
        model.focus.exited_at_ms = Some(sampled_at_ms);
        focus_exited_at_ms = Some(sampled_at_ms);
        changed = true;
    } else if let Some(delta) = diff.metrics_updated.iter().find(|d| d.id == model.focus.id) {
        let cpu_text = format_cpu(delta.cpu_percent.as_ref().ok().copied());
        let suffix = focus_access_suffix(&model.focus);
        let new_subtitle = match model.focus.pid {
            Some(pid) => format!("PID {pid}{suffix} · {cpu_text}"),
            None => format!("{cpu_text}{suffix}"),
        };
        if model.focus.subtitle != new_subtitle {
            model.focus.subtitle = new_subtitle;
            changed = true;
        }
    }

    let time_str = format_time(sampled_at_ms);
    let mut ancestor_changed = false;
    for ancestor in &mut model.ancestors {
        if ancestor.kind == NodeKind::Process && removed_ids.contains(ancestor.id.as_str()) {
            let orig_label = ancestor.label.clone();
            ancestor.kind = NodeKind::MissingParent;
            ancestor.key = None;
            ancestor.is_alive = false;
            ancestor.exited_at_ms = Some(sampled_at_ms);
            ancestor.state = RelationState::Inferred;
            ancestor.inference = Some(InferenceReason::ParentExited);
            ancestor.label = match ancestor.pid {
                Some(pid) => format!("Parent exited (PID {pid})"),
                None => "Parent exited".to_string(),
            };
            ancestor.subtitle = format!("Exited at {time_str}");
            ancestor.evidence.observed_at_ms = sampled_at_ms;
            ancestor.evidence.note = match ancestor.pid {
                Some(pid) => format!(
                    "Parent {orig_label} (PID {pid}) exited at {time_str} while monitoring."
                ),
                None => format!("Parent {orig_label} exited at {time_str} while monitoring."),
            };
            ancestor_changed = true;
            changed = true;
        }
    }

    if ancestor_changed {
        let missing_ids: HashSet<String> = model
            .ancestors
            .iter()
            .filter(|a| a.kind == NodeKind::MissingParent)
            .map(|a| a.id.clone())
            .collect();
        for edge in &mut model.ancestor_edges {
            if missing_ids.contains(&edge.source) && edge.state == RelationState::ReportedByWindows
            {
                edge.state = RelationState::Inferred;
                edge.inference = Some(InferenceReason::ParentExited);
                edge.label =
                    state_label(RelationState::Inferred, Some(InferenceReason::ParentExited));
                changed = true;
            }
        }
    }

    let mut children_pruned = false;
    if show_exited_children {
        for child in model
            .children
            .iter_mut()
            .chain(model.overflow_children.iter_mut())
        {
            if child.is_alive && removed_ids.contains(child.id.as_str()) {
                child.is_alive = false;
                child.exited_at_ms = Some(sampled_at_ms);
                child.subtitle = format!("Exited at {time_str}");
                changed = true;
            }
        }
    } else {
        let prev_children_len = model.children.len();
        let prev_overflow_len = model.overflow_children.len();
        model
            .children
            .retain(|c| !removed_ids.contains(c.id.as_str()));
        model
            .overflow_children
            .retain(|c| !removed_ids.contains(c.id.as_str()));
        model
            .child_edges
            .retain(|e| !removed_ids.contains(e.target.as_str()));

        if model.children.len() != prev_children_len
            || model.overflow_children.len() != prev_overflow_len
        {
            model.total_children_count = model.children.len() + model.overflow_children.len();
            children_pruned = true;
            changed = true;
        }
    }

    if ancestor_changed || children_pruned {
        model.summary_sentence = rebuild_summary_sentence(model);
    }

    TickRoadmapOutcome {
        changed,
        focus_exited_at_ms,
    }
}

fn synthesize_hub_node<T>(
    hub: &ResourceHub<T>,
    focus_pid: Option<u32>,
    format_time: &dyn Fn(TimestampMs) -> String,
) -> RoadmapNode {
    let subtitle = match hub.state {
        HubState::NotVisible => "Not visible".to_string(),
        HubState::NoneObserved => format!("None observed ({})", format_time(hub.checked_at_ms)),
        HubState::Observed => format!("Checked {}", format_time(hub.checked_at_ms)),
    };
    RoadmapNode {
        id: hub.id.clone(),
        kind: NodeKind::ResourceHub,
        role: NodeRole::Hub,
        key: None,
        pid: focus_pid,
        label: format!("{} ({})", hub.label, hub.count),
        subtitle,
        access: None,
        identity_verified: true,
        is_alive: true,
        exited_at_ms: None,
        state: if hub.state == HubState::NotVisible {
            RelationState::Unavailable
        } else {
            hub.edge_state
        },
        inference: None,
        evidence: hub.evidence.clone(),
    }
}

fn overflow_evidence(model: &RoadmapModel) -> Evidence {
    Evidence {
        source: "Snapshot PPID + creation time".to_string(),
        observed_at_ms: model.generated_at_ms,
        note: format!(
            "{} children observed; showing the first {} on the map to keep it readable.",
            model.total_children_count,
            model.children.len()
        ),
        limit: "Full list is available in the side panel and List view.".to_string(),
        technical_detail: Some(format!(
            "visible={} overflow={}",
            model.children.len(),
            model.overflow_children.len()
        )),
    }
}

/// Resolves a node by ID, synthesizing virtual nodes for resource hubs and child overflow.
pub fn get_node_by_id(
    model: &RoadmapModel,
    id: &str,
    format_time: &dyn Fn(TimestampMs) -> String,
) -> Option<RoadmapNode> {
    if model.focus.id == id {
        return Some(model.focus.clone());
    }
    if let Some(anc) = model.ancestors.iter().find(|a| a.id == id) {
        return Some(anc.clone());
    }
    if let Some(child) = model.children.iter().find(|c| c.id == id) {
        return Some(child.clone());
    }
    if let Some(over) = model.overflow_children.iter().find(|c| c.id == id) {
        return Some(over.clone());
    }
    if model.modules_hub.id == id {
        return Some(synthesize_hub_node(
            &model.modules_hub,
            model.focus.pid,
            format_time,
        ));
    }
    if model.network_hub.id == id {
        return Some(synthesize_hub_node(
            &model.network_hub,
            model.focus.pid,
            format_time,
        ));
    }
    if model.services_hub.id == id {
        return Some(synthesize_hub_node(
            &model.services_hub,
            model.focus.pid,
            format_time,
        ));
    }
    if id == format!("overflow:{}", model.focus.id) {
        return Some(RoadmapNode {
            id: id.to_string(),
            kind: NodeKind::ChildrenOverflow,
            role: NodeRole::Overflow,
            key: None,
            pid: model.focus.pid,
            label: format!("+{} more children", model.overflow_children.len()),
            subtitle: format!("Total {}", model.total_children_count),
            access: None,
            identity_verified: true,
            is_alive: true,
            exited_at_ms: None,
            state: RelationState::ReportedByWindows,
            inference: None,
            evidence: overflow_evidence(model),
        });
    }
    None
}

fn hub_edge_if_matches<T>(hub: &ResourceHub<T>, focus_id: &str, id: &str) -> Option<RoadmapEdge> {
    let state = if hub.state == HubState::NotVisible {
        RelationState::Unavailable
    } else {
        hub.edge_state
    };
    if id == format!("edge:{focus_id}->{}", hub.id) {
        return Some(RoadmapEdge {
            id: id.to_string(),
            source: focus_id.to_string(),
            target: hub.id.clone(),
            state,
            inference: None,
            label: format!("{} ({})", hub.label, hub.count),
            evidence: hub.evidence.clone(),
        });
    }
    let item_prefix = format!("edge:{}->", hub.id);
    if let Some(target) = id.strip_prefix(&item_prefix)
        && !target.is_empty()
    {
        return Some(RoadmapEdge {
            id: id.to_string(),
            source: hub.id.clone(),
            target: target.to_string(),
            state,
            inference: None,
            label: hub.label.clone(),
            evidence: hub.evidence.clone(),
        });
    }
    None
}

/// Resolves an edge by ID, covering `e:` model edges and `edge:` hub/item/overflow edges.
pub fn get_edge_by_id(model: &RoadmapModel, id: &str) -> Option<RoadmapEdge> {
    if let Some(direct) = model
        .ancestor_edges
        .iter()
        .chain(model.child_edges.iter())
        .find(|e| e.id == id)
    {
        return Some(direct.clone());
    }

    if let Some(edge) = hub_edge_if_matches(&model.modules_hub, &model.focus.id, id)
        .or_else(|| hub_edge_if_matches(&model.network_hub, &model.focus.id, id))
        .or_else(|| hub_edge_if_matches(&model.services_hub, &model.focus.id, id))
    {
        return Some(edge);
    }

    let overflow_id = format!("overflow:{}", model.focus.id);
    if id == format!("edge:{}->{overflow_id}", model.focus.id) {
        return Some(RoadmapEdge {
            id: id.to_string(),
            source: model.focus.id.clone(),
            target: overflow_id,
            state: RelationState::ReportedByWindows,
            inference: None,
            label: format!("+{} more children", model.overflow_children.len()),
            evidence: overflow_evidence(model),
        });
    }

    None
}

fn push_match_if(
    matches: &mut Vec<NodeSearchMatch>,
    query_lower: &str,
    candidate: NodeSearchMatch,
) {
    if matches.len() >= MAX_SEARCH_MATCHES {
        return;
    }
    if candidate.label.to_lowercase().contains(query_lower)
        || candidate.subtitle.to_lowercase().contains(query_lower)
    {
        matches.push(candidate);
    }
}

fn protocol_label(protocol: NetProtocol) -> &'static str {
    match protocol {
        NetProtocol::Tcp4 => "TCP4",
        NetProtocol::Tcp6 => "TCP6",
        NetProtocol::Udp4 => "UDP4",
        NetProtocol::Udp6 => "UDP6",
    }
}

/// Searches nodes and full hub item lists in `model`, capping results at 40.
///
/// When `hide_sensitive` is `true`, module paths are masked before matching and returning
/// so sensitive path segments cannot be probed through search.
pub fn search_roadmap_nodes(
    model: &RoadmapModel,
    query: &str,
    expanded_hubs: &BTreeSet<String>,
    hide_sensitive: bool,
) -> Vec<NodeSearchMatch> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();

    push_match_if(
        &mut matches,
        &q,
        NodeSearchMatch {
            id: model.focus.id.clone(),
            label: model.focus.label.clone(),
            subtitle: model.focus.subtitle.clone(),
            region: LayoutRegion::Focus,
            collapsed_hub_id: None,
            inspect_tab: None,
        },
    );
    for anc in &model.ancestors {
        push_match_if(
            &mut matches,
            &q,
            NodeSearchMatch {
                id: anc.id.clone(),
                label: anc.label.clone(),
                subtitle: anc.subtitle.clone(),
                region: LayoutRegion::Origin,
                collapsed_hub_id: None,
                inspect_tab: None,
            },
        );
    }
    for child in &model.children {
        push_match_if(
            &mut matches,
            &q,
            NodeSearchMatch {
                id: child.id.clone(),
                label: child.label.clone(),
                subtitle: child.subtitle.clone(),
                region: LayoutRegion::Children,
                collapsed_hub_id: None,
                inspect_tab: None,
            },
        );
    }
    let overflow_id = format!("overflow:{}", model.focus.id);
    for child in &model.overflow_children {
        push_match_if(
            &mut matches,
            &q,
            NodeSearchMatch {
                id: child.id.clone(),
                label: child.label.clone(),
                subtitle: child.subtitle.clone(),
                region: LayoutRegion::Children,
                collapsed_hub_id: Some(overflow_id.clone()),
                inspect_tab: None,
            },
        );
    }

    let mod_collapsed =
        (!expanded_hubs.contains(&model.modules_hub.id)).then(|| model.modules_hub.id.clone());
    push_match_if(
        &mut matches,
        &q,
        NodeSearchMatch {
            id: model.modules_hub.id.clone(),
            label: model.modules_hub.label.clone(),
            subtitle: format!("{} items", model.modules_hub.count),
            region: LayoutRegion::Modules,
            collapsed_hub_id: None,
            inspect_tab: Some(HubKind::Modules),
        },
    );
    for mod_entry in &model.modules_hub.items {
        let display_path = crate::settings::mask_sensitive(
            &mod_entry.path,
            crate::settings::SensitiveKind::Path,
            hide_sensitive,
        );
        let subtitle = match &mod_entry.company_name {
            Some(company) if !company.is_empty() => format!("{display_path} · {company}"),
            _ => display_path,
        };
        push_match_if(
            &mut matches,
            &q,
            NodeSearchMatch {
                id: model.modules_hub.id.clone(),
                label: mod_entry.name.clone(),
                subtitle,
                region: LayoutRegion::Modules,
                collapsed_hub_id: mod_collapsed.clone(),
                inspect_tab: Some(HubKind::Modules),
            },
        );
    }

    let net_collapsed =
        (!expanded_hubs.contains(&model.network_hub.id)).then(|| model.network_hub.id.clone());
    push_match_if(
        &mut matches,
        &q,
        NodeSearchMatch {
            id: model.network_hub.id.clone(),
            label: model.network_hub.label.clone(),
            subtitle: format!("{} items", model.network_hub.count),
            region: LayoutRegion::Network,
            collapsed_hub_id: None,
            inspect_tab: Some(HubKind::Network),
        },
    );
    for net in &model.network_hub.items {
        let remote = match (&net.remote_addr, net.remote_port) {
            (Some(addr), Some(port)) => format!(" -> {addr}:{port}"),
            (Some(addr), None) => format!(" -> {addr}"),
            (None, Some(port)) => format!(" -> :{port}"),
            (None, None) => String::new(),
        };
        let label = format!(
            "{} {}:{}{}",
            protocol_label(net.protocol),
            net.local_addr,
            net.local_port,
            remote
        );
        let subtitle = net.state.clone().unwrap_or_else(|| "UDP".to_string());
        push_match_if(
            &mut matches,
            &q,
            NodeSearchMatch {
                id: model.network_hub.id.clone(),
                label,
                subtitle,
                region: LayoutRegion::Network,
                collapsed_hub_id: net_collapsed.clone(),
                inspect_tab: Some(HubKind::Network),
            },
        );
    }

    let svc_collapsed =
        (!expanded_hubs.contains(&model.services_hub.id)).then(|| model.services_hub.id.clone());
    push_match_if(
        &mut matches,
        &q,
        NodeSearchMatch {
            id: model.services_hub.id.clone(),
            label: model.services_hub.label.clone(),
            subtitle: format!("{} items", model.services_hub.count),
            region: LayoutRegion::Services,
            collapsed_hub_id: None,
            inspect_tab: Some(HubKind::Services),
        },
    );
    for svc in &model.services_hub.items {
        let subtitle = format!("{} ({})", svc.display_name, svc.state);
        push_match_if(
            &mut matches,
            &q,
            NodeSearchMatch {
                id: model.services_hub.id.clone(),
                label: svc.service_name.clone(),
                subtitle,
                region: LayoutRegion::Services,
                collapsed_hub_id: svc_collapsed.clone(),
                inspect_tab: Some(HubKind::Services),
            },
        );
    }

    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::availability::UnavailableReason;
    use crate::roadmap::{HubKind, HubState, ResourceHub};

    #[test]
    fn synthesize_hub_node_normalizes_not_visible_to_unavailable() {
        let hub: ResourceHub<()> = ResourceHub {
            id: "hub:services:200".to_string(),
            kind: HubKind::Services,
            label: "Services".to_string(),
            state: HubState::NotVisible,
            unavailable_reason: Some(UnavailableReason::AccessDenied),
            count: 0,
            checked_at_ms: 1_700_000_000_000,
            edge_state: RelationState::ReportedByWindows,
            evidence: Evidence {
                source: "SCM".to_string(),
                observed_at_ms: 1_700_000_000_000,
                note: "not visible".to_string(),
                limit: "access denied".to_string(),
                technical_detail: None,
            },
            preview_items: Vec::new(),
            items: Vec::new(),
        };
        let node = synthesize_hub_node(&hub, Some(200), &|_| "10:00".to_string());
        assert_eq!(node.state, RelationState::Unavailable);
    }
}
