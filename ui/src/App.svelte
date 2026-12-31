<script lang="ts">
  import { onMount } from 'svelte';
  import ExplorerView from './components/ExplorerView.svelte';
  import GlossaryDrawer from './components/GlossaryDrawer.svelte';
  import ProcessGraphView from './components/ProcessGraphView.svelte';
  import SettingsModal from './components/SettingsModal.svelte';
  import ShortcutsModal from './components/ShortcutsModal.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import TopBar from './components/TopBar.svelte';
  import WhyPanel from './components/WhyPanel.svelte';
  import { processStore } from './lib/stores/processes.svelte';
  import { roadmapStore, type NodeSearchMatch, type RelationFilters } from './lib/stores/roadmap.svelte';
  import { selectionStore } from './lib/stores/selection.svelte';
  import { settingsStore, shouldSyncRefreshInterval } from './lib/stores/settings.svelte';
  import { processKeyId, type ProcessKey, type ProcessRecord, type WhyTarget } from './lib/types';

  let activeView = $state<'explorer' | 'roadmap'>('explorer');
  let settingsOpen = $state(false);
  let glossaryOpen = $state(false);
  let shortcutsOpen = $state(false);

  let explorerRef = $state<ExplorerView | null>(null);
  let roadmapRef = $state<ProcessGraphView | null>(null);

  let displayRows = $derived(processStore.getDisplayRows());
  let selectedRecord = $derived(selectionStore.currentRecord);
  let roadmapDisplayModel = $derived(
    roadmapStore.getDisplayModel(settingsStore.value.showExitedChildren)
  );
  let roadmapSelectedNode = $derived(
    roadmapStore.selectedNodeId ? roadmapStore.getNodeById(roadmapStore.selectedNodeId) : null
  );
  let roadmapSearchMatches = $derived(roadmapStore.getSearchMatches());

  onMount(() => {
    let unsubTicks: (() => void) | null = null;

    void (async () => {
      await settingsStore.init();
      await processStore.init(
        settingsStore.value.refreshIntervalMs,
        settingsStore.value.startPaused
      );
      // Select first accessible interesting process in Explorer if nothing selected
      if (!selectionStore.selectedId && processStore.byId.size > 0) {
        const displayProcesses = processStore
          .getDisplayRows()
          .map((r) => r.process)
          .filter((p): p is ProcessRecord => p !== undefined);
        const preferred =
          displayProcesses.find((p) => p.access === 'accessible' && p.key.pid > 4) ??
          displayProcesses[0];
        if (preferred) selectionStore.select(preferred);
      }

      unsubTicks = processStore.addTickListener((tick, resynced) => {
        if (tick.diff.removed.length > 0) {
          selectionStore.handleProcessRemoved(
            tick.diff.removed.map((r) => r.id),
            tick.sampledAtMs
          );
        }
        selectionStore.syncPinnedSnapshot();
        if (roadmapStore.model) {
          if (resynced) {
            roadmapStore.reconcileWithSnapshot(processStore.byId, tick.sampledAtMs);
          } else {
            roadmapStore.applyTick(tick);
          }
        }
      });
    })();

    return () => {
      unsubTicks?.();
      processStore.destroy();
      settingsStore.destroy();
    };
  });

  function openRoadmapFor(proc: ProcessRecord) {
    selectionStore.select(proc);
    activeView = 'roadmap';
    void roadmapStore.open(proc.key, proc.name, false);
  }

  function handleSelectParent(parentKey: ProcessKey) {
    const id = processKeyId(parentKey);
    const parent =
      processStore.getProcess(id) ??
      Array.from(processStore.byId.values()).find((p) => p.key.pid === parentKey.pid);
    if (parent) {
      selectionStore.select(parent);
    }
  }

  function handleRevealMatch(match: NodeSearchMatch) {
    if (match.collapsedHubId) {
      if (match.collapsedHubId.startsWith('overflow:')) {
        roadmapStore.sidePanelTab = 'children';
        roadmapStore.sidePanelOpen = true;
      } else {
        roadmapStore.expandHub(match.collapsedHubId);
        roadmapStore.selectNode(match.collapsedHubId);
      }
    } else {
      roadmapStore.selectNode(match.id);
    }
    roadmapStore.searchQuery = '';
  }

  function handleFilterChange(key: keyof RelationFilters, value: boolean) {
    roadmapStore.filters = { ...roadmapStore.filters, [key]: value };
  }

  function handleGetEdgeWhy(edgeId: string): WhyTarget | null {
    const edge = roadmapStore.getEdgeById(edgeId);
    if (!edge) return null;
    return {
      title: edge.label || 'Relationship link',
      state: edge.state,
      inference: edge.inference,
      evidence: edge.evidence
    };
  }

  function isEditableElement(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
  }

  function handleGlobalKeyDown(e: KeyboardEvent) {
    const typing = isEditableElement(e.target);

    if (e.key === 'Escape') {
      if (e.defaultPrevented) return;
      if (roadmapStore.whyTarget) {
        e.preventDefault();
        roadmapStore.closeWhy();
      } else if (settingsOpen) {
        e.preventDefault();
        settingsOpen = false;
      } else if (glossaryOpen) {
        e.preventDefault();
        glossaryOpen = false;
      } else if (shortcutsOpen) {
        e.preventDefault();
        shortcutsOpen = false;
      } else if (activeView === 'roadmap' && roadmapStore.selectedNodeId !== null) {
        e.preventDefault();
        roadmapStore.clearSelection();
      } else if (activeView === 'roadmap') {
        e.preventDefault();
        activeView = 'explorer';
      }
      return;
    }

    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      if (activeView === 'explorer') explorerRef?.focusSearch();
      else roadmapRef?.focusSearch();
      return;
    }

    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'r') {
      e.preventDefault();
      void processStore.togglePause(settingsStore.value.refreshIntervalMs ?? 1000).then((paused) => {
        selectionStore.announce(paused ? 'Monitoring paused.' : 'Monitoring resumed.');
      });
      return;
    }

    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && selectedRecord) {
      e.preventDefault();
      openRoadmapFor(selectedRecord);
      return;
    }

    if (e.altKey && e.key === 'ArrowLeft' && activeView === 'roadmap') {
      e.preventDefault();
      void roadmapStore.goBack();
      return;
    }

    if (typing) return;

    if (e.key === '/') {
      e.preventDefault();
      if (activeView === 'explorer') explorerRef?.focusSearch();
      else roadmapRef?.focusSearch();
    } else if (e.key === '?') {
      e.preventDefault();
      shortcutsOpen = !shortcutsOpen;
    } else if ((e.key === 'w' || e.key === 'W') && activeView === 'roadmap') {
      e.preventDefault();
      roadmapStore.openWhyForSelected();
    } else if (e.key === 'Backspace' && activeView === 'roadmap') {
      if (roadmapStore.backStack.length > 0) {
        e.preventDefault();
        void roadmapStore.goBack();
      }
    }
  }
</script>

<svelte:window onkeydown={handleGlobalKeyDown} />

<div class="app-shell">
  <TopBar
    {activeView}
    roadmapLabel={roadmapStore.model?.focus.label ?? selectedRecord?.name ?? null}
    roadmapPid={roadmapStore.model?.focus.pid ?? selectedRecord?.key.pid ?? null}
    resolvedTheme={settingsStore.resolvedTheme}
    onNavigate={(view) => {
      if (view === 'roadmap' && !roadmapStore.model && selectedRecord) {
        openRoadmapFor(selectedRecord);
      } else {
        activeView = view;
      }
    }}
    onToggleTheme={() => {
      void settingsStore.update({
        theme: settingsStore.resolvedTheme === 'dark' ? 'light' : 'dark'
      });
    }}
    onOpenGlossary={() => (glossaryOpen = true)}
    onOpenShortcuts={() => (shortcutsOpen = true)}
    onOpenSettings={() => (settingsOpen = true)}
  />

  <main class="app-main">
    {#if activeView === 'explorer'}
      <ExplorerView
        bind:this={explorerRef}
        rows={displayRows}
        totalCount={processStore.count}
        {selectedRecord}
        selectedId={selectionStore.selectedId}
        detail={selectionStore.detail}
        detailLoading={selectionStore.detailLoading}
        detailError={selectionStore.detailError}
        signature={selectionStore.signature}
        signatureLoading={selectionStore.signatureLoading}
        signatureError={selectionStore.signatureError}
        exitedAtMs={selectionStore.exitedAtMs}
        searchQuery={processStore.searchQuery}
        treeMode={processStore.treeMode}
        sortColumn={processStore.sortColumn}
        sortDirection={processStore.sortDirection}
        intervalMs={processStore.intervalMs}
        paused={processStore.paused}
        loading={processStore.loading}
        error={processStore.error}
        hideSensitive={settingsStore.value.hideSensitiveValues}
        maskSensitive={(v, k) => settingsStore.maskSensitive(v, k)}
        onSearchChange={(val) => (processStore.searchQuery = val)}
        onTreeModeChange={(val) => processStore.setTreeMode(val)}
        onIntervalChange={(ms) => void processStore.setInterval(ms)}
        onTogglePause={() => {
          void processStore
            .togglePause(settingsStore.value.refreshIntervalMs ?? 1000)
            .then((paused) => selectionStore.announce(paused ? 'Monitoring paused.' : 'Monitoring resumed.'));
        }}
        onManualRefresh={() => {
          void processStore.manualRefresh();
          selectionStore.announce('Process list refreshed.');
        }}
        onSort={(col) => processStore.toggleSort(col)}
        onSelect={(proc) => selectionStore.select(proc)}
        onOpenRoadmap={openRoadmapFor}
        onToggleGroup={(id) => processStore.toggleGroup(id)}
        onToggleHideSensitive={() => void settingsStore.toggleHideSensitive()}
        onVerifySignature={() => void selectionStore.checkSignature()}
        onSelectParent={handleSelectParent}
        onOpenWhy={(target, el) => roadmapStore.openWhy(target, el)}
        onRetry={() => void processStore.loadSnapshot()}
        onRetryDetail={() => {
          if (selectionStore.selectedKey) void selectionStore.fetchDetail(selectionStore.selectedKey);
        }}
        onAnnounce={(msg) => selectionStore.announce(msg)}
      />
    {:else}
      <ProcessGraphView
        bind:this={roadmapRef}
        model={roadmapDisplayModel}
        loading={roadmapStore.loading}
        error={roadmapStore.error}
        breadcrumb={roadmapStore.breadcrumb}
        canGoBack={roadmapStore.backStack.length > 0}
        selectedNodeId={roadmapStore.selectedNodeId}
        selectedNode={roadmapSelectedNode}
        expandedHubs={roadmapStore.expandedHubs}
        filters={roadmapStore.filters}
        viewMode={roadmapStore.viewMode}
        layoutMode={roadmapStore.layoutMode}
        sidePanelOpen={roadmapStore.sidePanelOpen}
        sidePanelTab={roadmapStore.sidePanelTab}
        searchQuery={roadmapStore.searchQuery}
        searchMatches={roadmapSearchMatches}
        hintDismissed={roadmapStore.hintDismissed}
        signature={selectionStore.signature}
        signatureLoading={selectionStore.signatureLoading}
        signatureError={selectionStore.signatureError}
        hideSensitive={settingsStore.value.hideSensitiveValues}
        maskSensitive={(v, k) => settingsStore.maskSensitive(v, k)}
        onBack={() => void roadmapStore.goBack()}
        onJumpBreadcrumb={(idx) => void roadmapStore.jumpToBreadcrumb(idx)}
        onRefreshDetails={() => void roadmapStore.refreshDetails()}
        onToggleViewMode={(mode) => (roadmapStore.viewMode = mode)}
        onLayoutModeChange={(mode) => roadmapStore.setLayoutMode(mode)}
        onToggleSidePanel={() => (roadmapStore.sidePanelOpen = !roadmapStore.sidePanelOpen)}
        onSidePanelTab={(tab) => (roadmapStore.sidePanelTab = tab)}
        onSearchChange={(q) => (roadmapStore.searchQuery = q)}
        onRevealMatch={handleRevealMatch}
        onFilterChange={handleFilterChange}
        onSelectNode={(id) => roadmapStore.selectNode(id)}
        onClearSelection={() => roadmapStore.clearSelection()}
        onToggleHub={(hubId) => roadmapStore.toggleHub(hubId)}
        onRecenter={(key, label) => void roadmapStore.recenter(key, label)}
        onExtendAncestors={() => void roadmapStore.extendAncestors()}
        onOpenWhy={(target, el) => roadmapStore.openWhy(target, el)}
        onGetEdgeWhy={handleGetEdgeWhy}
        onDismissHint={() => (roadmapStore.hintDismissed = true)}
        onBackToExplorer={() => (activeView = 'explorer')}
        onVerifySignature={(key) => {
          const proc = processStore.getProcess(processKeyId(key));
          if (proc) selectionStore.select(proc);
          void selectionStore.checkSignature();
        }}
        onAnnounce={(msg) => selectionStore.announce(msg)}
      />
    {/if}
  </main>

  <StatusBar
    processCount={processStore.count}
    paused={processStore.paused}
    intervalMs={processStore.intervalMs}
    sampledAtMs={processStore.sampledAtMs}
    isElevated={processStore.capabilities.isElevated}
    hideSensitive={settingsStore.value.hideSensitiveValues}
    onToggleHideSensitive={() => void settingsStore.toggleHideSensitive()}
  />

  {#if roadmapStore.whyTarget}
    <WhyPanel
      target={roadmapStore.whyTarget}
      modal={true}
      onClose={() => roadmapStore.closeWhy()}
    />
  {/if}

  {#if settingsOpen}
    <SettingsModal
      settings={settingsStore.value}
      onSave={(patch) => {
        const prevInterval = settingsStore.value.refreshIntervalMs;
        void settingsStore.update(patch).then((saved) => {
          if (shouldSyncRefreshInterval(patch, prevInterval, saved.refreshIntervalMs)) {
            void processStore.setInterval(saved.refreshIntervalMs);
          }
        });
      }}
      onReset={() => {
        void settingsStore.reset().then((reset) => {
          void processStore.setInterval(reset.startPaused ? null : reset.refreshIntervalMs);
        });
      }}
      onClose={() => (settingsOpen = false)}
    />
  {/if}

  {#if glossaryOpen}
    <GlossaryDrawer onClose={() => (glossaryOpen = false)} />
  {/if}

  {#if shortcutsOpen}
    <ShortcutsModal onClose={() => (shortcutsOpen = false)} />
  {/if}

  <!-- Polite screen-reader announcer (never fires on every tick) -->
  <div class="sr-only" aria-live="polite" aria-atomic="true">
    {selectionStore.announcement}
  </div>
</div>
