//! Directed relationship graph and cycle-safe ancestor/descendant highlighting.

use crate::layout::{LayoutEdge, LayoutNode};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Directed adjacency lists built from currently visible layout nodes and edges.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RelationshipGraph {
    pub node_ids: BTreeSet<String>,
    pub outgoing: BTreeMap<String, Vec<LayoutEdge>>,
    pub incoming: BTreeMap<String, Vec<LayoutEdge>>,
}

/// Highlighted ancestor/descendant subgraph anchored on a single visible node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationshipHighlight {
    pub anchor_id: String,
    pub ancestor_ids: BTreeSet<String>,
    pub descendant_ids: BTreeSet<String>,
    pub node_ids: BTreeSet<String>,
    pub edge_ids: BTreeSet<String>,
}

/// Builds directed adjacency lists from the currently visible layout so highlight
/// changes can be answered without recalculating layout coordinates.
///
/// Edges whose endpoints are not both visible are ignored, keeping missing parents
/// and collapsed branches safe.
pub fn build_relationship_graph(nodes: &[LayoutNode], edges: &[LayoutEdge]) -> RelationshipGraph {
    let node_ids: BTreeSet<String> = nodes.iter().map(|node| node.id.clone()).collect();
    let mut outgoing: BTreeMap<String, Vec<LayoutEdge>> = BTreeMap::new();
    let mut incoming: BTreeMap<String, Vec<LayoutEdge>> = BTreeMap::new();

    for edge in edges {
        if !node_ids.contains(&edge.source) || !node_ids.contains(&edge.target) {
            continue;
        }
        outgoing
            .entry(edge.source.clone())
            .or_default()
            .push(edge.clone());
        incoming
            .entry(edge.target.clone())
            .or_default()
            .push(edge.clone());
    }

    RelationshipGraph {
        node_ids,
        outgoing,
        incoming,
    }
}

/// Resolves which visible node controls highlighting.
///
/// A hovered visible node previews its relationships; otherwise the selected
/// visible node stays highlighted until cleared.
pub fn resolve_highlight_anchor<'a>(
    selected_id: Option<&'a str>,
    hovered_id: Option<&'a str>,
    visible_ids: &BTreeSet<String>,
) -> Option<&'a str> {
    if let Some(hovered) = hovered_id
        && !hovered.is_empty()
        && visible_ids.contains(hovered)
    {
        return Some(hovered);
    }
    if let Some(selected) = selected_id
        && !selected.is_empty()
        && visible_ids.contains(selected)
    {
        return Some(selected);
    }
    None
}

fn walk_direction(
    graph: &RelationshipGraph,
    anchor_id: &str,
    adjacency: &BTreeMap<String, Vec<LayoutEdge>>,
    neighbor_of: impl Fn(&LayoutEdge) -> &str,
    edge_ids: &mut BTreeSet<String>,
) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    let mut visited: BTreeSet<String> = BTreeSet::from([anchor_id.to_string()]);
    let mut stack: Vec<String> = vec![anchor_id.to_string()];

    while let Some(current) = stack.pop() {
        let Some(edges) = adjacency.get(&current) else {
            continue;
        };
        for edge in edges {
            let next = neighbor_of(edge);
            if !graph.node_ids.contains(next) {
                continue;
            }
            edge_ids.insert(edge.id.clone());
            if next != anchor_id {
                result.insert(next.to_string());
            }
            if visited.insert(next.to_string()) {
                stack.push(next.to_string());
            }
        }
    }

    result
}

/// Collects every visible ancestor and descendant of `anchor_id` plus the edges
/// connecting them. Bounded by visited sets so cycles cannot loop.
pub fn compute_relationship_highlight(
    graph: &RelationshipGraph,
    anchor_id: Option<&str>,
) -> Option<RelationshipHighlight> {
    let anchor_id = anchor_id.filter(|id| !id.is_empty() && graph.node_ids.contains(*id))?;

    let mut edge_ids = BTreeSet::new();
    let ancestor_ids = walk_direction(
        graph,
        anchor_id,
        &graph.incoming,
        |edge| edge.source.as_str(),
        &mut edge_ids,
    );
    let descendant_ids = walk_direction(
        graph,
        anchor_id,
        &graph.outgoing,
        |edge| edge.target.as_str(),
        &mut edge_ids,
    );

    let mut node_ids = BTreeSet::from([anchor_id.to_string()]);
    node_ids.extend(ancestor_ids.iter().cloned());
    node_ids.extend(descendant_ids.iter().cloned());

    Some(RelationshipHighlight {
        anchor_id: anchor_id.to_string(),
        ancestor_ids,
        descendant_ids,
        node_ids,
        edge_ids,
    })
}
