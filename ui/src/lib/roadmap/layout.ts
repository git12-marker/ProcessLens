import type { RoadmapModel } from '../types';

export type GraphLayoutMode = 'standard' | 'crescent';

export type LayoutNodeKind =
  | 'focus'
  | 'ancestor'
  | 'ghost'
  | 'child'
  | 'overflow'
  | 'hub'
  | 'hubItem';

export interface LayoutNode {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
  kind: LayoutNodeKind;
  region: 'origin' | 'focus' | 'children' | 'modules' | 'network' | 'services';
  label: string;
  subtitle: string;
  state: 'reportedByWindows' | 'inferred' | 'unavailable';
  isAlive: boolean;
  isExpanded?: boolean;
  hubKind?: 'modules' | 'network' | 'services';
  parentHubId?: string;
}

export interface LayoutEdge {
  id: string;
  source: string;
  target: string;
  state: 'reportedByWindows' | 'inferred' | 'unavailable';
  label: string;
}

export interface LayoutColumns {
  originX: number | null;
  focusX: number;
  depsX: number;
  headerY: number;
}

export interface LayoutResult {
  nodes: LayoutNode[];
  edges: LayoutEdge[];
  navOrder: string[];
  columns: LayoutColumns;
  bounds: { minX: number; minY: number; maxX: number; maxY: number };
}

export interface LayoutFilters {
  children: boolean;
  modules: boolean;
  network: boolean;
  services: boolean;
}

export const LAYOUT_CONSTANTS = {
  FOCUS_X: 0,
  FOCUS_Y: 0,
  FOCUS_W: 264,
  FOCUS_H: 104,

  ANCESTOR_START_X: -310,
  ANCESTOR_STEP_X: 256,
  ANCESTOR_W: 216,
  ANCESTOR_H: 74,

  DEPS_X: 328,
  CHILD_W: 224,
  CHILD_H: 66,
  CHILD_START_Y: -240,
  CHILD_STEP_Y: 80,
  MAX_VISIBLE_CHILDREN: 8,

  OVERFLOW_W: 224,
  OVERFLOW_H: 46,

  HUB_W: 236,
  HUB_H: 72,
  HUB_GAP_FROM_CHILDREN: 44,
  BRANCH_GAP_Y: 20,

  ITEM_OFFSET_X: 258,
  ITEM_COL_STEP_X: 192,
  ITEM_ROW_STEP_Y: 50,
  ITEM_COLS: 2,
  ITEM_W: 178,
  ITEM_H: 40,
  MAX_HUB_ITEMS: 12,

  // Crescent layout: expanded hub items sit on a right-bulging arc.
  // CRESCENT_BASE_X is the hub-center -> item-center offset at the arc ends;
  // CRESCENT_DEPTH_X pushes the middle of the arc farther right.
  CRESCENT_BASE_X: 252,
  CRESCENT_DEPTH_X: 132,
  CRESCENT_ITEM_STEP_Y: 48
} as const;

export interface LayoutOptions {
  expandedHubs?: Set<string>;
  filters?: LayoutFilters;
  layoutMode?: GraphLayoutMode;
}

const DEFAULT_FILTERS: LayoutFilters = {
  children: true,
  modules: true,
  network: true,
  services: true
};

/**
 * Pure deterministic 3-column layout:
 * ORIGIN (left) -> FOCUS (center) -> DEPENDENCIES (right: children band + stacked hubs).
 *
 * Adding a new child at the end never shifts the coordinates of existing children.
 * Standard stacks expanded hub items in a compact grid to the right of the hub.
 * Crescent lays the same preview items along a right-bulging arc and gives each
 * expanded branch its own vertical space so multiple hubs can stay open at once.
 */
export function layoutRoadmap(
  model: RoadmapModel,
  options: LayoutOptions = {}
): LayoutResult {
  const expandedHubs = options.expandedHubs ?? new Set<string>();
  const filters = options.filters ?? DEFAULT_FILTERS;
  const layoutMode = options.layoutMode ?? 'standard';

  const nodes: LayoutNode[] = [];
  const edges: LayoutEdge[] = [];
  const navOrder: string[] = [];

  // 1. ORIGIN column (ancestors flow left -> right into Focus)
  const ancestorCount = model.ancestors.length;
  for (let i = 0; i < ancestorCount; i++) {
    const anc = model.ancestors[i];
    const x = LAYOUT_CONSTANTS.ANCESTOR_START_X - i * LAYOUT_CONSTANTS.ANCESTOR_STEP_X;
    const y = LAYOUT_CONSTANTS.FOCUS_Y;
    nodes.push({
      id: anc.id,
      x,
      y,
      width: LAYOUT_CONSTANTS.ANCESTOR_W,
      height: LAYOUT_CONSTANTS.ANCESTOR_H,
      kind: anc.kind === 'missingParent' ? 'ghost' : 'ancestor',
      region: 'origin',
      label: anc.label,
      subtitle: anc.subtitle,
      state: anc.state,
      isAlive: anc.isAlive
    });
  }

  // Keyboard order flows left-to-right across ancestors -> focus -> children -> hubs
  for (let i = ancestorCount - 1; i >= 0; i--) {
    navOrder.push(model.ancestors[i].id);
  }

  for (const edge of model.ancestorEdges) {
    edges.push({
      id: edge.id,
      source: edge.source,
      target: edge.target,
      state: edge.state,
      label: edge.label
    });
  }

  // 2. FOCUS node (center anchor, never moves)
  nodes.push({
    id: model.focus.id,
    x: LAYOUT_CONSTANTS.FOCUS_X,
    y: LAYOUT_CONSTANTS.FOCUS_Y,
    width: LAYOUT_CONSTANTS.FOCUS_W,
    height: LAYOUT_CONSTANTS.FOCUS_H,
    kind: 'focus',
    region: 'focus',
    label: model.focus.label,
    subtitle: model.focus.subtitle,
    state: model.focus.state,
    isAlive: model.focus.isAlive
  });
  navOrder.push(model.focus.id);

  // 3. DEPENDENCIES column (top: children band; bottom: stacked resource hubs)
  let nextHubY = LAYOUT_CONSTANTS.FOCUS_Y - 12;

  if (filters.children) {
    const visibleChildren = model.children.slice(0, LAYOUT_CONSTANTS.MAX_VISIBLE_CHILDREN);
    for (let i = 0; i < visibleChildren.length; i++) {
      const child = visibleChildren[i];
      // Deterministic top-down slot assignment so appending child N never moves 0..N-1
      const y = LAYOUT_CONSTANTS.CHILD_START_Y + i * LAYOUT_CONSTANTS.CHILD_STEP_Y;
      nodes.push({
        id: child.id,
        x: LAYOUT_CONSTANTS.DEPS_X,
        y,
        width: LAYOUT_CONSTANTS.CHILD_W,
        height: LAYOUT_CONSTANTS.CHILD_H,
        kind: 'child',
        region: 'children',
        label: child.label,
        subtitle: child.subtitle,
        state: child.state,
        isAlive: child.isAlive
      });
      navOrder.push(child.id);
    }

    const visibleChildIds = new Set(visibleChildren.map((c) => c.id));
    for (const edge of model.childEdges) {
      if (visibleChildIds.has(edge.target)) {
        edges.push({
          id: edge.id,
          source: edge.source,
          target: edge.target,
          state: edge.state,
          label: edge.label
        });
      }
    }

    const extraCount =
      Math.max(0, model.children.length - LAYOUT_CONSTANTS.MAX_VISIBLE_CHILDREN) +
      model.overflowChildren.length;

    let childrenBottomY =
      visibleChildren.length > 0
        ? LAYOUT_CONSTANTS.CHILD_START_Y +
          (visibleChildren.length - 1) * LAYOUT_CONSTANTS.CHILD_STEP_Y +
          LAYOUT_CONSTANTS.CHILD_H / 2
        : LAYOUT_CONSTANTS.CHILD_START_Y;

    if (extraCount > 0) {
      const overflowId = `overflow:${model.focus.id}`;
      const overflowY = childrenBottomY + 14 + LAYOUT_CONSTANTS.OVERFLOW_H / 2;
      nodes.push({
        id: overflowId,
        x: LAYOUT_CONSTANTS.DEPS_X,
        y: overflowY,
        width: LAYOUT_CONSTANTS.OVERFLOW_W,
        height: LAYOUT_CONSTANTS.OVERFLOW_H,
        kind: 'overflow',
        region: 'children',
        label: `+${extraCount} more`,
        subtitle: `${model.totalChildrenCount} total children`,
        state: 'reportedByWindows',
        isAlive: true
      });
      edges.push({
        id: `edge:${model.focus.id}->${overflowId}`,
        source: model.focus.id,
        target: overflowId,
        state: 'reportedByWindows',
        label: `+${extraCount} more`
      });
      navOrder.push(overflowId);
      childrenBottomY = overflowY + LAYOUT_CONSTANTS.OVERFLOW_H / 2;
    }

    if (visibleChildren.length > 0) {
      nextHubY = Math.max(
        nextHubY,
        childrenBottomY + LAYOUT_CONSTANTS.HUB_GAP_FROM_CHILDREN + LAYOUT_CONSTANTS.HUB_H / 2
      );
    }
  }

  const hubEntries = [
    { hub: model.modulesHub, enabled: filters.modules },
    { hub: model.networkHub, enabled: filters.network },
    { hub: model.servicesHub, enabled: filters.services }
  ];

  const hubPlans = hubEntries
    .filter((entry) => entry.enabled)
    .map(({ hub }) => {
      const isExpanded = expandedHubs.has(hub.id) && hub.previewItems.length > 0;
      const items = isExpanded ? hub.previewItems.slice(0, LAYOUT_CONSTANTS.MAX_HUB_ITEMS) : [];
      const itemRows = Math.ceil(items.length / LAYOUT_CONSTANTS.ITEM_COLS);
      const branchSpanY =
        items.length === 0
          ? 0
          : layoutMode === 'crescent'
            ? (items.length - 1) * LAYOUT_CONSTANTS.CRESCENT_ITEM_STEP_Y + LAYOUT_CONSTANTS.ITEM_H
            : (itemRows - 1) * LAYOUT_CONSTANTS.ITEM_ROW_STEP_Y + LAYOUT_CONSTANTS.ITEM_H;
      return {
        hub,
        isExpanded,
        items,
        itemRows,
        branchHalfHeight: Math.max(LAYOUT_CONSTANTS.HUB_H / 2, branchSpanY / 2)
      };
    });

  for (let hubIndex = 0; hubIndex < hubPlans.length; hubIndex++) {
    const { hub, isExpanded, items, itemRows, branchHalfHeight } = hubPlans[hubIndex];
    const hubY = nextHubY;

    const hubSubtitle =
      hub.state === 'notVisible'
        ? 'Not visible'
        : hub.state === 'noneObserved'
          ? 'None observed'
          : isExpanded
            ? `${hub.count} items · expanded`
            : `${hub.count} item${hub.count === 1 ? '' : 's'} · click to expand`;

    nodes.push({
      id: hub.id,
      x: LAYOUT_CONSTANTS.DEPS_X,
      y: hubY,
      width: LAYOUT_CONSTANTS.HUB_W,
      height: LAYOUT_CONSTANTS.HUB_H,
      kind: 'hub',
      region: hub.kind,
      hubKind: hub.kind,
      label: `${hub.label} (${hub.count})`,
      subtitle: hubSubtitle,
      state: hub.state === 'notVisible' ? 'unavailable' : hub.edgeState,
      isAlive: true,
      isExpanded
    });

    edges.push({
      id: `edge:${model.focus.id}->${hub.id}`,
      source: model.focus.id,
      target: hub.id,
      state: hub.state === 'notVisible' ? 'unavailable' : hub.edgeState,
      label: hub.label
    });
    navOrder.push(hub.id);

    if (isExpanded) {
      const addItem = (item: (typeof items)[number], x: number, y: number) => {
        nodes.push({
          id: item.id,
          x,
          y,
          width: LAYOUT_CONSTANTS.ITEM_W,
          height: LAYOUT_CONSTANTS.ITEM_H,
          kind: 'hubItem',
          region: hub.kind,
          hubKind: hub.kind,
          parentHubId: hub.id,
          label: item.primary,
          subtitle: item.secondary ?? '',
          state: hub.edgeState,
          isAlive: true
        });
        edges.push({
          id: `edge:${hub.id}->${item.id}`,
          source: hub.id,
          target: item.id,
          state: hub.edgeState,
          label: ''
        });
      };

      if (layoutMode === 'crescent') {
        const itemCount = items.length;
        const spanY = (itemCount - 1) * LAYOUT_CONSTANTS.CRESCENT_ITEM_STEP_Y;
        const startY = hubY - spanY / 2;
        const baseX = LAYOUT_CONSTANTS.DEPS_X + LAYOUT_CONSTANTS.CRESCENT_BASE_X;
        for (let i = 0; i < itemCount; i++) {
          // Mirror the arc so symmetric cards get identical coordinates and the
          // endpoints sit closest to the hub while the middle bows farthest right.
          const edgeDistance = Math.min(i, itemCount - 1 - i);
          const bulge =
            itemCount === 1
              ? 1
              : Math.sin((Math.PI * edgeDistance) / (itemCount - 1));
          const x = baseX + LAYOUT_CONSTANTS.CRESCENT_DEPTH_X * bulge;
          const y = startY + i * LAYOUT_CONSTANTS.CRESCENT_ITEM_STEP_Y;
          addItem(items[i], x, y);
        }
      } else {
        const startY = hubY - ((itemRows - 1) * LAYOUT_CONSTANTS.ITEM_ROW_STEP_Y) / 2;
        for (let i = 0; i < items.length; i++) {
          const col = i % LAYOUT_CONSTANTS.ITEM_COLS;
          const row = Math.floor(i / LAYOUT_CONSTANTS.ITEM_COLS);
          const ix =
            LAYOUT_CONSTANTS.DEPS_X +
            LAYOUT_CONSTANTS.ITEM_OFFSET_X +
            col * LAYOUT_CONSTANTS.ITEM_COL_STEP_X;
          const iy = startY + row * LAYOUT_CONSTANTS.ITEM_ROW_STEP_Y;
          addItem(items[i], ix, iy);
        }
      }
    }

    // Give every branch (hub card + any expanded items) its own vertical band.
    // This keeps multiple expanded hubs clear of each other in both layouts and
    // makes expanding/collapsing shift only the branches below it.
    const nextPlan = hubPlans[hubIndex + 1];
    if (nextPlan) {
      nextHubY =
        hubY + branchHalfHeight + LAYOUT_CONSTANTS.BRANCH_GAP_Y + nextPlan.branchHalfHeight;
    }
  }

  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;

  for (const n of nodes) {
    minX = Math.min(minX, n.x - n.width / 2);
    maxX = Math.max(maxX, n.x + n.width / 2);
    minY = Math.min(minY, n.y - n.height / 2);
    maxY = Math.max(maxY, n.y + n.height / 2);
  }

  if (!Number.isFinite(minX)) {
    minX = -100;
    minY = -100;
    maxX = 100;
    maxY = 100;
  }

  const originNodes = nodes.filter((n) => n.region === 'origin');
  const originX =
    originNodes.length > 0
      ? originNodes.reduce((sum, n) => sum + n.x, 0) / originNodes.length
      : null;
  const headerY = minY - 40;

  return {
    nodes,
    edges,
    navOrder,
    columns: {
      originX,
      focusX: LAYOUT_CONSTANTS.FOCUS_X,
      depsX: LAYOUT_CONSTANTS.DEPS_X,
      headerY
    },
    bounds: { minX, minY: headerY - 24, maxX, maxY }
  };
}
