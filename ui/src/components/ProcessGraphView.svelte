<script lang="ts">
  import {
    formatTime,
    type ProcessKey,
    type RoadmapModel,
    type RoadmapNode,
    type SignatureInfo,
    type WhyTarget
  } from '../lib/types';
  import type { GraphLayoutMode } from '../lib/roadmap/layout';
  import type {
    BreadcrumbEntry,
    NodeSearchMatch,
    RelationFilters,
    SidePanelTab
  } from '../lib/stores/roadmap.svelte';
  import Icon from './Icon.svelte';
  import ProcessGraphCanvas from './ProcessGraphCanvas.svelte';
  import ProcessGraphInspector from './ProcessGraphInspector.svelte';
  import ProcessGraphOutline from './ProcessGraphOutline.svelte';

  interface Props {
    model: RoadmapModel | null;
    loading: boolean;
    error: string | null;
    breadcrumb: BreadcrumbEntry[];
    canGoBack: boolean;
    selectedNodeId: string | null;
    selectedNode: RoadmapNode | null;
    expandedHubs: Set<string>;
    filters: RelationFilters;
    viewMode: 'map' | 'list';
    layoutMode: GraphLayoutMode;
    sidePanelOpen: boolean;
    sidePanelTab: SidePanelTab;
    searchQuery: string;
    searchMatches: NodeSearchMatch[];
    hintDismissed: boolean;
    signature: SignatureInfo | null;
    signatureLoading: boolean;
    signatureError: string | null;
    hideSensitive: boolean;
    maskSensitive: (value: string, kind: 'path' | 'command' | 'user') => string;
    onBack: () => void;
    onJumpBreadcrumb: (idx: number) => void;
    onRefreshDetails: () => void;
    onToggleViewMode: (mode: 'map' | 'list') => void;
    onLayoutModeChange: (mode: GraphLayoutMode) => void;
    onToggleSidePanel: () => void;
    onSidePanelTab: (tab: SidePanelTab) => void;
    onSearchChange: (q: string) => void;
    onRevealMatch: (match: NodeSearchMatch) => void;
    onFilterChange: (key: keyof RelationFilters, value: boolean) => void;
    onSelectNode: (id: string) => void;
    onClearSelection: () => void;
    onToggleHub: (hubId: string) => void;
    onRecenter: (key: ProcessKey, label: string) => void;
    onExtendAncestors: () => void;
    onOpenWhy: (target: WhyTarget, el?: HTMLElement | null) => void;
    onGetEdgeWhy: (edgeId: string) => WhyTarget | null;
    onDismissHint: () => void;
    onBackToExplorer: () => void;
    onVerifySignature: (key: ProcessKey) => void;
    onAnnounce: (msg: string) => void;
  }

  let {
    model,
    loading,
    error,
    breadcrumb,
    canGoBack,
    selectedNodeId,
    selectedNode,
    expandedHubs,
    filters,
    viewMode,
    layoutMode,
    sidePanelOpen,
    sidePanelTab,
    searchQuery,
    searchMatches,
    hintDismissed,
    signature,
    signatureLoading,
    signatureError,
    hideSensitive,
    maskSensitive,
    onBack,
    onJumpBreadcrumb,
    onRefreshDetails,
    onToggleViewMode,
    onLayoutModeChange,
    onToggleSidePanel,
    onSidePanelTab,
    onSearchChange,
    onRevealMatch,
    onFilterChange,
    onSelectNode,
    onClearSelection,
    onToggleHub,
    onRecenter,
    onExtendAncestors,
    onOpenWhy,
    onGetEdgeWhy,
    onDismissHint,
    onBackToExplorer,
    onVerifySignature,
    onAnnounce
  }: Props = $props();

  let searchEl = $state<HTMLInputElement | null>(null);
  let inspectorWidth = $state(380);
  let isResizing = $state(false);

  export function focusSearch() {
    searchEl?.focus();
    searchEl?.select();
  }

  let searchMatchIds = $derived(new Set(searchMatches.map((m) => m.id)));

  function startResize(e: PointerEvent) {
    e.preventDefault();
    isResizing = true;
    const startX = e.clientX;
    const startW = inspectorWidth;
    const onMove = (ev: PointerEvent) => {
      const next = startW + (startX - ev.clientX);
      inspectorWidth = Math.max(300, Math.min(520, next));
    };
    const onUp = () => {
      isResizing = false;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  }
</script>

<section class="roadmap" aria-label="Process Graph">
  {#if loading && !model}
    <div class="state-card" style="flex:1;">
      <Icon name="map" size={26} />
      <h3>Building process graph…</h3>
      <p>Reading origin chain, live children, loaded modules, network endpoints, and hosted services.</p>
    </div>
  {:else if error && !model}
    <div class="state-card" style="flex:1;">
      <Icon name="alert" size={26} />
      <h3>Could not load the process graph.</h3>
      <p>{error}</p>
      <div style="display:flex;gap:8px;">
        <button type="button" class="btn btn-primary" onclick={onRefreshDetails}>Try again</button>
        <button type="button" class="btn" onclick={onBackToExplorer}>Back to Explorer</button>
      </div>
    </div>
  {:else if model}
    {#if model.mode === 'historical'}
      <div class="banner banner-historical" role="status">
        <span>
          <strong>{model.focus.label}</strong> exited
          {#if model.focus.exitedAtMs}at <span class="num">{formatTime(model.focus.exitedAtMs)}</span>{/if}.
          Showing the last known snapshot.
        </span>
        <button type="button" class="btn btn-sm" onclick={onBackToExplorer}>Back to Explorer</button>
      </div>
    {/if}

    <!-- Streamlined 2-bar header (+90px more vertical graph canvas space) -->
    <div class="pg-header">
      <div class="pg-header-row">
        <div class="pg-header-left">
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => (canGoBack ? onBack() : onBackToExplorer())}
            title={canGoBack ? 'Go back (Alt+Left)' : 'Back to Explorer (Esc)'}
          >
            <Icon name="chevron-left" size={14} />
            <span>{canGoBack ? 'Back' : 'Explorer'}</span>
          </button>

          <nav class="breadcrumb" aria-label="Focus trail">
            {#each breadcrumb as crumb, idx}
              {#if idx > 0}
                <Icon name="chevron-right" size={12} />
              {/if}
              <button
                type="button"
                class={['crumb-btn', idx === breadcrumb.length - 1 && 'current']}
                aria-current={idx === breadcrumb.length - 1 ? 'location' : undefined}
                disabled={idx === breadcrumb.length - 1}
                onclick={() => onJumpBreadcrumb(idx)}
              >
                {crumb.label}
              </button>
            {/each}
          </nav>

          {#if model.mode === 'live'}
            <span class="pill pill-live">
              <span class="live-dot" aria-hidden="true"></span>
              <span>Live</span>
            </span>
          {:else if model.mode === 'paused'}
            <span class="pill pill-paused">
              <Icon name="pause" size={11} />
              <span>Paused</span>
            </span>
          {:else}
            <span class="pill pill-historical">
              <Icon name="clock" size={11} />
              <span>Historical</span>
            </span>
          {/if}
        </div>

        <div class="pg-header-right">
          <div class="search-wrap" style="width:196px;">
            <span class="search-icon"><Icon name="search" size={13} /></span>
            <input
              bind:this={searchEl}
              type="text"
              class="input"
              style="height:28px;"
              placeholder="Find node or item…"
              aria-label="Search process graph nodes"
              value={searchQuery}
              oninput={(e) => onSearchChange((e.currentTarget as HTMLInputElement).value)}
            />
            {#if searchQuery}
              <button
                type="button"
                class="search-clear"
                aria-label="Clear search"
                onclick={() => onSearchChange('')}
              >
                <Icon name="close" size={12} />
              </button>
              <div class="search-results-popover" role="listbox" aria-label="Search matches">
                {#if searchMatches.length === 0}
                  <div class="footnote" style="padding:8px;">No matching nodes or items.</div>
                {:else}
                  {#each searchMatches as match (`${match.region}:${match.label}:${match.subtitle}`)}
                    <button
                      type="button"
                      class="search-result-item"
                      role="option"
                      aria-selected="false"
                      onclick={() => onRevealMatch(match)}
                    >
                      <span style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                        <strong>{match.label}</strong>
                        <span class="cell-muted"> · {match.region}</span>
                      </span>
                      {#if match.collapsedHubId}
                        <span class="pill pill-signal" style="height:18px;font-size:10px;">Reveal</span>
                      {/if}
                    </button>
                  {/each}
                {/if}
              </div>
            {/if}
          </div>

          <div class="pg-layout-control">
            <span class="pg-layout-label">Layout</span>
            <div class="nav-tabs pg-layout-tabs" role="group" aria-label="Graph layout">
              <button
                type="button"
                class={['nav-tab', layoutMode === 'standard' && 'active']}
                style="height:22px;padding:0 9px;font-size:var(--text-xs);"
                aria-pressed={layoutMode === 'standard'}
                title="Stack hub items in a grid"
                onclick={() => onLayoutModeChange('standard')}
              >
                <span>Standard</span>
              </button>
              <button
                type="button"
                class={['nav-tab', layoutMode === 'crescent' && 'active']}
                style="height:22px;padding:0 9px;font-size:var(--text-xs);"
                aria-pressed={layoutMode === 'crescent'}
                title="Arrange expanded hub items along a crescent arc"
                onclick={() => onLayoutModeChange('crescent')}
              >
                <span>Crescent</span>
              </button>
            </div>
          </div>

          <div class="nav-tabs" style="height:28px;" role="group" aria-label="Graph view mode">
            <button
              type="button"
              class={['nav-tab', viewMode === 'map' && 'active']}
              style="height:22px;padding:0 9px;font-size:var(--text-xs);"
              aria-pressed={viewMode === 'map'}
              onclick={() => onToggleViewMode('map')}
            >
              <Icon name="map" size={12} />
              <span>Canvas</span>
            </button>
            <button
              type="button"
              class={['nav-tab', viewMode === 'list' && 'active']}
              style="height:22px;padding:0 9px;font-size:var(--text-xs);"
              aria-pressed={viewMode === 'list'}
              onclick={() => onToggleViewMode('list')}
            >
              <Icon name="list" size={12} />
              <span>Outline</span>
            </button>
          </div>

          <button
            type="button"
            class="btn btn-sm"
            disabled={loading}
            onclick={onRefreshDetails}
            title="Re-read modules, network endpoints, and services"
          >
            <Icon name="refresh" size={12} />
            <span>{loading ? 'Refreshing…' : 'Refresh'}</span>
          </button>

          <button
            type="button"
            class={['icon-btn', sidePanelOpen && 'active']}
            aria-label={sidePanelOpen ? 'Hide inspector panel' : 'Show inspector panel'}
            title={sidePanelOpen ? 'Hide inspector' : 'Show inspector'}
            onclick={onToggleSidePanel}
          >
            <Icon name="sidebar" size={15} />
          </button>
        </div>
      </div>

      <!-- Context strip: plain-language summary + interactive filter chips -->
      <div class="pg-context-strip">
        <p class="roadmap-summary">{model.summarySentence}</p>
        <div class="filter-chips" role="group" aria-label="Toggle graph layers">
          <button
            type="button"
            class={['filter-chip', filters.children && 'active']}
            aria-pressed={filters.children}
            onclick={() => onFilterChange('children', !filters.children)}
          >
            <span>Children</span>
            <span class="num chip-count">{model.totalChildrenCount}</span>
          </button>
          <button
            type="button"
            class={['filter-chip', filters.modules && 'active']}
            aria-pressed={filters.modules}
            onclick={() => onFilterChange('modules', !filters.modules)}
          >
            <span>Modules</span>
            <span class="num chip-count">{model.modulesHub.count}</span>
          </button>
          <button
            type="button"
            class={['filter-chip', filters.network && 'active']}
            aria-pressed={filters.network}
            onclick={() => onFilterChange('network', !filters.network)}
          >
            <span>Network</span>
            <span class="num chip-count">{model.networkHub.count}</span>
          </button>
          <button
            type="button"
            class={['filter-chip', filters.services && 'active']}
            aria-pressed={filters.services}
            onclick={() => onFilterChange('services', !filters.services)}
          >
            <span>Services</span>
            <span class="num chip-count">{model.servicesHub.count}</span>
          </button>
        </div>
      </div>
    </div>

    <div
      class={['pg-body', !sidePanelOpen && 'no-inspector', isResizing && 'is-resizing']}
      style={sidePanelOpen ? `grid-template-columns: minmax(0, 1fr) 5px ${inspectorWidth}px;` : undefined}
    >
      {#if viewMode === 'map'}
        <ProcessGraphCanvas
          {model}
          {selectedNodeId}
          {expandedHubs}
          {filters}
          {layoutMode}
          {searchMatchIds}
          {hintDismissed}
          {onSelectNode}
          {onClearSelection}
          {onToggleHub}
          {onRecenter}
          {onOpenWhy}
          {onDismissHint}
          {onGetEdgeWhy}
        />
      {:else}
        <ProcessGraphOutline
          {model}
          {filters}
          {onRecenter}
          {onSelectNode}
          {onOpenWhy}
          {onExtendAncestors}
          onRestoreFilter={(k) => onFilterChange(k, true)}
          onOpenHubTab={(tab) => onSidePanelTab(tab)}
        />
      {/if}

      {#if sidePanelOpen}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class="split-resizer"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize inspector panel"
          tabindex="0"
          onpointerdown={startResize}
          onkeydown={(e) => {
            if (e.key === 'ArrowLeft') inspectorWidth = Math.min(520, inspectorWidth + 16);
            else if (e.key === 'ArrowRight') inspectorWidth = Math.max(300, inspectorWidth - 16);
          }}
        ></div>

        <ProcessGraphInspector
          {model}
          {selectedNode}
          activeTab={sidePanelTab}
          {signature}
          {signatureLoading}
          {signatureError}
          {hideSensitive}
          {maskSensitive}
          onTabChange={onSidePanelTab}
          onClose={onToggleSidePanel}
          {onRecenter}
          {onOpenWhy}
          {onVerifySignature}
          {onAnnounce}
        />
      {/if}
    </div>
  {/if}
</section>
