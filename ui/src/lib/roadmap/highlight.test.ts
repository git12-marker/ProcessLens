import { describe, expect, it } from 'vitest';
import type { RoadmapEdge, RoadmapModel, RoadmapNode } from '../types';
import {
  buildRelationshipGraph,
  computeRelationshipHighlight,
  resolveHighlightAnchor
} from './highlight';
import { layoutRoadmap, type LayoutFilters } from './layout';

const CHAIN_ONLY_FILTERS: LayoutFilters = {
  children: true,
  modules: false,
  network: false,
  services: false
};

const ALL_FILTERS: LayoutFilters = {
  children: true,
  modules: true,
  network: true,
  services: true
};

const evidence = {
  source: 'test',
  observedAtMs: 1000,
  note: 'test',
  limit: 'test limit',
  technicalDetail: null
};

function makeNode(
  id: string,
  label: string,
  role: RoadmapNode['role'],
  overrides: Partial<RoadmapNode> = {}
): RoadmapNode {
  return {
    id,
    kind: 'process',
    role,
    key: { pid: 100, creationTimeMs: 1000 },
    pid: 100,
    label,
    subtitle: `PID ${id}`,
    access: 'accessible',
    identityVerified: true,
    isAlive: true,
    exitedAtMs: null,
    state: 'reportedByWindows',
    inference: null,
    evidence,
    ...overrides
  };
}

function makeEdge(id: string, source: string, target: string): RoadmapEdge {
  return {
    id,
    source,
    target,
    state: 'reportedByWindows',
    inference: null,
    label: 'Reported',
    evidence
  };
}

function makeModel(childCount = 2): RoadmapModel {
  const children = Array.from({ length: childCount }, (_, i) =>
    makeNode(`child-${i + 1}`, `child-${i + 1}.exe`, 'child')
  );
  return {
    mode: 'live',
    generatedAtMs: 1000,
    monitoringStartedAtMs: 500,
    summarySentence: 'summary',
    focus: makeNode('focus', 'focus.exe', 'focus'),
    launchFacts: {
      imagePath: { status: 'available', value: 'C:\\focus.exe' },
      commandLine: { status: 'available', value: 'focus.exe' },
      user: { status: 'available', value: 'alice' },
      sessionId: { status: 'available', value: 1 },
      startTimeMs: { status: 'available', value: 1000 },
      elevation: { status: 'available', value: 'standard' },
      signature: null,
      fileMetadata: {
        status: 'available',
        value: {
          companyName: 'Test',
          productName: 'Test',
          fileDescription: 'Test',
          fileVersion: '1.0'
        }
      }
    },
    ancestors: [
      makeNode('parent', 'parent.exe', 'ancestor'),
      makeNode('grandparent', 'grandparent.exe', 'ancestor')
    ],
    ancestorEdges: [
      makeEdge('edge:parent->focus', 'parent', 'focus'),
      makeEdge('edge:grandparent->parent', 'grandparent', 'parent')
    ],
    children,
    childEdges: children.map((child) => makeEdge(`edge:focus->${child.id}`, 'focus', child.id)),
    totalChildrenCount: childCount,
    overflowChildren: [],
    modulesHub: {
      id: 'hub:modules:focus',
      kind: 'modules',
      label: 'Modules',
      state: 'observed',
      unavailableReason: null,
      count: 2,
      checkedAtMs: 1000,
      previewItems: [
        { id: 'mod:0', primary: 'alpha.dll', secondary: 'Test Corp' },
        { id: 'mod:1', primary: 'beta.dll', secondary: 'Test Corp' }
      ],
      items: [],
      edgeState: 'reportedByWindows',
      evidence
    },
    networkHub: {
      id: 'hub:network:focus',
      kind: 'network',
      label: 'Network',
      state: 'noneObserved',
      unavailableReason: null,
      count: 0,
      checkedAtMs: 1000,
      previewItems: [],
      items: [],
      edgeState: 'reportedByWindows',
      evidence
    },
    servicesHub: {
      id: 'hub:services:focus',
      kind: 'services',
      label: 'Services',
      state: 'noneObserved',
      unavailableReason: null,
      count: 0,
      checkedAtMs: 1000,
      previewItems: [],
      items: [],
      edgeState: 'reportedByWindows',
      evidence
    },
    limits: [],
    canExtendAncestors: false
  };
}

function graphFor(model: RoadmapModel, expandedHubs = new Set<string>(), filters = CHAIN_ONLY_FILTERS) {
  const layout = layoutRoadmap(model, { expandedHubs, filters });
  return { layout, graph: buildRelationshipGraph(layout.nodes, layout.edges) };
}

describe('relationship highlighting', () => {
  it('highlights visible ancestors and their connecting edges for a descendant anchor', () => {
    const { layout, graph } = graphFor(makeModel());
    const highlight = computeRelationshipHighlight(graph, 'child-1')!;

    expect(highlight.anchorId).toBe('child-1');
    expect(highlight.ancestorIds).toEqual(new Set(['focus', 'parent', 'grandparent']));
    expect(highlight.descendantIds.size).toBe(0);
    expect(highlight.nodeIds).toEqual(new Set(['child-1', 'focus', 'parent', 'grandparent']));
    expect(highlight.edgeIds).toEqual(
      new Set(['edge:focus->child-1', 'edge:parent->focus', 'edge:grandparent->parent'])
    );
    expect(highlight.edgeIds.has('edge:focus->child-2')).toBe(false);
    expect(
      layout.edges.filter((edge) => highlight.edgeIds.has(edge.id)).every((edge) => edge.target !== 'child-2')
    ).toBe(true);
  });

  it('highlights visible descendants and their connecting edges for an ancestor anchor', () => {
    const { graph } = graphFor(makeModel(3));
    const highlight = computeRelationshipHighlight(graph, 'grandparent')!;

    expect(highlight.ancestorIds.size).toBe(0);
    expect(highlight.descendantIds).toEqual(new Set(['parent', 'focus', 'child-1', 'child-2', 'child-3']));
    expect(highlight.nodeIds).toEqual(
      new Set(['grandparent', 'parent', 'focus', 'child-1', 'child-2', 'child-3'])
    );
    expect(highlight.edgeIds).toEqual(
      new Set([
        'edge:grandparent->parent',
        'edge:parent->focus',
        'edge:focus->child-1',
        'edge:focus->child-2',
        'edge:focus->child-3'
      ])
    );
  });

  it('includes both directions when the focus node is the anchor', () => {
    const { graph } = graphFor(makeModel(2));
    const highlight = computeRelationshipHighlight(graph, 'focus')!;

    expect(highlight.ancestorIds).toEqual(new Set(['parent', 'grandparent']));
    expect(highlight.descendantIds).toEqual(new Set(['child-1', 'child-2']));
    expect(highlight.edgeIds.has('edge:parent->focus')).toBe(true);
    expect(highlight.edgeIds.has('edge:grandparent->parent')).toBe(true);
    expect(highlight.edgeIds.has('edge:focus->child-1')).toBe(true);
    expect(highlight.edgeIds.has('edge:focus->child-2')).toBe(true);
  });

  it('previews hovered relationships, keeps selection pinned, and clears cleanly', () => {
    const { graph } = graphFor(makeModel());
    const visible = graph.nodeIds;

    // Hovering takes precedence over the selected node.
    expect(resolveHighlightAnchor('child-1', 'parent', visible)).toBe('parent');
    // Releasing hover falls back to the selected node.
    expect(resolveHighlightAnchor('child-1', null, visible)).toBe('child-1');
    // Hovering with no selection still previews.
    expect(resolveHighlightAnchor(null, 'parent', visible)).toBe('parent');
    // Clearing selection and hover removes the highlight.
    expect(resolveHighlightAnchor(null, null, visible)).toBeNull();
    // A stale id from a refreshed or collapsed graph is ignored.
    expect(resolveHighlightAnchor('mod:0', 'removed-node', visible)).toBeNull();
    expect(computeRelationshipHighlight(graph, resolveHighlightAnchor(null, null, visible))).toBeNull();
  });

  it('ignores collapsed hub items and updates relationships when the graph refreshes', () => {
    const model = makeModel(1);
    const expanded = graphFor(model, new Set(['hub:modules:focus']), ALL_FILTERS);
    const expandedHighlight = computeRelationshipHighlight(expanded.graph, 'focus')!;

    expect(expandedHighlight.descendantIds.has('mod:0')).toBe(true);
    expect(expandedHighlight.edgeIds.has('edge:hub:modules:focus->mod:0')).toBe(true);

    // Collapsing the hub removes its items from the visible relationship graph.
    const collapsed = graphFor(model, new Set(), ALL_FILTERS);
    expect(resolveHighlightAnchor('mod:0', null, collapsed.graph.nodeIds)).toBeNull();
    const collapsedHighlight = computeRelationshipHighlight(collapsed.graph, 'focus')!;
    expect(collapsedHighlight.descendantIds.has('mod:0')).toBe(false);
    expect(collapsedHighlight.edgeIds.has('edge:hub:modules:focus->mod:0')).toBe(false);
    expect(collapsedHighlight.descendantIds.has('hub:modules:focus')).toBe(true);
    expect(collapsedHighlight.edgeIds.has('edge:focus->hub:modules:focus')).toBe(true);

    // Refreshing in a new child adds it to the focus relationships.
    const before = computeRelationshipHighlight(graphFor(makeModel(1)).graph, 'focus')!;
    const after = computeRelationshipHighlight(graphFor(makeModel(2)).graph, 'focus')!;
    expect(before.descendantIds.has('child-2')).toBe(false);
    expect(before.edgeIds.has('edge:focus->child-2')).toBe(false);
    expect(after.descendantIds.has('child-2')).toBe(true);
    expect(after.edgeIds.has('edge:focus->child-2')).toBe(true);
  });

  it('handles missing parents and edges with invisible endpoints without inventing nodes', () => {
    const model = makeModel(0);
    model.ancestors = [
      makeNode('missing-parent', 'missing.exe', 'ancestor', {
        kind: 'missingParent',
        isAlive: false,
        state: 'inferred',
        inference: 'parentExited'
      })
    ];
    model.ancestorEdges = [
      makeEdge('edge:missing-parent->focus', 'missing-parent', 'focus'),
      makeEdge('edge:hidden->focus', 'hidden', 'focus')
    ];

    const { layout, graph } = graphFor(model);
    const highlight = computeRelationshipHighlight(graph, 'focus')!;

    expect(layout.nodes.some((node) => node.id === 'missing-parent' && node.kind === 'ghost')).toBe(true);
    expect(highlight.ancestorIds).toEqual(new Set(['missing-parent']));
    expect(highlight.nodeIds.has('hidden')).toBe(false);
    expect(highlight.edgeIds.has('edge:missing-parent->focus')).toBe(true);
    expect(highlight.edgeIds.has('edge:hidden->focus')).toBe(false);
    expect(computeRelationshipHighlight(graph, 'hidden')).toBeNull();
  });

  it('terminates on cycles and reuses one relationship graph across anchors', () => {
    const nodes = [{ id: 'a' }, { id: 'b' }, { id: 'c' }];
    const edges = [
      makeEdge('edge:a->b', 'a', 'b'),
      makeEdge('edge:b->c', 'b', 'c'),
      makeEdge('edge:c->a', 'c', 'a')
    ];
    const graph = buildRelationshipGraph(nodes, edges);

    const fromA = computeRelationshipHighlight(graph, 'a')!;
    expect(fromA.ancestorIds).toEqual(new Set(['c', 'b']));
    expect(fromA.descendantIds).toEqual(new Set(['b', 'c']));
    expect(fromA.edgeIds).toEqual(new Set(['edge:a->b', 'edge:b->c', 'edge:c->a']));

    const fromB = computeRelationshipHighlight(graph, 'b')!;
    expect(fromB.anchorId).toBe('b');
    expect(fromB.nodeIds).toEqual(new Set(['a', 'b', 'c']));
  });
});
