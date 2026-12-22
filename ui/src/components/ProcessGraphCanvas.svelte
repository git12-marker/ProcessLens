<script lang="ts">
  import {
    formatBytes,
    formatCpu,
    formatTime,
    processKeyId,
    stateLabel,
    type ProcessKey,
    type RoadmapModel,
    type WhyTarget
  } from '../lib/types';
  import { processStore } from '../lib/stores/processes.svelte';
  import { layoutRoadmap, type LayoutEdge, type LayoutFilters, type LayoutNode } from '../lib/roadmap/layout';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    model: RoadmapModel;
    selectedNodeId: string | null;
    expandedHubs: Set<string>;
    filters: LayoutFilters;
    searchMatchIds: Set<string>;
    hintDismissed: boolean;
    onSelectNode: (id: string) => void;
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
    searchMatchIds,
    hintDismissed,
    onSelectNode,
    onToggleHub,
    onRecenter,
    onOpenWhy,
    onDismissHint,
    onGetEdgeWhy
  }: Props = $props();

  const MIN_ZOOM = 0.35;
  const MAX_ZOOM = 1.85;

  let viewportEl = $state<HTMLDivElement | null>(null);
  let viewportW = $state(900);
  let viewportH = $state(640);

  let panX = $state(420);
  let panY = $state(320);
  let zoom = $state(0.95);
  let isPanning = $state(false);
  let hoveredEdgeId = $state<string | null>(null);

  let dragStartX = 0;
  let dragStartY = 0;
  let dragStartPanX = 0;
  let dragStartPanY = 0;
  let lastFocusId = '';

  let layout = $derived(layoutRoadmap(model, { expandedHubs, filters }));
  let nodeById = $derived(new Map(layout.nodes.map((n) => [n.id, n])));

  // Build SVG world bounds covering every node + column headers with generous padding
  let svgBounds = $derived.by(() => {
    const pad = 120;
    const minX = layout.bounds.minX - pad;
    const minY = layout.bounds.minY - pad;
    const width = Math.max(400, layout.bounds.maxX - layout.bounds.minX + pad * 2);
    const height = Math.max(400, layout.bounds.maxY - layout.bounds.minY + pad * 2);
    return { minX, minY, width, height };
  });

  // Neighborhood highlight sets when a node is selected
  let connectedInfo = $derived.by(() => {
    if (!selectedNodeId) return null;
    const nodes = new Set<string>([selectedNodeId]);
    const edges = new Set<string>();
    for (const e of layout.edges) {
      if (e.source === selectedNodeId || e.target === selectedNodeId) {
        nodes.add(e.source);
        nodes.add(e.target);
        edges.add(e.id);
      }
    }
    return { nodes, edges };
  });

  // Precompute rendered edge & node view models in $derived.by (no {@const} warnings in Svelte 5)
  let renderedEdges = $derived.by(() =>
    layout.edges
      .map((edge) => {
        const d = edgePath(edge);
        if (!d) return null;
        const isSelected = Boolean(connectedInfo?.edges.has(edge.id));
        const isHovered = hoveredEdgeId === edge.id;
        const isDimmed = Boolean(connectedInfo && !connectedInfo.edges.has(edge.id) && !isHovered);
        const marker =
          isSelected || isHovered
            ? 'url(#pg-arrow-signal)'
            : edge.state === 'reportedByWindows'
              ? 'url(#pg-arrow-reported)'
              : edge.state === 'inferred'
                ? 'url(#pg-arrow-inferred)'
                : 'url(#pg-arrow-unavailable)';
        return { edge, d, isSelected, isHovered, isDimmed, marker };
      })
      .filter((e): e is NonNullable<typeof e> => e !== null)
  );

  let renderedNodes = $derived.by(() => {
    void processStore.metricsVersion;
    return layout.nodes.map((node) => {
      const isSelected = selectedNodeId === node.id;
      const isSearchMatch = searchMatchIds.has(node.id);
      const isDimmed = Boolean(connectedInfo && !connectedInfo.nodes.has(node.id) && !isSearchMatch);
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

  function getRoadmapNodeById(id: string) {
    if (model.focus.id === id) return model.focus;
    return (
      model.ancestors.find((a) => a.id === id) ??
      model.children.find((c) => c.id === id) ??
      null
    );
  }

  function fitView() {
    const b = layout.bounds;
    const graphW = Math.max(200, b.maxX - b.minX);
    const graphH = Math.max(160, b.maxY - b.minY);
    const pad = 44;
    const zx = (viewportW - pad * 2) / graphW;
    const zy = (viewportH - pad * 2) / graphH;
    const nextZoom = Math.max(MIN_ZOOM, Math.min(1.04, Math.min(zx, zy)));
    const centerX = (b.minX + b.maxX) / 2;
    const centerY = (b.minY + b.maxY) / 2;
    zoom = nextZoom;
    panX = viewportW / 2 - centerX * nextZoom;
    panY = viewportH / 2 - centerY * nextZoom;
  }

  function centerFocus() {
    const focusNode = nodeById.get(model.focus.id);
    if (!focusNode) return;
    const targetZoom = Math.max(0.85, Math.min(1.05, zoom));
    zoom = targetZoom;
    panX = viewportW / 2 - focusNode.x * targetZoom;
    panY = viewportH / 2 - focusNode.y * targetZoom;
  }

  function resetZoom() {
    const focusNode = nodeById.get(model.focus.id);
    const cx = focusNode?.x ?? 0;
    const cy = focusNode?.y ?? 0;
    zoom = 1;
    panX = viewportW / 2 - cx;
    panY = viewportH / 2 - cy;
  }

  function zoomBy(factor: number, anchorX = viewportW / 2, anchorY = viewportH / 2) {
    const nextZoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom * factor));
    const worldX = (anchorX - panX) / zoom;
    const worldY = (anchorY - panY) / zoom;
    zoom = nextZoom;
    panX = anchorX - worldX * nextZoom;
    panY = anchorY - worldY * nextZoom;
  }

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

  // Auto-fit when switching focus OR when expanding a hub causes nodes to clip off-screen
  let lastExpandedKey = '';
  $effect(() => {
    const fid = model.focus.id;
    const expKey = Array.from(expandedHubs).sort().join(',');
    void viewportW;
    void viewportH;
    if (fid !== lastFocusId && viewportW > 0 && viewportH > 0) {
      lastFocusId = fid;
      lastExpandedKey = expKey;
      fitView();
    } else if (expKey !== lastExpandedKey && viewportW > 0 && viewportH > 0) {
      lastExpandedKey = expKey;
      if (expandedHubs.size > 0) {
        const rightEdge = layout.bounds.maxX * zoom + panX;
        const bottomEdge = layout.bounds.maxY * zoom + panY;
        if (rightEdge > viewportW - 24 || bottomEdge > viewportH - 24) {
          fitView();
        }
      }
    }
  });

  function handlePointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest('.pg-node') || target.closest('.pg-edge-hit') || target.closest('.pg-controls')) {
      return;
    }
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
    const rect = viewportEl?.getBoundingClientRect();
    const ax = rect ? e.clientX - rect.left : viewportW / 2;
    const ay = rect ? e.clientY - rect.top : viewportH / 2;
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    zoomBy(factor, ax, ay);
  }

  function edgePath(edge: LayoutEdge): string {
    const src = nodeById.get(edge.source);
    const dst = nodeById.get(edge.target);
    if (!src || !dst) return '';

    const x1 = src.x + src.width / 2;
    const y1 = src.y;
    const x2 = dst.x - dst.width / 2;
    const y2 = dst.y;
    const dx = Math.max(44, Math.abs(x2 - x1) * 0.5);
    return `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
  }

  function hubIcon(kind?: LayoutNode['hubKind']): IconName {
    if (kind === 'modules') return 'layers';
    if (kind === 'network') return 'globe';
    if (kind === 'services') return 'server';
    return 'info';
  }

  function handleCanvasKeyDown(e: KeyboardEvent) {
    const order = layout.navOrder;
    if (order.length === 0) return;
    const idx = selectedNodeId ? order.indexOf(selectedNodeId) : -1;

    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      e.preventDefault();
      onSelectNode(order[idx < 0 ? 0 : (idx + 1) % order.length]);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault();
      onSelectNode(order[idx < 0 ? 0 : (idx - 1 + order.length) % order.length]);
    } else if (e.key === '+' || e.key === '=') {
      e.preventDefault();
      zoomBy(1.18);
    } else if (e.key === '-') {
      e.preventDefault();
      zoomBy(1 / 1.18);
    } else if (e.key === '0') {
      e.preventDefault();
      fitView();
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

  let dotStep = $derived(Math.max(14, 24 * zoom));
  let dotOffsetX = $derived(((panX % dotStep) + dotStep) % dotStep);
  let dotOffsetY = $derived(((panY % dotStep) + dotStep) % dotStep);
</script>

<div class="pg-stage">
  {#if !hintDismissed}
    <div class="banner banner-hint" role="note">
      <span>
        Drag to pan · scroll to zoom · click any card or edge to inspect · double-click a process to focus · <span class="kbd">?</span> for shortcuts.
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
    class={['pg-viewport', isPanning && 'is-panning']}
    role="application"
    aria-label="Interactive process graph canvas. Switch to Outline view for full screen-reader navigation."
    tabindex="0"
    style="background-size:{dotStep}px {dotStep}px;background-position:{dotOffsetX}px {dotOffsetY}px;"
    onpointerdown={handlePointerDown}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={handlePointerUp}
    onwheel={handleWheel}
    ondblclick={(e) => {
      if (!(e.target as HTMLElement).closest('.pg-node')) fitView();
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

        {#each renderedEdges as { edge, d, isSelected, isHovered, isDimmed, marker } (edge.id)}
          <g class={['pg-edge-group', isDimmed && 'is-dimmed']}>
            <path
              {d}
              class={[
                'pg-edge-path',
                edge.state === 'reportedByWindows' && 'is-reported',
                edge.state === 'inferred' && 'is-inferred',
                edge.state === 'unavailable' && 'is-unavailable',
                (isSelected || isHovered) && 'is-active'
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
          onclick={() => {
            if (node.kind === 'hub') {
              onToggleHub(node.id);
              onSelectNode(node.id);
            } else if (node.kind === 'hubItem' && node.parentHubId) {
              onSelectNode(node.parentHubId);
            } else {
              onSelectNode(node.id);
            }
          }}
          ondblclick={() => {
            if (fullNode?.key && fullNode.kind === 'process' && fullNode.id !== model.focus.id) {
              onRecenter(fullNode.key, fullNode.label);
            }
          }}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              if (node.kind === 'hub') {
                onToggleHub(node.id);
              }
              onSelectNode(node.parentHubId ?? node.id);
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

    <!-- Floating viewport control pill -->
    <div class="pg-controls" aria-label="Graph zoom controls">
      <button type="button" class="pg-ctrl-btn" title="Zoom out (-)" aria-label="Zoom out" onclick={() => zoomBy(1 / 1.18)}>
        <Icon name="minus" size={13} />
      </button>
      <button type="button" class="pg-ctrl-zoom num" title="Reset zoom to 100%" onclick={resetZoom}>
        {Math.round(zoom * 100)}%
      </button>
      <button type="button" class="pg-ctrl-btn" title="Zoom in (+)" aria-label="Zoom in" onclick={() => zoomBy(1.18)}>
        <Icon name="plus" size={13} />
      </button>
      <span class="pg-ctrl-sep" aria-hidden="true"></span>
      <button type="button" class="pg-ctrl-btn" title="Center on focus" aria-label="Center on focus" onclick={centerFocus}>
        <Icon name="center" size={13} />
      </button>
      <button type="button" class="pg-ctrl-btn" title="Fit graph (0)" aria-label="Fit graph" onclick={fitView}>
        <Icon name="fit" size={13} />
      </button>
    </div>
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
      <span>Click an edge or press <span class="kbd">W</span> for evidence</span>
    </span>
  </div>
</div>
