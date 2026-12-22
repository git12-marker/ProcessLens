<script lang="ts">
  import type { ProcessKey, ProcessRecord, QuickDetail, SignatureInfo, WhyTarget } from '../lib/types';
  import type { SortColumn, SortDirection, TableDisplayRow } from '../lib/stores/processes.svelte';
  import ExplorerDetails from './ExplorerDetails.svelte';
  import Icon from './Icon.svelte';
  import ProcessTable from './ProcessTable.svelte';

  interface Props {
    rows: TableDisplayRow[];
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

  export function focusSearch() {
    searchInputEl?.focus();
    searchInputEl?.select();
  }

  let selectValue = $derived(paused || intervalMs === null ? 'paused' : String(intervalMs));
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

  <div class="explorer-split">
    <ProcessTable
      {rows}
      {selectedId}
      {treeMode}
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
      onClearSearch={() => onSearchChange('')}
    />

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
