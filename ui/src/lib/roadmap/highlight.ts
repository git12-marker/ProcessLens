import type { LayoutEdge, LayoutNode } from './layout';

export interface RelationshipGraph {
  nodeIds: Set<string>;
  outgoing: Map<string, LayoutEdge[]>;
  incoming: Map<string, LayoutEdge[]>;
}

export interface RelationshipHighlight {
  anchorId: string;
  ancestorIds: Set<string>;
  descendantIds: Set<string>;
  nodeIds: Set<string>;
  edgeIds: Set<string>;
}

/**
 * Build directed adjacency lists from the currently visible layout so highlight
 * changes can be answered without recalculating layout coordinates.
 * Edges whose endpoints are not both visible are ignored, which keeps missing
 * parents and collapsed branches safe.
 */
export function buildRelationshipGraph(
  nodes: readonly Pick<LayoutNode, 'id'>[],
  edges: readonly LayoutEdge[]
): RelationshipGraph {
  const nodeIds = new Set(nodes.map((node) => node.id));
  const outgoing = new Map<string, LayoutEdge[]>();
  const incoming = new Map<string, LayoutEdge[]>();

  for (const edge of edges) {
    if (!nodeIds.has(edge.source) || !nodeIds.has(edge.target)) continue;
    const out = outgoing.get(edge.source);
    if (out) out.push(edge);
    else outgoing.set(edge.source, [edge]);
    const incomingEdges = incoming.get(edge.target);
    if (incomingEdges) incomingEdges.push(edge);
    else incoming.set(edge.target, [edge]);
  }

  return { nodeIds, outgoing, incoming };
}

/**
 * Resolve which visible node controls highlighting. A hovered node previews its
 * relationships; otherwise the selected node stays highlighted until cleared.
 */
export function resolveHighlightAnchor(
  selectedNodeId: string | null | undefined,
  hoveredNodeId: string | null | undefined,
  visibleNodeIds: ReadonlySet<string>
): string | null {
  if (hoveredNodeId && visibleNodeIds.has(hoveredNodeId)) return hoveredNodeId;
  if (selectedNodeId && visibleNodeIds.has(selectedNodeId)) return selectedNodeId;
  return null;
}

/**
 * Collect every visible ancestor and descendant of the anchor plus the edges
 * that connect them. The traversal is bounded by visited sets, so cycles and
 * missing links cannot loop or invent hidden nodes.
 */
export function computeRelationshipHighlight(
  graph: RelationshipGraph,
  anchorId: string | null | undefined
): RelationshipHighlight | null {
  if (!anchorId || !graph.nodeIds.has(anchorId)) return null;

  const ancestorIds = new Set<string>();
  const descendantIds = new Set<string>();
  const edgeIds = new Set<string>();

  const walk = (
    adjacency: ReadonlyMap<string, readonly LayoutEdge[]>,
    neighborOf: (edge: LayoutEdge) => string,
    result: Set<string>
  ) => {
    const visited = new Set<string>([anchorId]);
    const stack = [anchorId];
    while (stack.length > 0) {
      const current = stack.pop()!;
      for (const edge of adjacency.get(current) ?? []) {
        const next = neighborOf(edge);
        if (!graph.nodeIds.has(next)) continue;
        edgeIds.add(edge.id);
        if (next !== anchorId) result.add(next);
        if (!visited.has(next)) {
          visited.add(next);
          stack.push(next);
        }
      }
    }
  };

  walk(graph.incoming, (edge) => edge.source, ancestorIds);
  walk(graph.outgoing, (edge) => edge.target, descendantIds);

  const nodeIds = new Set<string>([anchorId, ...ancestorIds, ...descendantIds]);
  return { anchorId, ancestorIds, descendantIds, nodeIds, edgeIds };
}
