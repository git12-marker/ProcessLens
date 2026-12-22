<script lang="ts">
  import cytoscape, { type Core } from 'cytoscape';
  import { buildCytoElements, buildCytoStylesheet, updateCytoMetricLabels } from '../lib/roadmap/cyto';
  import { layoutRoadmap, type LayoutFilters } from '../lib/roadmap/layout';
  import type { ProcessKey, RoadmapModel, WhyTarget } from '../lib/types';
  import Icon from './Icon.svelte';

  interface Props {
    model: RoadmapModel;
    resolvedTheme: 'dark' | 'light';
    selectedNodeId: string | null;
    expandedHubs: Set<string>;
    filters: LayoutFilters;
    searchMatchIds: Set<string>;
    hintDismissed: boolean;
    onSelectNode: (id: string) => void;
    onToggleHub: (hubId: string) => void;
    onRecenter: (key: ProcessKey, label: string) => void;
    onOpenWhy: (target: WhyTarget) => void;
    onDismissHint: () => void;
    onGetEdgeWhy: (edgeId: string) => WhyTarget | null;
  }

  let {
    model,
    resolvedTheme,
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

  let hostEl = $state<HTMLDivElement | null>(null);
  let cy: Core | null = null;

  let layout = $derived(layoutRoadmap(model, { expandedHubs, filters }));
  // Structural key distinguishes topology/expansion/filter changes from live metric-only updates
  let structureKey = $derived(
    [
      model.focus.id,
      model.ancestors.map((a) => `${a.id}:${a.kind}`).join(','),
      model.children.map((c) => c.id).join(','),
      model.overflowChildren.length,
      Array.from(expandedHubs).sort().join(','),
      filters.children ? '1' : '0',
      filters.modules ? '1' : '0',
      filters.network ? '1' : '0',
      filters.services ? '1' : '0'
    ].join('|')
  );

  let lastStructureKey = '';

  function fitView() {
    if (!cy) return;
    cy.fit(undefined, 48);
    if (cy.zoom() > 1.15) cy.zoom(1.0);
    cy.center();
  }

  function centerFocus() {
    if (!cy) return;
    const focusEle = cy.getElementById(model.focus.id);
    if (focusEle.length > 0) {
      cy.center(focusEle);
      if (cy.zoom() < 0.8) cy.zoom(0.95);
    }
  }

  function zoomBy(factor: number) {
    if (!cy) return;
    const next = Math.max(0.25, Math.min(2.5, cy.zoom() * factor));
    cy.zoom({
      level: next,
      renderedPosition: { x: cy.width() / 2, y: cy.height() / 2 }
    });
  }

  function applyHighlight(instance: Core, selId: string | null, matches: Set<string>) {
    instance.batch(() => {
      instance.elements().removeClass('selected-node highlighted dimmed search-match');
      if (matches.size > 0) {
        instance.nodes().forEach((n) => {
          const id = n.id();
          if (matches.has(id)) n.addClass('search-match');
        });
      }
      if (!selId) return;
      const sel = instance.getElementById(selId);
      if (sel.length === 0) return;
      sel.addClass('selected-node');
      const hood = sel.closedNeighborhood();
      instance.elements().not(hood).addClass('dimmed');
      hood.edges().addClass('highlighted');
    });
  }

  // Mount Cytoscape instance once
  $effect(() => {
    const el = hostEl;
    if (!el) return;
    const instance = cytoscape({
      container: el,
      elements: [],
      style: buildCytoStylesheet(),
      layout: { name: 'preset' },
      minZoom: 0.25,
      maxZoom: 2.5,
      wheelSensitivity: 0.25,
      userPanningEnabled: true,
      userZoomingEnabled: true,
      boxSelectionEnabled: false,
      autoungrabify: true
    });

    instance.on('tap', 'node', (evt) => {
      const node = evt.target;
      const id = node.id();
      const kind = node.data('kind');
      if (kind === 'hub') {
        onToggleHub(id);
        onSelectNode(id);
      } else if (kind === 'hubItem') {
        const parentHubId = node.data('parentHubId');
        if (parentHubId) onSelectNode(parentHubId);
      } else {
        onSelectNode(id);
      }
    });

    instance.on('dbltap', 'node', (evt) => {
      const id = evt.target.id();
      const match =
        model.ancestors.find((a) => a.id === id) ??
        model.children.find((c) => c.id === id);
      if (match && match.key && match.kind === 'process') {
        onRecenter(match.key, match.label);
      }
    });

    instance.on('tap', 'edge', (evt) => {
      const why = onGetEdgeWhy(evt.target.id());
      if (why) onOpenWhy(why);
    });

    const ro = new ResizeObserver(() => {
      instance.resize();
    });
    ro.observe(el);

    cy = instance;
    return () => {
      ro.disconnect();
      instance.destroy();
      cy = null;
    };
  });

  // Update stylesheet on theme switch
  $effect(() => {
    void resolvedTheme;
    if (!cy) return;
    // Wait one microtask so documentElement data-theme CSS variables have resolved
    queueMicrotask(() => {
      if (cy) cy.style(buildCytoStylesheet());
    });
  });

  // Update elements when structure changes; otherwise patch labels in place
  $effect(() => {
    if (!cy) return;
    const key = structureKey;
    const currentLayout = layout;
    if (key !== lastStructureKey) {
      const isNewFocus = !lastStructureKey.startsWith(`${model.focus.id}|`);
      lastStructureKey = key;
      cy.batch(() => {
        cy!.elements().remove();
        cy!.add(buildCytoElements(currentLayout));
      });
      if (isNewFocus) {
        queueMicrotask(() => fitView());
      }
    } else {
      updateCytoMetricLabels(cy, currentLayout);
    }
    applyHighlight(cy, selectedNodeId, searchMatchIds);
  });

  // Keep selection & search highlight in sync
  $effect(() => {
    if (!cy) return;
    applyHighlight(cy, selectedNodeId, searchMatchIds);
  });

  function handleCanvasKeyDown(e: KeyboardEvent) {
    const order = layout.navOrder;
    if (order.length === 0) return;
    const idx = selectedNodeId ? order.indexOf(selectedNodeId) : -1;

    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      e.preventDefault();
      const next = order[idx < 0 ? 0 : (idx + 1) % order.length];
      onSelectNode(next);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault();
      const prev = order[idx < 0 ? 0 : (idx - 1 + order.length) % order.length];
      onSelectNode(prev);
    } else if (e.key === '+' || e.key === '=') {
      e.preventDefault();
      zoomBy(1.2);
    } else if (e.key === '-') {
      e.preventDefault();
      zoomBy(0.84);
    } else if (e.key === 'r' || e.key === 'R') {
      if (!selectedNodeId) return;
      const proc =
        model.ancestors.find((a) => a.id === selectedNodeId) ??
        model.children.find((c) => c.id === selectedNodeId);
      if (proc && proc.key && proc.kind === 'process') {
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

<div class="roadmap-stage">
  {#if !hintDismissed}
    <div class="banner banner-hint" role="note">
      <span>
        Click a node to inspect. Click a hub to expand. Double-click a process to recenter. Press <span class="kbd">?</span> for shortcuts.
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

  <div class="cyto-wrap">
    <div class="canvas-column-labels" aria-hidden="true">
      <span class="col-tag">Origin</span>
      <span class="col-tag">Focus</span>
      <span class="col-tag">Dependencies</span>
    </div>

    <div class="canvas-controls" aria-label="Map zoom controls">
      <button type="button" class="icon-btn" title="Zoom out (-)" aria-label="Zoom out" onclick={() => zoomBy(0.84)}>
        <Icon name="minus" size={14} />
      </button>
      <button type="button" class="icon-btn" title="Zoom in (+)" aria-label="Zoom in" onclick={() => zoomBy(1.2)}>
        <Icon name="plus" size={14} />
      </button>
      <button type="button" class="icon-btn" title="Center on focus" aria-label="Center on focus" onclick={centerFocus}>
        <Icon name="center" size={14} />
      </button>
      <button type="button" class="icon-btn" title="Fit map" aria-label="Fit map" onclick={fitView}>
        <Icon name="fit" size={14} />
      </button>
    </div>

    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={hostEl}
      class="cyto-host"
      role="application"
      aria-label="Interactive process relationship map. Use List view for full screen-reader navigation."
      tabindex="0"
      onkeydown={handleCanvasKeyDown}
    ></div>
  </div>

  <!-- Fixed legend bar outside pan/zoom -->
  <div class="legend-bar" aria-label="Map legend">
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
