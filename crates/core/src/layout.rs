//! Pure deterministic 3-column roadmap graph layout (`Standard` and `Crescent`).

use crate::availability::RelationState;
use crate::roadmap::{HubKind, HubPreviewItem, HubState, NodeKind, ResourceHub, RoadmapModel};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Hub item arrangement mode for expanded resource branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphLayoutMode {
    #[default]
    Standard,
    Crescent,
}

/// Visual role of a node placed by [`layout_roadmap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LayoutNodeKind {
    Focus,
    Ancestor,
    Ghost,
    Child,
    Overflow,
    Hub,
    HubItem,
}

/// Logical column/band region a laid-out node belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LayoutRegion {
    Origin,
    Focus,
    Children,
    Modules,
    Network,
    Services,
}

impl LayoutRegion {
    fn from_hub_kind(kind: HubKind) -> Self {
        match kind {
            HubKind::Modules => LayoutRegion::Modules,
            HubKind::Network => LayoutRegion::Network,
            HubKind::Services => LayoutRegion::Services,
        }
    }
}

/// Positioned graph node emitted by [`layout_roadmap`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub kind: LayoutNodeKind,
    pub region: LayoutRegion,
    pub label: String,
    pub subtitle: String,
    pub state: RelationState,
    pub is_alive: bool,
    pub is_expanded: Option<bool>,
    pub hub_kind: Option<HubKind>,
    pub parent_hub_id: Option<String>,
}

/// Directed edge emitted by [`layout_roadmap`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub state: RelationState,
    pub label: String,
}

/// Column header anchor coordinates computed for the laid-out graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutColumns {
    pub origin_x: Option<f64>,
    pub focus_x: f64,
    pub deps_x: f64,
    pub header_y: f64,
}

/// Bounding box enclosing all laid-out nodes and column headers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutBounds {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

/// Complete deterministic layout output for a [`RoadmapModel`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutResult {
    pub nodes: Vec<LayoutNode>,
    pub edges: Vec<LayoutEdge>,
    pub nav_order: Vec<String>,
    pub columns: LayoutColumns,
    pub bounds: LayoutBounds,
}

/// Visibility toggles for the dependencies column bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LayoutFilters {
    pub children: bool,
    pub modules: bool,
    pub network: bool,
    pub services: bool,
}

impl Default for LayoutFilters {
    fn default() -> Self {
        Self {
            children: true,
            modules: true,
            network: true,
            services: true,
        }
    }
}

/// Options controlling hub expansion, branch filtering, and layout geometry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LayoutOptions {
    pub expanded_hubs: BTreeSet<String>,
    pub filters: LayoutFilters,
    pub layout_mode: GraphLayoutMode,
}

/// Shared Process Graph geometry constants (world coordinates in px).
/// Focus sits at the origin; ancestors step left along `-X`, children and hubs sit right along `+X`.
pub mod layout_constants {
    pub const FOCUS_X: f64 = 0.0;
    pub const FOCUS_Y: f64 = 0.0;
    pub const FOCUS_W: f64 = 264.0;
    pub const FOCUS_H: f64 = 104.0;

    pub const ANCESTOR_START_X: f64 = -310.0;
    pub const ANCESTOR_STEP_X: f64 = 256.0;
    pub const ANCESTOR_W: f64 = 216.0;
    pub const ANCESTOR_H: f64 = 74.0;

    pub const DEPS_X: f64 = 328.0;
    pub const CHILD_W: f64 = 224.0;
    pub const CHILD_H: f64 = 66.0;
    pub const CHILD_START_Y: f64 = -240.0;
    pub const CHILD_STEP_Y: f64 = 80.0;
    pub const MAX_VISIBLE_CHILDREN: usize = 8;

    pub const OVERFLOW_W: f64 = 224.0;
    pub const OVERFLOW_H: f64 = 46.0;

    pub const HUB_W: f64 = 236.0;
    pub const HUB_H: f64 = 72.0;
    pub const HUB_GAP_FROM_CHILDREN: f64 = 44.0;
    pub const BRANCH_GAP_Y: f64 = 20.0;

    pub const ITEM_OFFSET_X: f64 = 258.0;
    pub const ITEM_COL_STEP_X: f64 = 192.0;
    pub const ITEM_ROW_STEP_Y: f64 = 50.0;
    pub const ITEM_COLS: usize = 2;
    pub const ITEM_W: f64 = 178.0;
    pub const ITEM_H: f64 = 40.0;
    pub const MAX_HUB_ITEMS: usize = 12;

    pub const CRESCENT_BASE_X: f64 = 252.0;
    pub const CRESCENT_DEPTH_X: f64 = 132.0;
    pub const CRESCENT_ITEM_STEP_Y: f64 = 48.0;
}

struct HubView<'a> {
    id: &'a str,
    kind: HubKind,
    label: &'a str,
    state: HubState,
    count: usize,
    preview_items: &'a [HubPreviewItem],
    edge_state: RelationState,
}

fn hub_view<T>(hub: &ResourceHub<T>) -> HubView<'_> {
    HubView {
        id: &hub.id,
        kind: hub.kind,
        label: &hub.label,
        state: hub.state,
        count: hub.count,
        preview_items: &hub.preview_items,
        edge_state: hub.edge_state,
    }
}

struct HubPlan<'a> {
    hub: HubView<'a>,
    is_expanded: bool,
    items: &'a [HubPreviewItem],
    item_rows: usize,
    branch_half_height: f64,
}

fn push_hub_item(
    nodes: &mut Vec<LayoutNode>,
    edges: &mut Vec<LayoutEdge>,
    hub: &HubView<'_>,
    item: &HubPreviewItem,
    x: f64,
    y: f64,
) {
    let region = LayoutRegion::from_hub_kind(hub.kind);
    nodes.push(LayoutNode {
        id: item.id.clone(),
        x,
        y,
        width: layout_constants::ITEM_W,
        height: layout_constants::ITEM_H,
        kind: LayoutNodeKind::HubItem,
        region,
        label: item.primary.clone(),
        subtitle: item.secondary.clone().unwrap_or_default(),
        state: hub.edge_state,
        is_alive: true,
        is_expanded: None,
        hub_kind: Some(hub.kind),
        parent_hub_id: Some(hub.id.to_string()),
    });
    edges.push(LayoutEdge {
        id: format!("edge:{}->{}", hub.id, item.id),
        source: hub.id.to_string(),
        target: item.id.clone(),
        state: hub.edge_state,
        label: String::new(),
    });
}

/// Pure deterministic 3-column layout:
/// ORIGIN (left) -> FOCUS (center) -> DEPENDENCIES (right: children band + stacked hubs).
///
/// Appending a new child at the end never shifts coordinates of existing children.
pub fn layout_roadmap(model: &RoadmapModel, options: &LayoutOptions) -> LayoutResult {
    let mut nodes: Vec<LayoutNode> = Vec::new();
    let mut edges: Vec<LayoutEdge> = Vec::new();
    let mut nav_order: Vec<String> = Vec::new();

    // 1. ORIGIN column (ancestors flow left -> right into Focus)
    for (i, anc) in model.ancestors.iter().enumerate() {
        let x = layout_constants::ANCESTOR_START_X - (i as f64) * layout_constants::ANCESTOR_STEP_X;
        let y = layout_constants::FOCUS_Y;
        nodes.push(LayoutNode {
            id: anc.id.clone(),
            x,
            y,
            width: layout_constants::ANCESTOR_W,
            height: layout_constants::ANCESTOR_H,
            kind: if anc.kind == NodeKind::MissingParent {
                LayoutNodeKind::Ghost
            } else {
                LayoutNodeKind::Ancestor
            },
            region: LayoutRegion::Origin,
            label: anc.label.clone(),
            subtitle: anc.subtitle.clone(),
            state: anc.state,
            is_alive: anc.is_alive,
            is_expanded: None,
            hub_kind: None,
            parent_hub_id: None,
        });
    }

    // Keyboard order flows left-to-right across ancestors -> focus -> children -> hubs
    for anc in model.ancestors.iter().rev() {
        nav_order.push(anc.id.clone());
    }

    for edge in &model.ancestor_edges {
        edges.push(LayoutEdge {
            id: edge.id.clone(),
            source: edge.source.clone(),
            target: edge.target.clone(),
            state: edge.state,
            label: edge.label.clone(),
        });
    }

    // 2. FOCUS node (center anchor, never moves)
    nodes.push(LayoutNode {
        id: model.focus.id.clone(),
        x: layout_constants::FOCUS_X,
        y: layout_constants::FOCUS_Y,
        width: layout_constants::FOCUS_W,
        height: layout_constants::FOCUS_H,
        kind: LayoutNodeKind::Focus,
        region: LayoutRegion::Focus,
        label: model.focus.label.clone(),
        subtitle: model.focus.subtitle.clone(),
        state: model.focus.state,
        is_alive: model.focus.is_alive,
        is_expanded: None,
        hub_kind: None,
        parent_hub_id: None,
    });
    nav_order.push(model.focus.id.clone());

    // 3. DEPENDENCIES column (top: children band; bottom: stacked resource hubs)
    let mut next_hub_y = layout_constants::FOCUS_Y - 12.0;

    if options.filters.children {
        let visible_count = model
            .children
            .len()
            .min(layout_constants::MAX_VISIBLE_CHILDREN);
        let visible_children = &model.children[..visible_count];

        for (i, child) in visible_children.iter().enumerate() {
            // Deterministic top-down slot assignment so appending child N never moves 0..N-1
            let y = layout_constants::CHILD_START_Y + (i as f64) * layout_constants::CHILD_STEP_Y;
            nodes.push(LayoutNode {
                id: child.id.clone(),
                x: layout_constants::DEPS_X,
                y,
                width: layout_constants::CHILD_W,
                height: layout_constants::CHILD_H,
                kind: LayoutNodeKind::Child,
                region: LayoutRegion::Children,
                label: child.label.clone(),
                subtitle: child.subtitle.clone(),
                state: child.state,
                is_alive: child.is_alive,
                is_expanded: None,
                hub_kind: None,
                parent_hub_id: None,
            });
            nav_order.push(child.id.clone());
        }

        let visible_child_ids: BTreeSet<&str> =
            visible_children.iter().map(|c| c.id.as_str()).collect();
        for edge in &model.child_edges {
            if visible_child_ids.contains(edge.target.as_str()) {
                edges.push(LayoutEdge {
                    id: edge.id.clone(),
                    source: edge.source.clone(),
                    target: edge.target.clone(),
                    state: edge.state,
                    label: edge.label.clone(),
                });
            }
        }

        let extra_count = model
            .children
            .len()
            .saturating_sub(layout_constants::MAX_VISIBLE_CHILDREN)
            + model.overflow_children.len();

        let mut children_bottom_y = if visible_children.is_empty() {
            layout_constants::CHILD_START_Y
        } else {
            layout_constants::CHILD_START_Y
                + ((visible_children.len() - 1) as f64) * layout_constants::CHILD_STEP_Y
                + layout_constants::CHILD_H / 2.0
        };

        if extra_count > 0 {
            let overflow_id = format!("overflow:{}", model.focus.id);
            let overflow_y = children_bottom_y + 14.0 + layout_constants::OVERFLOW_H / 2.0;
            nodes.push(LayoutNode {
                id: overflow_id.clone(),
                x: layout_constants::DEPS_X,
                y: overflow_y,
                width: layout_constants::OVERFLOW_W,
                height: layout_constants::OVERFLOW_H,
                kind: LayoutNodeKind::Overflow,
                region: LayoutRegion::Children,
                label: format!("+{extra_count} more"),
                subtitle: format!("{} total children", model.total_children_count),
                state: RelationState::ReportedByWindows,
                is_alive: true,
                is_expanded: None,
                hub_kind: None,
                parent_hub_id: None,
            });
            edges.push(LayoutEdge {
                id: format!("edge:{}->{overflow_id}", model.focus.id),
                source: model.focus.id.clone(),
                target: overflow_id.clone(),
                state: RelationState::ReportedByWindows,
                label: format!("+{extra_count} more"),
            });
            nav_order.push(overflow_id);
            children_bottom_y = overflow_y + layout_constants::OVERFLOW_H / 2.0;
        }

        if !visible_children.is_empty() {
            next_hub_y = next_hub_y.max(
                children_bottom_y
                    + layout_constants::HUB_GAP_FROM_CHILDREN
                    + layout_constants::HUB_H / 2.0,
            );
        }
    }

    let hub_entries = [
        (hub_view(&model.modules_hub), options.filters.modules),
        (hub_view(&model.network_hub), options.filters.network),
        (hub_view(&model.services_hub), options.filters.services),
    ];

    let hub_plans: Vec<HubPlan<'_>> = hub_entries
        .into_iter()
        .filter(|(_, enabled)| *enabled)
        .map(|(hub, _)| {
            let is_expanded =
                options.expanded_hubs.contains(hub.id) && !hub.preview_items.is_empty();
            let items = if is_expanded {
                let len = hub.preview_items.len().min(layout_constants::MAX_HUB_ITEMS);
                &hub.preview_items[..len]
            } else {
                &[]
            };
            let item_rows = items.len().div_ceil(layout_constants::ITEM_COLS);
            let branch_span_y = if items.is_empty() {
                0.0
            } else {
                match options.layout_mode {
                    GraphLayoutMode::Crescent => {
                        ((items.len() - 1) as f64) * layout_constants::CRESCENT_ITEM_STEP_Y
                            + layout_constants::ITEM_H
                    }
                    GraphLayoutMode::Standard => {
                        ((item_rows - 1) as f64) * layout_constants::ITEM_ROW_STEP_Y
                            + layout_constants::ITEM_H
                    }
                }
            };
            HubPlan {
                hub,
                is_expanded,
                items,
                item_rows,
                branch_half_height: (layout_constants::HUB_H / 2.0).max(branch_span_y / 2.0),
            }
        })
        .collect();

    for (hub_index, plan) in hub_plans.iter().enumerate() {
        let hub = &plan.hub;
        let hub_y = next_hub_y;

        let hub_subtitle = match hub.state {
            HubState::NotVisible => "Not visible".to_string(),
            HubState::NoneObserved => "None observed".to_string(),
            HubState::Observed => {
                if plan.is_expanded {
                    format!("{} items · expanded", hub.count)
                } else {
                    let suffix = if hub.count == 1 { "" } else { "s" };
                    format!("{} item{} · click to expand", hub.count, suffix)
                }
            }
        };

        let node_state = if hub.state == HubState::NotVisible {
            RelationState::Unavailable
        } else {
            hub.edge_state
        };

        nodes.push(LayoutNode {
            id: hub.id.to_string(),
            x: layout_constants::DEPS_X,
            y: hub_y,
            width: layout_constants::HUB_W,
            height: layout_constants::HUB_H,
            kind: LayoutNodeKind::Hub,
            region: LayoutRegion::from_hub_kind(hub.kind),
            label: format!("{} ({})", hub.label, hub.count),
            subtitle: hub_subtitle,
            state: node_state,
            is_alive: true,
            is_expanded: Some(plan.is_expanded),
            hub_kind: Some(hub.kind),
            parent_hub_id: None,
        });

        edges.push(LayoutEdge {
            id: format!("edge:{}->{}", model.focus.id, hub.id),
            source: model.focus.id.clone(),
            target: hub.id.to_string(),
            state: node_state,
            label: hub.label.to_string(),
        });
        nav_order.push(hub.id.to_string());

        if plan.is_expanded {
            match options.layout_mode {
                GraphLayoutMode::Crescent => {
                    let item_count = plan.items.len();
                    let span_y = ((item_count - 1) as f64) * layout_constants::CRESCENT_ITEM_STEP_Y;
                    let start_y = hub_y - span_y / 2.0;
                    let base_x = layout_constants::DEPS_X + layout_constants::CRESCENT_BASE_X;
                    for (i, item) in plan.items.iter().enumerate() {
                        let edge_distance = i.min(item_count - 1 - i);
                        let bulge = if item_count == 1 {
                            1.0
                        } else {
                            (std::f64::consts::PI * (edge_distance as f64)
                                / ((item_count - 1) as f64))
                                .sin()
                        };
                        let x = base_x + layout_constants::CRESCENT_DEPTH_X * bulge;
                        let y = start_y + (i as f64) * layout_constants::CRESCENT_ITEM_STEP_Y;
                        push_hub_item(&mut nodes, &mut edges, hub, item, x, y);
                    }
                }
                GraphLayoutMode::Standard => {
                    let start_y = hub_y
                        - (((plan.item_rows - 1) as f64) * layout_constants::ITEM_ROW_STEP_Y) / 2.0;
                    for (i, item) in plan.items.iter().enumerate() {
                        let col = i % layout_constants::ITEM_COLS;
                        let row = i / layout_constants::ITEM_COLS;
                        let ix = layout_constants::DEPS_X
                            + layout_constants::ITEM_OFFSET_X
                            + (col as f64) * layout_constants::ITEM_COL_STEP_X;
                        let iy = start_y + (row as f64) * layout_constants::ITEM_ROW_STEP_Y;
                        push_hub_item(&mut nodes, &mut edges, hub, item, ix, iy);
                    }
                }
            }
        }

        if let Some(next_plan) = hub_plans.get(hub_index + 1) {
            next_hub_y = hub_y
                + plan.branch_half_height
                + layout_constants::BRANCH_GAP_Y
                + next_plan.branch_half_height;
        }
    }

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for n in &nodes {
        min_x = min_x.min(n.x - n.width / 2.0);
        max_x = max_x.max(n.x + n.width / 2.0);
        min_y = min_y.min(n.y - n.height / 2.0);
        max_y = max_y.max(n.y + n.height / 2.0);
    }

    if !min_x.is_finite() {
        min_x = -100.0;
        min_y = -100.0;
        max_x = 100.0;
        max_y = 100.0;
    }

    let mut origin_sum = 0.0;
    let mut origin_count = 0usize;
    for n in &nodes {
        if n.region == LayoutRegion::Origin {
            origin_sum += n.x;
            origin_count += 1;
        }
    }
    let origin_x = if origin_count > 0 {
        Some(origin_sum / (origin_count as f64))
    } else {
        None
    };
    let header_y = min_y - 40.0;

    LayoutResult {
        nodes,
        edges,
        nav_order,
        columns: LayoutColumns {
            origin_x,
            focus_x: layout_constants::FOCUS_X,
            deps_x: layout_constants::DEPS_X,
            header_y,
        },
        bounds: LayoutBounds {
            min_x,
            min_y: header_y - 24.0,
            max_x,
            max_y,
        },
    }
}
