<script lang="ts">
  import {
    formatBytes,
    formatCpu,
    formatTime,
    stateLabel,
    type ProcessKey,
    type RoadmapModel,
    type WhyTarget
  } from '../lib/types';
  import { processStore } from '../lib/stores/processes.svelte';
  import { settingsStore } from '../lib/stores/settings.svelte';
  import {
    buildRelationshipGraph,
    computeRelationshipHighlight,
    resolveHighlightAnchor
  } from '../lib/roadmap/highlight';
  import {
    layoutRoadmap,
    type GraphLayoutMode,
    type LayoutEdge,
    type LayoutFilters,
    type LayoutNode
  } from '../lib/roadmap/layout';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    model: RoadmapModel;
    selectedNodeId: string | null;
    expandedHubs: Set<string>;
    filters: LayoutFilters;
    layoutMode: GraphLayoutMode;
    searchMatchIds: Set<string>;
    hintDismissed: boolean;
    onSelectNode: (id: string) => void;
    onClearSelection: () => void;
    onToggleHub: (hubId: string) => void;
    onRecenter: (key: ProcessKey, label: string) => void;
    onOpenWhy: (target: WhyTarget, el?: HTMLElement | null) => void;
    onDismissHint: () => void;
    onGetEdgeWhy: (edgeId: string) => WhyTarget | null;
  }

  let {
    model,
    selectedNodeId,
    expandedHubs,
    filters,
    layoutMode,
    searchMatchIds,
    hintDismissed,
    onSelectNode,
    onClearSelection,
    onToggleHub,
    onRecenter,
    onOpenWhy,
    onDismissHint,
    onGetEdgeWhy
  }: Props = $props();

  const MIN_ZOOM = 0.35;
  const MAX_ZOOM = 1.85;
  const MINI_W = 178;
  const MINI_H = 112;

  let viewportEl = $state<HTMLDivElement | null>(null);
  let viewportW = $state(900);
  let viewportH = $state(640);

  let panX = $state(420);
  let panY = $state(320);
  let zoom = $state(0.95);
  let isPanning = $state(false);
  let locked = $state(false);
  let showMinimap = $state(true);
  let hoveredEdgeId = $state<string | null>(null);
  let hoveredNodeId = $state<string | null>(null);
  let contextMenu = $state<{ nodeId: string; x: number; y: number } | null>(null);
  let miniDragging = $state(false);
  let miniEl = $state<HTMLDivElement | null>(null);

  let dragStartX = 0;
  let dragStartY = 0;
  let dragStartPanX = 0;
  let dragStartPanY = 0;
  let backgroundPress: { pointerId: number; x: number; y: number } | null = null;
  let lastFocusId = '';
  let viewAnimFrame: number | null = null;

  let layout = $derived(layoutRoadmap(model, { expandedHubs, filters, layoutMode }));
  let nodeById = $derived(new Map(layout.nodes.map((n) => [n.id, n])));

  // Build SVG world bounds covering every node + column headers with generous padding.
  // Keep the top edge stable across hub expansion/collapse and layout switches so
  // edge path coordinates stay in the same world frame while they animate.
  const SVG_STABLE_MIN_Y = -500;
  let svgBounds = $derived.by(() => {
    const pad = 120;
    const minX = layout.bounds.minX - pad;
    const stableMinY = Math.min(layout.bounds.minY, SVG_STABLE_MIN_Y);
    const minY = stableMinY - pad;
    const width = Math.max(400, layout.bounds.maxX - layout.bounds.minX + pad * 2);
    const height = Math.max(400, layout.bounds.maxY - stableMinY + pad * 2);
    return { minX, minY, width, height };
  });

  // Dual-scale dot grid (minor + major dots) that tracks pan and zoom
  let dotMinor = $derived(Math.max(10, 20 * zoom));
  let dotMajor = $derived(dotMinor * 5);

  // Relationship highlight follows hover, then the selected node. Built from the
  // visible layout so hover changes never trigger a layout recalculation.
  let relationshipGraph = $derived.by(() => buildRelationshipGraph(layout.nodes, layout.edges));
  let highlightAnchorId = $derived(
    resolveHighlightAnchor(selectedNodeId, hoveredNodeId, relationshipGraph.nodeIds)
  );
  let relationshipHighlight = $derived.by(() =>
    computeRelationshipHighlight(relationshipGraph, highlightAnchorId)
  );

  // Drop stale hover ids when a refresh or collapse removes the node.
  $effect(() => {
    if (hoveredNodeId && !relationshipGraph.nodeIds.has(hoveredNodeId)) {
      hoveredNodeId = null;
    }
  });

  function clearHighlight() {
    hoveredNodeId = null;
    if (selectedNodeId !== null) onClearSelection();
  }

  function hoverNode(nodeId: string) {
    hoveredNodeId = nodeId;
  }

  function leaveNode(nodeId: string) {
    if (hoveredNodeId === nodeId) hoveredNodeId = null;
  }

  function edgeGeometry(edge: LayoutEdge): { d: string; mx: number; my: number } | null {
    const src = nodeById.get(edge.source);
    const dst = nodeById.get(edge.target);
    if (!src || !dst) return null;

    const x1 = src.x + src.width / 2;
    const y1 = src.y;
    const x2 = dst.x - dst.width / 2;
    const y2 = dst.y;
    // Pull both handles toward the midpoint so hubs fan out smoothly to both
    // stacked children and crescent cards at steep vertical offsets.
    const dir = x2 >= x1 ? 1 : -1;
    const dx = Math.max(18, Math.abs(x2 - x1) * 0.5);
    const c1x = x1 + dir * dx;
    const c1y = y1;
    const c2x = x2 - dir * dx;
    const c2y = y2;
    const d = `M ${x1} ${y1} C ${c1x} ${c1y}, ${c2x} ${c2y}, ${x2} ${y2}`;
    const mx = (x1 + 3 * c1x + 3 * c2x + x2) / 8;
    const my = (y1 + 3 * c1y + 3 * c2y + y2) / 8;
    return { d, mx, my };
  }

  // Precompute rendered edge view models (no {@const} warnings in Svelte 5)
  let renderedEdges = $derived.by(() =>
    layout.edges
      .map((edge) => {
        const geo = edgeGeometry(edge);
        if (!geo) return null;
        const isHighlighted = Boolean(relationshipHighlight?.edgeIds.has(edge.id));
        const isHovered = hoveredEdgeId === edge.id;
        const isDimmed = Boolean(relationshipHighlight && !isHighlighted && !isHovered);
        const marker =
          isHovered || isHighlighted
            ? 'url(#pg-arrow-signal)'
            : edge.state === 'reportedByWindows'
              ? 'url(#pg-arrow-reported)'
              : edge.state === 'inferred'
                ? 'url(#pg-arrow-inferred)'
                : 'url(#pg-arrow-unavailable)';
        return {
          edge,
          d: geo.d,
          mx: geo.mx,
          my: geo.my,
          isHighlighted,
          isHovered,
          isDimmed,
          marker
        };
      })
      .filter((e): e is NonNullable<typeof e> => e !== null)
  );

  let renderedNodes = $derived.by(() => {
    void processStore.metricsVersion;
    return layout.nodes.map((node) => {
      const isSelected = selectedNodeId === node.id;
      const isSearchMatch = searchMatchIds.has(node.id);
      const isDimmed = Boolean(
        relationshipHighlight && !relationshipHighlight.nodeIds.has(node.id) && !isSearchMatch
      );
      const liveProc =
        node.kind === 'focus' || node.kind === 'child' || node.kind === 'ancestor'
          ? (processStore.getProcess(node.id) ?? null)
          : null;
      const fullNode = getRoadmapNodeById(node.id);
      const hubObj =
        node.kind === 'hub'
          ? node.hubKind === 'modules'
            ? model.modulesHub
            : node.hubKind === 'network'
              ? model.networkHub
              : model.servicesHub
          : null;
      return { node, isSelected, isSearchMatch, isDimmed, liveProc, fullNode, hubObj };
    });
  });

  // Fixed-size label pill above a hovered edge (React Flow EdgeLabelRenderer pattern)
  let hoveredEdgeInfo = $derived.by(() => {
    if (!hoveredEdgeId) return null;
    const hit = renderedEdges.find((e) => e.edge.id === hoveredEdgeId);
    if (!hit) return null;
    const label =
      hit.edge.label ||
      (hit.edge.state === 'reportedByWindows'
        ? 'Reported by Windows'
        : hit.edge.state === 'inferred'
          ? 'Inferred'
          : 'Not visible');
    return {
      label,
      state: hit.edge.state,
      x: Math.max(110, Math.min(viewportW - 110, panX + hit.mx * zoom)),
      y: Math.max(18, Math.min(viewportH - 18, panY + hit.my * zoom))
    };
  });

  function getRoadmapNodeById(id: string) {
    if (model.focus.id === id) return model.focus;
    return (
      model.ancestors.find((a) => a.id === id) ??
      model.children.find((c) => c.id === id) ??
      null
    );
  }

  function whyTargetFor(id: string): WhyTarget | null {
    const n = getRoadmapNodeById(id);
    if (n) {
      return {
        title: n.label,
        subtitle: n.subtitle,
        state: n.state,
        inference: n.inference,
        evidence: n.evidence,
        exitedAtMs: n.exitedAtMs
      };
    }
    const hub =
      id === model.modulesHub.id
        ? model.modulesHub
        : id === model.networkHub.id
          ? model.networkHub
          : id === model.servicesHub.id
            ? model.servicesHub
            : null;
    if (hub) {
      return {
        title: `${hub.label} (${hub.count})`,
        subtitle: hub.state === 'notVisible' ? 'Not visible' : `Checked ${formatTime(hub.checkedAtMs)}`,
        state: hub.state === 'notVisible' ? 'unavailable' : hub.edgeState,
        inference: null,
        evidence: hub.evidence
      };
    }
    return null;
  }

  // Node toolbar anchored to the selected card, never scaled by zoom
  let selectedLayoutNode = $derived(selectedNodeId ? (nodeById.get(selectedNodeId) ?? null) : null);
  let selectedFullNode = $derived(selectedNodeId ? getRoadmapNodeById(selectedNodeId) : null);
  let canFocusSelected = $derived(
    Boolean(
      selectedFullNode?.key &&
        selectedFullNode.kind === 'process' &&
        selectedFullNode.id !== model.focus.id
    )
  );
  let selectedHasWhy = $derived(Boolean(selectedNodeId && whyTargetFor(selectedNodeId)));

  let toolbarPos = $derived.by(() => {
    const n = selectedLayoutNode;
    if (!n || isPanning) return null;
    const sx = panX + n.x * zoom;
    const sy = panY + n.y * zoom;
    const half = Math.min(118, Math.max(64, viewportW / 2 - 8));
    const left = Math.max(half, Math.min(viewportW - half, sx));
    const topAbove = sy - (n.height * zoom) / 2 - 10;
    const placeBelow = topAbove < 42;
    return {
      left,
      top: placeBelow ? sy + (n.height * zoom) / 2 + 10 : topAbove,
      placeBelow
    };
  });

  // Minimap projection
  let mini = $derived.by(() => {
    const b = layout.bounds;
    const pad = 48;
    const minX = b.minX - pad;
    const minY = b.minY - pad;
    const maxX = b.maxX + pad;
    const maxY = b.maxY + pad;
    const w = Math.max(1, maxX - minX);
    const h = Math.max(1, maxY - minY);
    const scale = Math.min(MINI_W / w, MINI_H / h);
    const tx = (MINI_W - w * scale) / 2 - minX * scale;
    const ty = (MINI_H - h * scale) / 2 - minY * scale;
    const viewLeft = -panX / zoom;
    const viewTop = -panY / zoom;
    return {
      tx,
      ty,
      scale,
      viewX: tx + viewLeft * scale,
      viewY: ty + viewTop * scale,
      viewW: (viewportW / zoom) * scale,
      viewH: (viewportH / zoom) * scale
    };
  });

  function miniTone(n: LayoutNode): string {
    if (n.kind === 'focus') return 'focus';
    if (n.kind === 'ghost') return 'exited';
    if (n.kind === 'overflow') return 'overflow';
    if (n.kind === 'hub') return n.state === 'unavailable' ? 'unavailable' : 'hub';
    if (n.kind === 'hubItem') return 'hubItem';
    if (!n.isAlive) return 'exited';
    if (n.state === 'inferred') return 'inferred';
    if (n.state === 'unavailable') return 'unavailable';
    return 'reported';
  }

  let miniNodes = $derived(
    layout.nodes.map((n) => ({
      id: n.id,
      x: mini.tx + (n.x - n.width / 2) * mini.scale,
      y: mini.ty + (n.y - n.height / 2) * mini.scale,
      w: Math.max(2, n.width * mini.scale),
      h: Math.max(2, n.height * mini.scale),
      tone: miniTone(n),
      selected: n.id === selectedNodeId
    }))
  );

  let miniMaskPath = $derived(
    `M0 0 H${MINI_W} V${MINI_H} H0 Z M${mini.viewX} ${mini.viewY} H${mini.viewX + mini.viewW} V${mini.viewY + mini.viewH} H${mini.viewX} Z`
  );

  function prefersReducedMotion(): boolean {
    if (settingsStore.value.reduceMotion) return true;
    if (document.documentElement.dataset.reducedMotion === 'true') return true;
    return (
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches
    );
  }

  function cancelViewAnimation() {
    if (viewAnimFrame !== null) {
      cancelAnimationFrame(viewAnimFrame);
      viewAnimFrame = null;
    }
  }

  function animateViewTo(nextZoom: number, nextPanX: number, nextPanY: number) {
    cancelViewAnimation();
    if (
      prefersReducedMotion() ||
      typeof requestAnimationFrame !== 'function' ||
      (Math.abs(nextZoom - zoom) < 0.0005 &&
        Math.abs(nextPanX - panX) < 0.5 &&
        Math.abs(nextPanY - panY) < 0.5)
    ) {
      zoom = nextZoom;
      panX = nextPanX;
      panY = nextPanY;
      return;
    }

    const startZoom = zoom;
    const startPanX = panX;
    const startPanY = panY;
    const startedAt = performance.now();
    const duration = 200;

    const step = (now: number) => {
      const t = Math.min(1, (now - startedAt) / duration);
      const eased = 1 - Math.pow(1 - t, 3);
      zoom = startZoom + (nextZoom - startZoom) * eased;
      panX = startPanX + (nextPanX - startPanX) * eased;
      panY = startPanY + (nextPanY - startPanY) * eased;
      if (t < 1) {
        viewAnimFrame = requestAnimationFrame(step);
      } else {
        viewAnimFrame = null;
      }
    };
    viewAnimFrame = requestAnimationFrame(step);
  }

  function fitView(animate = false) {
    const b = layout.bounds;
    const graphW = Math.max(200, b.maxX - b.minX);
    const graphH = Math.max(160, b.maxY - b.minY);
    const pad = 44;
    const zx = (viewportW - pad * 2) / graphW;
    const zy = (viewportH - pad * 2) / graphH;
    const nextZoom = Math.max(MIN_ZOOM, Math.min(1.04, Math.min(zx, zy)));
    const centerX = (b.minX + b.maxX) / 2;
    const centerY = (b.minY + b.maxY) / 2;
    const nextPanX = viewportW / 2 - centerX * nextZoom;
    const nextPanY = viewportH / 2 - centerY * nextZoom;
    if (animate) {
      animateViewTo(nextZoom, nextPanX, nextPanY);
    } else {
      cancelViewAnimation();
      zoom = nextZoom;
      panX = nextPanX;
      panY = nextPanY;
    }
  }

  function centerFocus() {
    const focusNode = nodeById.get(model.focus.id);
    if (!focusNode) return;
    cancelViewAnimation();
    const targetZoom = Math.max(0.85, Math.min(1.05, zoom));
    zoom = targetZoom;
    panX = viewportW / 2 - focusNode.x * targetZoom;
    panY = viewportH / 2 - focusNode.y * targetZoom;
  }

  function centerNode(id: string) {
    const n = nodeById.get(id);
    if (!n) return;
    cancelViewAnimation();
    panX = viewportW / 2 - n.x * zoom;
    panY = viewportH / 2 - n.y * zoom;
  }

  function resetZoom() {
    const focusNode = nodeById.get(model.focus.id);
    const cx = focusNode?.x ?? 0;
    const cy = focusNode?.y ?? 0;
    cancelViewAnimation();
    zoom = 1;
    panX = viewportW / 2 - cx;
    panY = viewportH / 2 - cy;
  }

  function zoomBy(factor: number, anchorX = viewportW / 2, anchorY = viewportH / 2) {
    cancelViewAnimation();
    const nextZoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom * factor));
    const worldX = (anchorX - panX) / zoom;
    const worldY = (anchorY - panY) / zoom;
    zoom = nextZoom;
    panX = anchorX - worldX * nextZoom;
    panY = anchorY - worldY * nextZoom;
  }

  $effect(() => {
    return () => cancelViewAnimation();
  });

  $effect(() => {
    const el = viewportEl;
    if (!el) return;
    const measure = () => {
      viewportW = el.clientWidth || 900;
      viewportH = el.clientHeight || 640;
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  });

  // Auto-fit when switching focus OR when changing branches clips nodes off-screen
  let lastViewKey = '';
  $effect(() => {
    const fid = model.focus.id;
    const viewKey = `${layoutMode}:${Array.from(expandedHubs).sort().join(',')}`;
    void viewportW;
    void viewportH;
    if (fid !== lastFocusId && viewportW > 0 && viewportH > 0) {
      lastFocusId = fid;
      lastViewKey = viewKey;
      fitView();
    } else if (viewKey !== lastViewKey && viewportW > 0 && viewportH > 0) {
      lastViewKey = viewKey;
      if (expandedHubs.size > 0) {
        const leftEdge = layout.bounds.minX * zoom + panX;
        const rightEdge = layout.bounds.maxX * zoom + panX;
        const topEdge = layout.bounds.minY * zoom + panY;
        const bottomEdge = layout.bounds.maxY * zoom + panY;
        if (
          leftEdge < 24 ||
          rightEdge > viewportW - 24 ||
          topEdge < 24 ||
          bottomEdge > viewportH - 24
        ) {
          fitView(true);
        }
      }
    }
  });

  function handlePointerDown(e: PointerEvent) {
    const target = e.target as HTMLElement;
    if (!target.closest('.pg-context-menu')) contextMenu = null;
    if (e.button !== 0) return;
    backgroundPress = null;
    if (
      target.closest('.pg-node') ||
      target.closest('.pg-edge-hit') ||
      target.closest('.pg-controls') ||
      target.closest('.pg-minimap') ||
      target.closest('.pg-toolbar') ||
      target.closest('.pg-context-menu')
    ) {
      return;
    }
    backgroundPress = { pointerId: e.pointerId, x: e.clientX, y: e.clientY };
    if (locked) return;
    cancelViewAnimation();
    isPanning = true;
    dragStartX = e.clientX;
    dragStartY = e.clientY;
    dragStartPanX = panX;
    dragStartPanY = panY;
    (e.currentTarget as HTMLDivElement).setPointerCapture(e.pointerId);
  }

  function handlePointerMove(e: PointerEvent) {
    if (!isPanning) return;
    panX = dragStartPanX + (e.clientX - dragStartX);
    panY = dragStartPanY + (e.clientY - dragStartY);
  }

  function handlePointerUp(e: PointerEvent) {
    if (isPanning) {
      isPanning = false;
      try {
        (e.currentTarget as HTMLDivElement).releasePointerCapture(e.pointerId);
      } catch {
        // Ignore if capture already released
      }
    }
    const press = backgroundPress;
    backgroundPress = null;
    if (press && press.pointerId === e.pointerId) {
      const moved = Math.hypot(e.clientX - press.x, e.clientY - press.y);
      if (moved <= 4) clearHighlight();
    }
  }

  function handlePointerCancel(e: PointerEvent) {
    backgroundPress = null;
    if (!isPanning) return;
    isPanning = false;
    try {
      (e.currentTarget as HTMLDivElement).releasePointerCapture(e.pointerId);
    } catch {
      // Ignore if capture already released
    }
  }

  function handleWheel(e: WheelEvent) {
    e.preventDefault();
    if (locked) return;
    const overMini = Boolean((e.target as HTMLElement).closest?.('.pg-minimap'));
    const rect = viewportEl?.getBoundingClientRect();
    const ax = overMini ? viewportW / 2 : rect ? e.clientX - rect.left : viewportW / 2;
    const ay = overMini ? viewportH / 2 : rect ? e.clientY - rect.top : viewportH / 2;
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    zoomBy(factor, ax, ay);
  }

  function panFromMini(e: PointerEvent) {
    const el = miniEl;
    if (!el) return;
    cancelViewAnimation();
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;
    const mx = ((e.clientX - rect.left) / rect.width) * MINI_W;
    const my = ((e.clientY - rect.top) / rect.height) * MINI_H;
    const wx = (mx - mini.tx) / mini.scale;
    const wy = (my - mini.ty) / mini.scale;
    panX = viewportW / 2 - wx * zoom;
    panY = viewportH / 2 - wy * zoom;
  }

  function miniPointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    miniDragging = true;
    (e.currentTarget as HTMLDivElement).setPointerCapture(e.pointerId);
    panFromMini(e);
  }

  function miniPointerMove(e: PointerEvent) {
    if (!miniDragging) return;
    e.stopPropagation();
    panFromMini(e);
  }

  function miniPointerUp(e: PointerEvent) {
    if (!miniDragging) return;
    miniDragging = false;
    try {
      (e.currentTarget as HTMLDivElement).releasePointerCapture(e.pointerId);
    } catch {
      // Ignore if capture already released
    }
  }

  function openContextMenu(e: MouseEvent, nodeId: string) {
    e.preventDefault();
    e.stopPropagation();
    const rect = viewportEl?.getBoundingClientRect();
    const mx = e.clientX - (rect?.left ?? 0);
    const my = e.clientY - (rect?.top ?? 0);
    const mw = 212;
    const mh = 156;
    contextMenu = {
      nodeId,
      x: Math.max(8, Math.min(mx, Math.max(8, viewportW - mw - 8))),
      y: Math.max(8, Math.min(my, Math.max(8, viewportH - mh - 8)))
    };
  }

  interface ContextItem {
    label: string;
    icon: IconName;
    primary?: boolean;
    run: () => void;
  }

  let contextItems = $derived.by<ContextItem[]>(() => {
    const menu = contextMenu;
    if (!menu) return [];
    const id = menu.nodeId;
    const n = nodeById.get(id);
    const full = getRoadmapNodeById(id);
    const items: ContextItem[] = [];

    if (full?.key && full.kind === 'process' && full.id !== model.focus.id && n?.kind !== 'hubItem') {
      const key = full.key;
      const label = full.label;
      items.push({
        label: 'Make focus',
        icon: 'center',
        primary: true,
        run: () => onRecenter(key, label)
      });
    }
    if (n?.kind === 'hub') {
      const hubId = n.id;
      const expanded = Boolean(n.isExpanded);
      items.push({
        label: expanded ? 'Collapse items' : 'Expand items',
        icon: expanded ? 'chevron-down' : 'chevron-right',
        run: () => onToggleHub(hubId)
      });
    }
    if (n) {
      const nid = n.id;
      items.push({
        label: 'Center in view',
        icon: 'fit',
        run: () => centerNode(nid)
      });
    }
    const why = whyTargetFor(id);
    if (why) {
      items.push({
        label: 'Why is this here?',
        icon: 'help',
        run: () => onOpenWhy(why)
      });
    }
    return items;
  });

  function runContextItem(item: ContextItem) {
    contextMenu = null;
    item.run();
  }

  function hubIcon(kind?: LayoutNode['hubKind']): IconName {
    if (kind === 'modules') return 'layers';
    if (kind === 'network') return 'globe';
    if (kind === 'services') return 'server';
    return 'info';
  }

  function handleCanvasKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (contextMenu) {
        e.preventDefault();
        e.stopPropagation();
        contextMenu = null;
        return;
      }
      if (selectedNodeId || hoveredNodeId) {
        e.preventDefault();
        e.stopPropagation();
        clearHighlight();
        return;
      }
      return;
    }
    const order = layout.navOrder;
    if (order.length === 0) return;
    const idx = selectedNodeId ? order.indexOf(selectedNodeId) : -1;

    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      e.preventDefault();
      hoveredNodeId = null;
      onSelectNode(order[idx < 0 ? 0 : (idx + 1) % order.length]);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault();
      hoveredNodeId = null;
      onSelectNode(order[idx < 0 ? 0 : (idx - 1 + order.length) % order.length]);
    } else if ((e.key === '+' || e.key === '=') && !locked) {
      e.preventDefault();
      zoomBy(1.18);
    } else if (e.key === '-' && !locked) {
      e.preventDefault();
      zoomBy(1 / 1.18);
    } else if (e.key === '0') {
      e.preventDefault();
      fitView(true);
    } else if (e.key === 'r' || e.key === 'R') {
      if (!selectedNodeId) return;
      const proc = getRoadmapNodeById(selectedNodeId);
      if (proc && proc.key && proc.kind === 'process' && proc.id !== model.focus.id) {
        e.preventDefault();
        onRecenter(proc.key, proc.label);
      }
    } else if (e.key === 'Enter' && selectedNodeId) {
      if (
        selectedNodeId === model.modulesHub.id ||
        selectedNodeId === model.networkHub.id ||
        selectedNodeId === model.servicesHub.id
      ) {
        e.preventDefault();
        onToggleHub(selectedNodeId);
      }
    }
  }
</script>

<div class="pg-stage">
  {#if !hintDismissed}
    <div class="banner banner-hint" role="note">
      <span>
        Drag to pan · scroll to zoom · right-click a card for actions · click an edge for evidence · double-click a process to focus · <span class="kbd">?</span> for shortcuts.
      </span>
      <button
        type="button"
        class="icon-btn"
        style="width:20px;height:20px;"
        aria-label="Dismiss hint"
        onclick={onDismissHint}
      >
        <Icon name="close" size={12} />
      </button>
    </div>
  {/if}

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    bind:this={viewportEl}
    class={['pg-viewport', isPanning && 'is-panning', locked && 'is-locked']}
    role="application"
    aria-label="Interactive process graph canvas. Switch to Outline view for full screen-reader navigation."
    tabindex="0"
    style="background-size:{dotMajor}px {dotMajor}px, {dotMinor}px {dotMinor}px;background-position:{panX}px {panY}px, {panX}px {panY}px;"
    onpointerdown={handlePointerDown}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={handlePointerCancel}
    onwheel={handleWheel}
    ondblclick={(e) => {
      if (!(e.target as HTMLElement).closest('.pg-node')) fitView(true);
    }}
    onkeydown={handleCanvasKeyDown}
  >
    <div
      class="pg-world"
      style="transform:translate3d({panX}px, {panY}px, 0) scale({zoom});"
    >
      <!-- World-space column labels -->
      {#if layout.columns.originX !== null}
        <div
          class="pg-col-label"
          style="left:{layout.columns.originX}px;top:{layout.columns.headerY}px;"
        >
          Origin
        </div>
      {/if}
      <div
        class="pg-col-label"
        style="left:{layout.columns.focusX}px;top:{layout.columns.headerY}px;"
      >
        Focus
      </div>
      <div
        class="pg-col-label"
        style="left:{layout.columns.depsX}px;top:{layout.columns.headerY}px;"
      >
        Children &amp; dependencies
      </div>

      <!-- Crisp SVG cubic Bézier edge layer -->
      <svg
        class="pg-edges"
        viewBox="{svgBounds.minX} {svgBounds.minY} {svgBounds.width} {svgBounds.height}"
        style="left:{svgBounds.minX}px;top:{svgBounds.minY}px;width:{svgBounds.width}px;height:{svgBounds.height}px;"
        aria-hidden="true"
      >
        <defs>
          <marker id="pg-arrow-reported" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
            <path d="M 0 1.2 L 9 5 L 0 8.8 z" class="pg-marker-reported" />
          </marker>
          <marker id="pg-arrow-inferred" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
            <path d="M 0 1.2 L 9 5 L 0 8.8 z" class="pg-marker-inferred" />
          </marker>
          <marker id="pg-arrow-unavailable" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
            <path d="M 0 1.2 L 9 5 L 0 8.8 z" class="pg-marker-unavailable" />
          </marker>
          <marker id="pg-arrow-signal" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
            <path d="M 0 1.2 L 9 5 L 0 8.8 z" class="pg-marker-signal" />
          </marker>
        </defs>

        {#each renderedEdges as { edge, d, isHighlighted, isHovered, isDimmed, marker } (edge.id)}
          <g class={['pg-edge-group', isDimmed && 'is-dimmed']}>
            <path
              {d}
              class={[
                'pg-edge-path',
                edge.state === 'reportedByWindows' && 'is-reported',
                edge.state === 'inferred' && 'is-inferred',
                edge.state === 'unavailable' && 'is-unavailable',
                isHighlighted && 'is-highlighted',
                isHovered && 'is-hovered'
              ]}
              marker-end={marker}
            />
            <!-- Wide invisible hit target for reliable clicking -->
            <path
              {d}
              class="pg-edge-hit"
              role="button"
              tabindex="-1"
              aria-label="Inspect link evidence: {edge.label}"
              onpointerenter={() => (hoveredEdgeId = edge.id)}
              onpointerleave={() => {
                if (hoveredEdgeId === edge.id) hoveredEdgeId = null;
              }}
              onclick={() => {
                contextMenu = null;
                const why = onGetEdgeWhy(edge.id);
                if (why) onOpenWhy(why);
              }}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  const why = onGetEdgeWhy(edge.id);
                  if (why) onOpenWhy(why);
                }
              }}
            />
          </g>
        {/each}
      </svg>

      <!-- Crisp HTML Node Cards -->
      {#each renderedNodes as { node, isSelected, isSearchMatch, isDimmed, liveProc, fullNode, hubObj } (node.id)}

        <div
          class={[
            'pg-node',
            `pg-kind-${node.kind}`,
            `pg-state-${node.state}`,
            !node.isAlive && 'is-exited',
            isSelected && 'is-selected',
            isSearchMatch && 'is-match',
            isDimmed && 'is-dimmed'
          ]}
          style="left:{node.x - node.width / 2}px;top:{node.y - node.height / 2}px;width:{node.width}px;height:{node.height}px;"
          data-node-id={node.id}
          role="button"
          tabindex="0"
          aria-pressed={isSelected}
          aria-label="{node.label}, {node.subtitle}"
          onpointerenter={() => hoverNode(node.id)}
          onpointerleave={() => leaveNode(node.id)}
          onclick={() => {
            contextMenu = null;
            if (node.kind === 'hub') {
              onToggleHub(node.id);
              onSelectNode(node.id);
            } else if (node.kind === 'hubItem' && node.parentHubId) {
              onSelectNode(node.parentHubId);
            } else {
              onSelectNode(node.id);
            }
          }}
          oncontextmenu={(e) => openContextMenu(e, node.id)}
          ondblclick={() => {
            if (fullNode?.key && fullNode.kind === 'process' && fullNode.id !== model.focus.id) {
              onRecenter(fullNode.key, fullNode.label);
            }
          }}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              hoveredNodeId = null;
              if (node.kind === 'hub') {
                onToggleHub(node.id);
              }
              onSelectNode(node.parentHubId ?? node.id);
            } else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
              e.preventDefault();
              const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
              openContextMenu(
                { preventDefault: () => {}, stopPropagation: () => {}, clientX: rect.left + rect.width / 2, clientY: rect.top + rect.height / 2 } as MouseEvent,
                node.id
              );
            }
          }}
        >
          {#if node.kind === 'focus'}
            <div class="pg-focus-bar" aria-hidden="true"></div>
            <div class="pg-card-top">
              <div class="pg-card-title-wrap">
                <span class="pg-card-title">{node.label}</span>
                {#if fullNode?.pid != null}
                  <span class="pg-pid-chip num">PID {fullNode.pid}</span>
                {/if}
              </div>
              <button
                type="button"
                class="pg-mini-action"
                title="Why is this here?"
                aria-label="Evidence for focus process"
                onclick={(e) => {
                  e.stopPropagation();
                  onOpenWhy(
                    {
                      title: model.focus.label,
                      subtitle: model.focus.subtitle,
                      state: model.focus.state,
                      inference: model.focus.inference,
                      evidence: model.focus.evidence,
                      exitedAtMs: model.focus.exitedAtMs
                    },
                    e.currentTarget as HTMLElement
                  );
                }}
              >
                <Icon name="help" size={12} />
              </button>
            </div>
            <div class="pg-focus-metrics num">
              <span class="pg-metric-pill">
                <Icon name="cpu" size={11} />
                <span>{liveProc?.cpuPercent.status === 'available' ? formatCpu(liveProc.cpuPercent.value) : '—'}</span>
              </span>
              <span class="pg-metric-pill">
                <span>
                  {liveProc?.privateWorkingSetBytes.status === 'available'
                    ? formatBytes(liveProc.privateWorkingSetBytes.value)
                    : liveProc?.workingSetBytes.status === 'available'
                      ? formatBytes(liveProc.workingSetBytes.value)
                      : '—'}
                </span>
              </span>
              <span class="pg-focus-mode">
                {model.mode === 'historical' ? 'Exited' : model.mode === 'paused' ? 'Paused' : 'Live'}
              </span>
            </div>

          {:else if node.kind === 'ancestor' || node.kind === 'child'}
            <div class="pg-card-stripe" aria-hidden="true"></div>
            <div class="pg-card-top">
              <div class="pg-card-title-wrap">
                <span class="pg-card-title" title={node.label}>{node.label}</span>
              </div>
              {#if fullNode?.key && fullNode.kind === 'process'}
                <button
                  type="button"
                  class="pg-hover-focus"
                  title="Make this the focus process"
                  onclick={(e) => {
                    e.stopPropagation();
                    onRecenter(fullNode.key!, fullNode.label);
                  }}
                >
                  Focus
                </button>
              {/if}
            </div>
            <div class="pg-card-sub num">
              {#if fullNode?.exitedAtMs}
                <Icon name="clock" size={11} />
                <span>Exited {formatTime(fullNode.exitedAtMs)}</span>
              {:else}
                <span>PID {fullNode?.pid ?? '—'}</span>
                {#if liveProc?.cpuPercent.status === 'available'}
                  <span class="pg-sub-dot" aria-hidden="true"></span>
                  <span>{formatCpu(liveProc.cpuPercent.value)}</span>
                {/if}
                {#if node.kind === 'ancestor' && fullNode}
                  <span class="pg-sub-state" title={stateLabel(fullNode.state, fullNode.inference)}>
                    {fullNode.state === 'reportedByWindows' ? 'Reported' : 'Inferred'}
                  </span>
                {/if}
              {/if}
            </div>

          {:else if node.kind === 'ghost'}
            <div class="pg-card-top">
              <div class="pg-card-title-wrap">
                <Icon name="clock" size={13} />
                <span class="pg-card-title" title={node.label}>{node.label}</span>
              </div>
            </div>
            <div class="pg-card-sub">
              <span>{node.subtitle || 'Not in snapshot'}</span>
            </div>

          {:else if node.kind === 'overflow'}
            <div class="pg-overflow-inner">
              <span class="pg-card-title">{node.label}</span>
              <span class="pg-card-sub num">{node.subtitle}</span>
            </div>

          {:else if node.kind === 'hub' && hubObj}
            <div class="pg-hub-left">
              <span class="pg-hub-icon" aria-hidden="true">
                <Icon name={hubIcon(node.hubKind)} size={15} />
              </span>
              <div class="pg-hub-text">
                <div class="pg-hub-title-row">
                  <span class="pg-card-title">{hubObj.label}</span>
                  <span class="pg-count-badge num">{hubObj.count}</span>
                </div>
                <div class="pg-card-sub">
                  {#if hubObj.state === 'notVisible'}
                    <Icon name="lock" size={10} />
                    <span>Not visible</span>
                  {:else if hubObj.state === 'noneObserved'}
                    <span>None observed</span>
                  {:else}
                    <span>{node.isExpanded ? 'Expanded' : 'Click to expand'}</span>
                  {/if}
                </div>
              </div>
            </div>
            {#if hubObj.previewItems.length > 0}
              <span class="pg-hub-chevron" aria-hidden="true">
                <Icon name={node.isExpanded ? 'chevron-down' : 'chevron-right'} size={14} />
              </span>
            {/if}

          {:else if node.kind === 'hubItem'}
            <div class="pg-item-inner">
              <span class="pg-item-primary" title={node.label}>{node.label}</span>
              {#if node.subtitle}
                <span class="pg-item-secondary" title={node.subtitle}>{node.subtitle}</span>
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    </div>

    <!-- Edge label pill shown on hover (unscaled, like React Flow edge labels) -->
    {#if hoveredEdgeInfo}
      <div
        class="pg-edge-label"
        style="left:{hoveredEdgeInfo.x}px;top:{hoveredEdgeInfo.y}px;"
      >
        <span class={['pg-edge-label-dot', `is-${hoveredEdgeInfo.state}`]} aria-hidden="true"></span>
        <span>{hoveredEdgeInfo.label}</span>
      </div>
    {/if}

    <!-- Node toolbar for the selected card (fixed size above the node) -->
    {#if toolbarPos && selectedLayoutNode}
      <div
        class={['pg-toolbar', toolbarPos.placeBelow && 'is-below']}
        style="left:{toolbarPos.left}px;top:{toolbarPos.top}px;"
        role="toolbar"
        tabindex="-1"
        aria-label="Selected card actions"
        onpointerdown={(e) => e.stopPropagation()}
        oncontextmenu={(e) => e.preventDefault()}
      >
        {#if canFocusSelected && selectedFullNode?.key}
          <button
            type="button"
            class="pg-toolbar-btn is-primary"
            title="Make this the focus process (R)"
            onclick={() => {
              const n = selectedFullNode;
              if (n?.key) onRecenter(n.key, n.label);
            }}
          >
            <Icon name="center" size={12} />
            <span>Focus</span>
          </button>
        {/if}
        {#if selectedLayoutNode.kind === 'hub'}
          <button
            type="button"
            class="pg-toolbar-btn"
            title={selectedLayoutNode.isExpanded ? 'Collapse items' : 'Expand items'}
            onclick={() => {
              if (selectedLayoutNode) onToggleHub(selectedLayoutNode.id);
            }}
          >
            <Icon name={selectedLayoutNode.isExpanded ? 'chevron-down' : 'chevron-right'} size={12} />
            <span>{selectedLayoutNode.isExpanded ? 'Collapse' : 'Expand'}</span>
          </button>
        {/if}
        {#if selectedHasWhy && selectedNodeId}
          <button
            type="button"
            class="pg-toolbar-btn"
            title="Why is this here?"
            onclick={(e) => {
              const why = whyTargetFor(selectedNodeId!);
              if (why) onOpenWhy(why, e.currentTarget as HTMLElement);
            }}
          >
            <Icon name="help" size={12} />
            <span>Why</span>
          </button>
        {/if}
      </div>
    {/if}

    <!-- Minimap overview (click or drag to move the viewport) -->
    {#if showMinimap}
      <div
        bind:this={miniEl}
        class={['pg-minimap', miniDragging && 'is-dragging']}
        role="img"
        aria-label="Graph overview map. Click or drag to move the view."
        title="Overview map — click or drag to move"
        onpointerdown={miniPointerDown}
        onpointermove={miniPointerMove}
        onpointerup={miniPointerUp}
        onpointercancel={miniPointerUp}
        oncontextmenu={(e) => e.preventDefault()}
      >
        <svg viewBox="0 0 {MINI_W} {MINI_H}" aria-hidden="true">
          {#each miniNodes as mn (mn.id)}
            <rect
              x={mn.x}
              y={mn.y}
              width={mn.w}
              height={mn.h}
              rx="3"
              class={['pg-mini-rect', `is-${mn.tone}`, mn.selected && 'is-selected']}
            />
          {/each}
          <path class="pg-mini-mask" fill-rule="evenodd" d={miniMaskPath} />
          <rect
            class="pg-mini-viewport"
            x={mini.viewX}
            y={mini.viewY}
            width={Math.max(4, mini.viewW)}
            height={Math.max(4, mini.viewH)}
            rx="4"
          />
        </svg>
      </div>
    {/if}

    <!-- Vertical viewport control panel -->
    <div class="pg-controls" role="group" aria-label="Graph view controls">
      <button type="button" class="pg-ctrl-btn" title="Zoom in (+)" aria-label="Zoom in" disabled={locked} onclick={() => zoomBy(1.18)}>
        <Icon name="plus" size={14} />
      </button>
      <button type="button" class="pg-ctrl-zoom num" title="Reset zoom to 100%" disabled={locked} onclick={resetZoom}>
        {Math.round(zoom * 100)}%
      </button>
      <button type="button" class="pg-ctrl-btn" title="Zoom out (-)" aria-label="Zoom out" disabled={locked} onclick={() => zoomBy(1 / 1.18)}>
        <Icon name="minus" size={14} />
      </button>
      <span class="pg-ctrl-sep" aria-hidden="true"></span>
      <button type="button" class="pg-ctrl-btn" title="Fit graph (0)" aria-label="Fit graph" onclick={() => fitView(true)}>
        <Icon name="fit" size={14} />
      </button>
      <button type="button" class="pg-ctrl-btn" title="Center on focus" aria-label="Center on focus" onclick={centerFocus}>
        <Icon name="center" size={14} />
      </button>
      <span class="pg-ctrl-sep" aria-hidden="true"></span>
      <button
        type="button"
        class={['pg-ctrl-btn', locked && 'is-on']}
        title={locked ? 'Unlock pan and zoom' : 'Lock pan and zoom'}
        aria-label={locked ? 'Unlock pan and zoom' : 'Lock pan and zoom'}
        aria-pressed={locked}
        onclick={() => (locked = !locked)}
      >
        <Icon name={locked ? 'lock' : 'eye'} size={14} />
      </button>
      <button
        type="button"
        class={['pg-ctrl-btn', showMinimap && 'is-on']}
        title={showMinimap ? 'Hide overview map' : 'Show overview map'}
        aria-label={showMinimap ? 'Hide overview map' : 'Show overview map'}
        aria-pressed={showMinimap}
        onclick={() => (showMinimap = !showMinimap)}
      >
        <Icon name="map" size={14} />
      </button>
    </div>

    <!-- Right-click context menu -->
    {#if contextMenu && contextItems.length > 0}
      <div
        class="pg-context-menu"
        role="menu"
        tabindex="-1"
        aria-label="Card actions"
        style="left:{contextMenu.x}px;top:{contextMenu.y}px;"
        onpointerdown={(e) => e.stopPropagation()}
        oncontextmenu={(e) => e.preventDefault()}
      >
        {#each contextItems as item (item.label)}
          <button
            type="button"
            class={['pg-context-item', item.primary && 'is-primary']}
            role="menuitem"
            onclick={() => runContextItem(item)}
          >
            <Icon name={item.icon} size={13} />
            <span>{item.label}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <!-- Fixed legend bar outside pan/zoom -->
  <div class="legend-bar" aria-label="Graph legend">
    <span class="legend-item">
      <span class="legend-line" aria-hidden="true"></span>
      <span>Reported by Windows</span>
    </span>
    <span class="legend-item">
      <span class="legend-line inferred" aria-hidden="true"></span>
      <span>Inferred</span>
    </span>
    <span class="legend-item">
      <span class="legend-line unavailable" aria-hidden="true"></span>
      <span>Not visible</span>
    </span>
    <span class="legend-item">
      <Icon name="clock" size={12} />
      <span>Exited (last seen)</span>
    </span>
    <span class="legend-item" style="margin-left:auto;color:var(--color-ink-3);">
      <span>Click edge or press <span class="kbd">W</span> for evidence · right-click a card for actions</span>
    </span>
  </div>
</div>
