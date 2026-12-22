<script lang="ts">
  import type { ProcessKey, ProcessRecord, QuickDetail, SignatureInfo, WhyTarget } from '../lib/types';
  import type { SortColumn, SortDirection, TableDisplayRow } from '../lib/stores/processes.svelte';
  import ExplorerDetails from './ExplorerDetails.svelte';
  import Icon from './Icon.svelte';
  import ProcessTable from './ProcessTable.svelte';

  export type QuickFilter = 'all' | 'active' | 'accessible' | 'restricted';

  interface Props {
    rows: TableDisplayRow[];
    totalCount: number;
    selectedRecord: ProcessRecord | null;
    selectedId: string | null;
    detail: QuickDetail | null;
    detailLoading: boolean;
    detailError: string | null;
    signature: SignatureInfo | null;
    signatureLoading: boolean;
    signatureError: string | null;
    exitedAtMs: number | null;
    searchQuery: string;
    treeMode: boolean;
    sortColumn: SortColumn;
    sortDirection: SortDirection;
    intervalMs: number | null;
    paused: boolean;
    loading: boolean;
    error: string | null;
    hideSensitive: boolean;
    maskSensitive: (value: string, kind: 'path' | 'command' | 'user') => string;
    onSearchChange: (val: string) => void;
    onTreeModeChange: (val: boolean) => void;
    onIntervalChange: (ms: number | null) => void;
    onTogglePause: () => void;
    onManualRefresh: () => void;
    onSort: (col: SortColumn) => void;
    onSelect: (proc: ProcessRecord) => void;
    onOpenRoadmap: (proc: ProcessRecord) => void;
    onToggleGroup: (id: string) => void;
    onToggleHideSensitive: () => void;
    onVerifySignature: () => void;
    onSelectParent: (key: ProcessKey) => void;
    onOpenWhy: (target: WhyTarget, el?: HTMLElement | null) => void;
    onRetry: () => void;
    onRetryDetail: () => void;
    onAnnounce: (msg: string) => void;
  }

  let {
    rows,
    totalCount,
    selectedRecord,
    selectedId,
    detail,
    detailLoading,
    detailError,
    signature,
    signatureLoading,
    signatureError,
    exitedAtMs,
    searchQuery,
    treeMode,
    sortColumn,
    sortDirection,
    intervalMs,
    paused,
    loading,
    error,
    hideSensitive,
    maskSensitive,
    onSearchChange,
    onTreeModeChange,
    onIntervalChange,
    onTogglePause,
    onManualRefresh,
    onSort,
    onSelect,
    onOpenRoadmap,
    onToggleGroup,
    onToggleHideSensitive,
    onVerifySignature,
    onSelectParent,
    onOpenWhy,
    onRetry,
    onRetryDetail,
    onAnnounce
  }: Props = $props();

  let searchInputEl = $state<HTMLInputElement | null>(null);
  let quickFilter = $state<QuickFilter>('all');
  let detailWidth = $state(364);
  let isResizing = $state(false);

  export function focusSearch() {
    searchInputEl?.focus();
    searchInputEl?.select();
  }

  let selectValue = $derived(paused || intervalMs === null ? 'paused' : String(intervalMs));

  // Client-side quick filter applied cleanly over the current table/tree projection
  let visibleRows = $derived.by<TableDisplayRow[]>(() => {
    if (quickFilter === 'all') return rows;
    return rows.filter((row) => {
      if (row.kind === 'group') return false;
      const p = row.process;
      if (!p) return false;
      if (quickFilter === 'active') {
        return p.cpuPercent.status === 'available' && p.cpuPercent.value >= 0.1;
      }
      if (quickFilter === 'accessible') {
        return p.access === 'accessible';
      }
      return p.access !== 'accessible';
    });
  });

  let restrictedCount = $derived(
    rows.reduce((acc, r) => acc + (r.process && r.process.access !== 'accessible' ? 1 : 0), 0)
  );

  function startResize(e: PointerEvent) {
    e.preventDefault();
    isResizing = true;
    const startX = e.clientX;
    const startW = detailWidth;
    const onMove = (ev: PointerEvent) => {
      const next = startW + (startX - ev.clientX);
      detailWidth = Math.max(300, Math.min(480, next));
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

<section class="explorer" aria-label="Process Explorer">
  <div class="toolbar">
    <div class="search-wrap toolbar-search">
      <span class="search-icon">
        <Icon name="search" size={14} />
      </span>
      <input
        bind:this={searchInputEl}
        type="text"
        class="input"
        placeholder="Search name, PID, path… (/)"
        aria-label="Search processes"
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
      {/if}
    </div>

    <div class="filter-chips" role="group" aria-label="Quick process filters">
      <button
        type="button"
        class={['filter-chip', quickFilter === 'all' && 'active']}
        aria-pressed={quickFilter === 'all'}
        onclick={() => (quickFilter = 'all')}
      >
        <span>All</span>
        <span class="num chip-count">{totalCount}</span>
      </button>
      <button
        type="button"
        class={['filter-chip', quickFilter === 'active' && 'active']}
        aria-pressed={quickFilter === 'active'}
        onclick={() => (quickFilter = 'active')}
      >
        <span>Active CPU</span>
      </button>
      <button
        type="button"
        class={['filter-chip', quickFilter === 'accessible' && 'active']}
        aria-pressed={quickFilter === 'accessible'}
        onclick={() => (quickFilter = 'accessible')}
      >
        <span>Inspectable</span>
      </button>
      <button
        type="button"
        class={['filter-chip', quickFilter === 'restricted' && 'active']}
        aria-pressed={quickFilter === 'restricted'}
        onclick={() => (quickFilter = 'restricted')}
      >
        <Icon name="lock" size={10} />
        <span>Protected</span>
        {#if restrictedCount > 0}
          <span class="num chip-count">{restrictedCount}</span>
        {/if}
      </button>
    </div>

    <div class="toolbar-controls">
      <label class="checkbox-label">
        <input
          type="checkbox"
          checked={treeMode}
          onchange={(e) => onTreeModeChange((e.currentTarget as HTMLInputElement).checked)}
        />
        <span>Tree mode</span>
      </label>

      <select
        class="select"
        aria-label="Refresh interval"
        value={selectValue}
        onchange={(e) => {
          const val = (e.currentTarget as HTMLSelectElement).value;
          onIntervalChange(val === 'paused' ? null : Number(val));
        }}
      >
        <option value="500">Refresh 0.5 s</option>
        <option value="1000">Refresh 1 s</option>
        <option value="2000">Refresh 2 s</option>
        <option value="5000">Refresh 5 s</option>
        <option value="paused">Paused</option>
      </select>

      <button
        type="button"
        class="btn"
        aria-label={paused ? 'Resume live updates' : 'Pause live updates'}
        title={paused ? 'Resume (Ctrl+R)' : 'Pause (Ctrl+R)'}
        onclick={onTogglePause}
      >
        <Icon name={paused ? 'play' : 'pause'} size={13} />
        <span>{paused ? 'Resume' : 'Pause'}</span>
      </button>

      <button
        type="button"
        class="icon-btn"
        title="Sample once now"
        aria-label="Refresh process list now"
        onclick={onManualRefresh}
      >
        <Icon name="refresh" size={15} />
      </button>
    </div>
  </div>

  <div
    class={['explorer-split', isResizing && 'is-resizing']}
    style="grid-template-columns: minmax(0, 1fr) 5px {detailWidth}px;"
  >
    <ProcessTable
      rows={visibleRows}
      {selectedId}
      treeMode={treeMode && quickFilter === 'all'}
      {sortColumn}
      {sortDirection}
      {loading}
      {error}
      {searchQuery}
      {onSort}
      {onSelect}
      {onOpenRoadmap}
      {onToggleGroup}
      {onRetry}
      onClearSearch={() => {
        onSearchChange('');
        quickFilter = 'all';
      }}
    />

    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="split-resizer"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize details panel"
      tabindex="0"
      onpointerdown={startResize}
      onkeydown={(e) => {
        if (e.key === 'ArrowLeft') detailWidth = Math.min(480, detailWidth + 16);
        else if (e.key === 'ArrowRight') detailWidth = Math.max(300, detailWidth - 16);
      }}
    ></div>

    <ExplorerDetails
      record={selectedRecord}
      {detail}
      {detailLoading}
      {detailError}
      {signature}
      {signatureLoading}
      {signatureError}
      {exitedAtMs}
      {hideSensitive}
      {maskSensitive}
      {onOpenRoadmap}
      {onToggleHideSensitive}
      {onVerifySignature}
      {onSelectParent}
      {onOpenWhy}
      {onRetryDetail}
      {onAnnounce}
    />
  </div>
</section>
