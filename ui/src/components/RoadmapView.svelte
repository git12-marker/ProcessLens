<script lang="ts">
  import {
    formatTime,
    signatureStatusLabel,
    unavailableText,
    type ProcessKey,
    type RoadmapModel,
    type RoadmapNode,
    type WhyTarget
  } from '../lib/types';
  import type {
    BreadcrumbEntry,
    NodeSearchMatch,
    RelationFilters,
    SidePanelTab
  } from '../lib/stores/roadmap.svelte';
  import Icon from './Icon.svelte';
  import RoadmapCanvas from './RoadmapCanvas.svelte';
  import RoadmapListView from './RoadmapListView.svelte';
  import RoadmapSidePanel from './RoadmapSidePanel.svelte';

  interface Props {
    model: RoadmapModel | null;
    loading: boolean;
    error: string | null;
    resolvedTheme: 'dark' | 'light';
    breadcrumb: BreadcrumbEntry[];
    canGoBack: boolean;
    selectedNodeId: string | null;
    selectedNode: RoadmapNode | null;
    expandedHubs: Set<string>;
    filters: RelationFilters;
    viewMode: 'map' | 'list';
    sidePanelOpen: boolean;
    sidePanelTab: SidePanelTab;
    searchQuery: string;
    searchMatches: NodeSearchMatch[];
    hintDismissed: boolean;
    maskSensitive: (value: string, kind: 'path' | 'command' | 'user') => string;
    onBack: () => void;
    onJumpBreadcrumb: (idx: number) => void;
    onRefreshDetails: () => void;
    onToggleViewMode: (mode: 'map' | 'list') => void;
    onToggleSidePanel: () => void;
    onSidePanelTab: (tab: SidePanelTab) => void;
    onSearchChange: (q: string) => void;
    onRevealMatch: (match: NodeSearchMatch) => void;
    onFilterChange: (key: keyof RelationFilters, value: boolean) => void;
    onSelectNode: (id: string) => void;
    onToggleHub: (hubId: string) => void;
    onRecenter: (key: ProcessKey, label: string) => void;
    onExtendAncestors: () => void;
    onOpenWhy: (target: WhyTarget, el?: HTMLElement | null) => void;
    onGetEdgeWhy: (edgeId: string) => WhyTarget | null;
    onDismissHint: () => void;
    onBackToExplorer: () => void;
  }

  let {
    model,
    loading,
    error,
    resolvedTheme,
    breadcrumb,
    canGoBack,
    selectedNodeId,
    selectedNode,
    expandedHubs,
    filters,
    viewMode,
    sidePanelOpen,
    sidePanelTab,
    searchQuery,
    searchMatches,
    hintDismissed,
    maskSensitive,
    onBack,
    onJumpBreadcrumb,
    onRefreshDetails,
    onToggleViewMode,
    onToggleSidePanel,
    onSidePanelTab,
    onSearchChange,
    onRevealMatch,
    onFilterChange,
    onSelectNode,
    onToggleHub,
    onRecenter,
    onExtendAncestors,
    onOpenWhy,
    onGetEdgeWhy,
    onDismissHint,
    onBackToExplorer
  }: Props = $props();

  let searchEl = $state<HTMLInputElement | null>(null);

  export function focusSearch() {
    searchEl?.focus();
    searchEl?.select();
  }

  let searchMatchIds = $derived(new Set(searchMatches.map((m) => m.id)));
  let launchSig = $derived(
    model?.launchFacts.signature?.status === 'available'
      ? model.launchFacts.signature.value
      : null
  );
</script>

<section class="roadmap" aria-label="Process Relationship Roadmap">
  {#if loading && !model}
    <div class="state-card" style="flex:1;">
      <Icon name="map" size={26} />
      <h3>Building relationship roadmap…</h3>
      <p>Reading origin chain, live children, loaded modules, network endpoints, and hosted services.</p>
    </div>
  {:else if error && !model}
    <div class="state-card" style="flex:1;">
      <Icon name="alert" size={26} />
      <h3>Could not load the roadmap.</h3>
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

    <div class="roadmap-header">
      <div class="roadmap-header-row">
        <div style="display:flex;align-items:center;gap:8px;min-width:0;flex-wrap:wrap;">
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

        <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
          <div class="search-wrap" style="width:200px;">
            <span class="search-icon"><Icon name="search" size={13} /></span>
            <input
              bind:this={searchEl}
              type="text"
              class="input"
              style="height:28px;"
              placeholder="Search nodes…"
              aria-label="Search roadmap nodes"
              value={searchQuery}
              oninput={(e) => onSearchChange((e.currentTarget as HTMLInputElement).value)}
            />
            {#if searchQuery}
              <button
                type="button"
                class="search-clear"
                aria-label="Clear node search"
                onclick={() => onSearchChange('')}
              >
                <Icon name="close" size={12} />
              </button>
              <div class="search-results-popover" role="listbox" aria-label="Search matches">
                {#if searchMatches.length === 0}
                  <div class="footnote" style="padding:8px;">No matching nodes or hub items.</div>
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

          <div class="nav-tabs" style="height:28px;" role="group" aria-label="Roadmap view mode">
            <button
              type="button"
              class={['nav-tab', viewMode === 'map' && 'active']}
              style="height:22px;padding:0 8px;font-size:var(--text-xs);"
              aria-pressed={viewMode === 'map'}
              onclick={() => onToggleViewMode('map')}
            >
              <Icon name="map" size={12} />
              <span>Map</span>
            </button>
            <button
              type="button"
              class={['nav-tab', viewMode === 'list' && 'active']}
              style="height:22px;padding:0 8px;font-size:var(--text-xs);"
              aria-pressed={viewMode === 'list'}
              onclick={() => onToggleViewMode('list')}
            >
              <Icon name="list" size={12} />
              <span>List</span>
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
            <span>{loading ? 'Refreshing…' : 'Refresh details'}</span>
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

      <p class="roadmap-summary">{model.summarySentence}</p>

      <div class="roadmap-header-row">
        <div style="display:flex;align-items:center;gap:14px;flex-wrap:wrap;">
          <span class="footnote" style="font-weight:600;">Filters:</span>
          <label class="checkbox-label" style="font-size:var(--text-xs);">
            <input
              type="checkbox"
              checked={filters.children}
              onchange={(e) => onFilterChange('children', (e.currentTarget as HTMLInputElement).checked)}
            />
            <span>Children <span class="num">({model.totalChildrenCount})</span></span>
          </label>
          <label class="checkbox-label" style="font-size:var(--text-xs);">
            <input
              type="checkbox"
              checked={filters.modules}
              onchange={(e) => onFilterChange('modules', (e.currentTarget as HTMLInputElement).checked)}
            />
            <span>Modules <span class="num">({model.modulesHub.count})</span></span>
          </label>
          <label class="checkbox-label" style="font-size:var(--text-xs);">
            <input
              type="checkbox"
              checked={filters.network}
              onchange={(e) => onFilterChange('network', (e.currentTarget as HTMLInputElement).checked)}
            />
            <span>Network <span class="num">({model.networkHub.count})</span></span>
          </label>
          <label class="checkbox-label" style="font-size:var(--text-xs);">
            <input
              type="checkbox"
              checked={filters.services}
              onchange={(e) => onFilterChange('services', (e.currentTarget as HTMLInputElement).checked)}
            />
            <span>Services <span class="num">({model.servicesHub.count})</span></span>
          </label>
        </div>

        <span class="footnote num">
          Updated {formatTime(model.generatedAtMs)} · File handles &amp; activity not collected in v0.1.0
        </span>
      </div>
    </div>

    <!-- Launch facts summary strip -->
    <div class="launch-strip" aria-label="Launch facts">
      <div class="launch-item">
        <span class="launch-item-label">Exe</span>
        <span class="launch-item-val mono">
          {#if model.launchFacts.imagePath.status === 'available'}
            {maskSensitive(model.launchFacts.imagePath.value, 'path')}
          {:else}
            {unavailableText(model.launchFacts.imagePath.value)}
          {/if}
        </span>
      </div>
      <div class="launch-item">
        <span class="launch-item-label">Cmd</span>
        <span class="launch-item-val mono">
          {#if model.launchFacts.commandLine.status === 'available'}
            {maskSensitive(model.launchFacts.commandLine.value, 'command')}
          {:else}
            {unavailableText(model.launchFacts.commandLine.value)}
          {/if}
        </span>
      </div>
      <div class="launch-item">
        <span class="launch-item-label">User</span>
        <span class="launch-item-val">
          {#if model.launchFacts.user.status === 'available'}
            {maskSensitive(model.launchFacts.user.value, 'user')}
          {:else}
            {unavailableText(model.launchFacts.user.value)}
          {/if}
        </span>
      </div>
      <div class="launch-item">
        <span class="launch-item-label">Sig</span>
        <span class="launch-item-val">
          {#if launchSig}
            {signatureStatusLabel(launchSig.status)}{#if launchSig.signer.status === 'available'} — {launchSig.signer.value}{/if}
          {:else}
            Not checked
          {/if}
        </span>
      </div>
    </div>

    <div class="roadmap-body">
      {#if viewMode === 'map'}
        <RoadmapCanvas
          {model}
          {resolvedTheme}
          {selectedNodeId}
          {expandedHubs}
          {filters}
          {searchMatchIds}
          {hintDismissed}
          {onSelectNode}
          {onToggleHub}
          {onRecenter}
          {onOpenWhy}
          {onDismissHint}
          {onGetEdgeWhy}
        />
      {:else}
        <RoadmapListView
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
        <RoadmapSidePanel
          {model}
          {selectedNode}
          activeTab={sidePanelTab}
          {maskSensitive}
          onTabChange={onSidePanelTab}
          onClose={onToggleSidePanel}
          {onRecenter}
          {onOpenWhy}
        />
      {/if}
    </div>
  {/if}
</section>
