# ui/src/lib/roadmap

## Overview
Pure TypeScript layout and relationship-highlighting engine for the Process Graph view. Converts a backend `RoadmapModel` into deterministic positioned nodes, edges, keyboard navigation order, and canvas bounds, and computes directional ancestor/descendant highlight sets.

## Interface
- `[highlight.ts:RelationshipGraph]` Exported interface `{ nodeIds: Set<string>; outgoing: Map<string, LayoutEdge[]>; incoming: Map<string, LayoutEdge[]> }`.
- `[highlight.ts:RelationshipHighlight]` Exported interface `{ anchorId: string; ancestorIds: Set<string>; descendantIds: Set<string>; nodeIds: Set<string>; edgeIds: Set<string> }`.
- `[highlight.ts:buildRelationshipGraph]` Exported function `(nodes, edges) => RelationshipGraph`.
- `[highlight.ts:resolveHighlightAnchor]` Exported function `(selectedNodeId, hoveredNodeId, visibleNodeIds) => string | null`.
- `[highlight.ts:computeRelationshipHighlight]` Exported function `(graph, anchorId) => RelationshipHighlight | null`.
- `[layout.ts:GraphLayoutMode]` Exported type `'standard' | 'crescent'`.
- `[layout.ts:LayoutNodeKind]` Exported type `'focus' | 'ancestor' | 'ghost' | 'child' | 'overflow' | 'hub' | 'hubItem'`.
- `[layout.ts:LayoutNode]`, `[layout.ts:LayoutEdge]`, `[layout.ts:LayoutColumns]`, `[layout.ts:LayoutResult]`, `[layout.ts:LayoutFilters]`, `[layout.ts:LayoutOptions]` Exported layout interfaces.
- `[layout.ts:LAYOUT_CONSTANTS]` Exported `as const` geometry and cap table (`MAX_VISIBLE_CHILDREN = 8`, `MAX_HUB_ITEMS = 12`, `ITEM_COLS = 2`, focus at `(0, 0)`, `DEPS_X = 328`, `ANCESTOR_START_X = -310`).
- `[layout.ts:layoutRoadmap]` Exported function `(model: RoadmapModel, options?: LayoutOptions) => LayoutResult`.

## Invariants
- `[highlight.ts:buildRelationshipGraph]` Edges whose `source` or `target` is absent from `nodeIds` are omitted from `outgoing` and `incoming`.
- `[highlight.ts:resolveHighlightAnchor]` Prefers `hoveredNodeId` over `selectedNodeId` and returns an ID only if it exists in `visibleNodeIds`; otherwise returns `null`.
- `[highlight.ts:computeRelationshipHighlight]` Returns `null` when `anchorId` is falsy or absent from `graph.nodeIds`. Traverses incoming (ancestors) and outgoing (descendants) iteratively with per-direction visited sets seeded with `anchorId` so cycles terminate; excludes `anchorId` from `ancestorIds`/`descendantIds` while including it in `nodeIds`.
- `[layout.ts:layoutRoadmap]` Defaults `expandedHubs` to an empty `Set`, `filters` to all four categories enabled (`children`, `modules`, `network`, `services`), and `layoutMode` to `'standard'`.
- `[layout.ts:layoutRoadmap]` Anchors the focus node at `(FOCUS_X, FOCUS_Y) = (0, 0)`. Lays out ancestors at `y = FOCUS_Y`, `x = ANCESTOR_START_X - i * ANCESTOR_STEP_X`, mapping `missingParent` to kind `'ghost'`. Copies `model.ancestorEdges` directly without endpoint filtering.
- `[layout.ts:layoutRoadmap]` Builds `navOrder` left-to-right: reversed ancestors, focus, visible children, optional overflow node, then enabled hubs (`hubItem` nodes are excluded).
- `[layout.ts:layoutRoadmap]` Slices visible children to `MAX_VISIBLE_CHILDREN` (`8`) and emits only `childEdges` targeting visible children; emits an `overflow:${model.focus.id}` node when `max(0, model.children.length - 8) + model.overflowChildren.length > 0`.
- `[layout.ts:layoutRoadmap]` Emits hubs in fixed order (`modulesHub`, `networkHub`, `servicesHub`) gated by `filters`, advancing `nextHubY` past visible children only when `filters.children && visibleChildren.length > 0`. Expands a hub only when `expandedHubs.has(hub.id) && hub.previewItems.length > 0`, capping preview items at `MAX_HUB_ITEMS` (`12`).
- `[layout.ts:layoutRoadmap]` Maps `hub.state === 'notVisible'` to node/edge state `'unavailable'`. Uses a symmetric sine arc in `'crescent'` mode and a 2-column grid in `'standard'` mode, separating consecutive hub branches by `branchHalfHeight + BRANCH_GAP_Y + nextPlan.branchHalfHeight`.
- `[layout.ts:layoutRoadmap]` Computes `bounds` over outer extents (`x +/- width/2`, `y +/- height/2`) with a `[-100, 100]` fallback when `minX` is non-finite, `headerY = minY - 40`, and `bounds.minY = headerY - 24`. Sets `originX` to the mean `x` of `region === 'origin'` nodes or `null`.

## Side Effects
- None

## Verification
- Run: `npm test` (in `ui/`)
