<script lang="ts">
  import {
    formatBytes,
    formatCpu,
    formatStartTime,
    processKeyId,
    type ProcessRecord
  } from '../lib/types';
  import type { SortColumn, SortDirection, TableDisplayRow } from '../lib/stores/processes.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    rows: TableDisplayRow[];
    selectedId: string | null;
    treeMode: boolean;
    sortColumn: SortColumn;
    sortDirection: SortDirection;
    loading: boolean;
    error: string | null;
    searchQuery: string;
    onSort: (col: SortColumn) => void;
    onSelect: (proc: ProcessRecord) => void;
    onOpenRoadmap: (proc: ProcessRecord) => void;
    onToggleGroup: (id: string) => void;
    onRetry: () => void;
    onClearSearch: () => void;
  }

  let {
    rows,
    selectedId,
    treeMode,
    sortColumn,
    sortDirection,
    loading,
    error,
    searchQuery,
    onSort,
    onSelect,
    onOpenRoadmap,
    onToggleGroup,
    onRetry,
    onClearSearch
  }: Props = $props();

  const OVERSCAN = 8;
  let scrollEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(480);
  let rowHeight = $state(28);

  $effect(() => {
    const el = scrollEl;
    if (!el) return;
    const measure = () => {
      viewportHeight = el.clientHeight || 480;
      const cssH = parseFloat(
        getComputedStyle(document.documentElement).getPropertyValue('--row-height')
      );
      if (Number.isFinite(cssH) && cssH >= 24) rowHeight = cssH;
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    const mo = new MutationObserver(measure);
    mo.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-density']
    });
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  });

  let totalHeight = $derived(rows.length * rowHeight);
  let startIndex = $derived(Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN));
  let visibleCount = $derived(Math.ceil(viewportHeight / rowHeight) + OVERSCAN * 2);
  let endIndex = $derived(Math.min(rows.length, startIndex + visibleCount));
  let visibleSlice = $derived(
    rows.slice(startIndex, endIndex).map((row, offset) => ({
      row,
      index: startIndex + offset,
      id: row.process ? processKeyId(row.process.key) : row.id,
      cpuVal:
        row.process && row.process.cpuPercent.status === 'available'
          ? row.process.cpuPercent.value
          : null,
      memVal: row.process ? memoryBytes(row.process) : null
    }))
  );

  function ensureVisible(index: number) {
    if (!scrollEl || index < 0) return;
    const top = index * rowHeight;
    const bottom = top + rowHeight;
    if (top < scrollEl.scrollTop) {
      scrollEl.scrollTop = top;
    } else if (bottom > scrollEl.scrollTop + viewportHeight) {
      scrollEl.scrollTop = bottom - viewportHeight;
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (rows.length === 0) return;
    const currentIdx = rows.findIndex((r) => r.id === selectedId);
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      let nextIdx = currentIdx < 0 ? 0 : Math.min(rows.length - 1, currentIdx + 1);
      while (nextIdx < rows.length - 1 && rows[nextIdx].kind === 'group') nextIdx++;
      const row = rows[nextIdx];
      if (row.kind === 'process' && row.process) {
        onSelect(row.process);
        ensureVisible(nextIdx);
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      let prevIdx = currentIdx < 0 ? 0 : Math.max(0, currentIdx - 1);
      while (prevIdx > 0 && rows[prevIdx].kind === 'group') prevIdx--;
      const row = rows[prevIdx];
      if (row.kind === 'process' && row.process) {
        onSelect(row.process);
        ensureVisible(prevIdx);
      }
    } else if (e.key === 'Enter' && currentIdx >= 0) {
      const row = rows[currentIdx];
      if (row.kind === 'process' && row.process) {
        e.preventDefault();
        if (e.ctrlKey || e.metaKey) {
          onOpenRoadmap(row.process);
        } else {
          onSelect(row.process);
        }
      } else if (row.kind === 'group') {
        e.preventDefault();
        onToggleGroup(row.id);
      }
    }
  }

  const columns: { key: SortColumn; label: string; align?: 'right'; title?: string }[] = [
    { key: 'name', label: 'Name' },
    { key: 'pid', label: 'PID', align: 'right' },
    { key: 'ppid', label: 'PPID', align: 'right' },
    {
      key: 'cpu',
      label: 'CPU %',
      align: 'right',
      title: 'CPU is per total logical capacity; Task Manager’s overall CPU uses a different counter basis.'
    },
    {
      key: 'memory',
      label: 'Memory',
      align: 'right',
      title: 'Private working set (falls back to working set when unavailable).'
    },
    { key: 'startTime', label: 'Start time', align: 'right' }
  ];

  function memoryBytes(proc: ProcessRecord): number | null {
    if (proc.privateWorkingSetBytes.status === 'available') return proc.privateWorkingSetBytes.value;
    if (proc.workingSetBytes.status === 'available') return proc.workingSetBytes.value;
    return null;
  }
</script>

<div class="table-shell">
  {#if treeMode}
    <div class="table-note">
      <span>Tree mode — parent links verified using creation times in the same snapshot.</span>
      <span>Sorted inside each group</span>
    </div>
  {/if}

  <div class="table-header" role="row">
    {#each columns as col}
      <div
        role="columnheader"
        aria-sort={sortColumn === col.key ? (sortDirection === 'asc' ? 'ascending' : 'descending') : 'none'}
        style="height:100%;display:flex;min-width:0;"
      >
        <button
          type="button"
          class={['th-btn', sortColumn === col.key && 'active', col.align === 'right' && 'align-right']}
          style="width:100%;"
          title={col.title}
          onclick={() => onSort(col.key)}
        >
          <span>{col.label}</span>
          {#if sortColumn === col.key}
            <Icon name={sortDirection === 'asc' ? 'arrow-up' : 'arrow-down'} size={11} />
          {/if}
        </button>
      </div>
    {/each}
  </div>

  {#if loading && rows.length === 0}
    <div style="flex:1;overflow:hidden;">
      {#each Array(12) as _, i}
        <div class="skeleton-row">
          <div class="skeleton-bar" style="width:{120 + ((i * 29) % 110)}px;"></div>
          <div class="skeleton-bar" style="width:42px;margin-left:auto;"></div>
          <div class="skeleton-bar" style="width:42px;"></div>
          <div class="skeleton-bar" style="width:52px;"></div>
          <div class="skeleton-bar" style="width:64px;"></div>
          <div class="skeleton-bar" style="width:48px;"></div>
        </div>
      {/each}
    </div>
  {:else if error && rows.length === 0}
    <div class="state-card" style="flex:1;">
      <Icon name="alert" size={24} />
      <h3>ProcessLens could not read the process list.</h3>
      <p>{error}</p>
      <button type="button" class="btn btn-primary" onclick={onRetry}>
        <Icon name="refresh" size={14} />
        <span>Try again</span>
      </button>
    </div>
  {:else if rows.length === 0}
    <div class="state-card" style="flex:1;">
      <Icon name="search" size={24} />
      <h3>No processes match.</h3>
      {#if searchQuery.trim()}
        <p>Nothing matched “{searchQuery.trim()}”.</p>
        <button type="button" class="btn" onclick={onClearSearch}>Clear search</button>
      {/if}
    </div>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={scrollEl}
      class="table-scroll"
      role="grid"
      aria-label="Running processes"
      aria-rowcount={rows.length}
      tabindex="0"
      onscroll={(e) => {
        scrollTop = (e.currentTarget as HTMLDivElement).scrollTop;
      }}
      onkeydown={handleKeyDown}
    >
      <div class="table-spacer" style="height:{totalHeight}px;">
        {#each visibleSlice as item (item.row.id)}
          {#if item.row.kind === 'group'}
            <div
              class="table-row group-row"
              role="row"
              aria-rowindex={item.index + 1}
              style="transform: translateY({item.index * rowHeight}px);"
              onclick={() => onToggleGroup(item.row.id)}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onToggleGroup(item.row.id);
                }
              }}
              tabindex="-1"
            >
              <div class="td" style="grid-column: 1 / -1;">
                <button
                  type="button"
                  class="tree-toggle"
                  aria-label={item.row.expanded ? 'Collapse group' : 'Expand group'}
                  onclick={(e) => {
                    e.stopPropagation();
                    onToggleGroup(item.row.id);
                  }}
                >
                  <Icon name={item.row.expanded ? 'chevron-down' : 'chevron-right'} size={13} />
                </button>
                <Icon name="help" size={13} />
                <span>{item.row.groupLabel}</span>
                <span class="pill num" style="height:18px;font-size:10.5px;">{item.row.groupCount}</span>
              </div>
            </div>
          {:else if item.row.process}
            <div
              class={[
                'table-row',
                item.id === selectedId && 'selected',
                item.row.process.access === 'accessDenied' && 'access-denied'
              ]}
              role="row"
              aria-rowindex={item.index + 1}
              aria-selected={item.id === selectedId}
              style="transform: translateY({item.index * rowHeight}px);"
              onclick={() => onSelect(item.row.process!)}
              ondblclick={() => onOpenRoadmap(item.row.process!)}
              onkeydown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  onOpenRoadmap(item.row.process!);
                }
              }}
              tabindex="-1"
            >
              <div class="td td-name" style="padding-left: {10 + item.row.depth * 18}px;">
                {#if treeMode && item.row.depth > 0}
                  {#each Array(item.row.depth) as _, lvl}
                    <span
                      class="tree-guide"
                      style="left:{15 + lvl * 18}px;"
                      aria-hidden="true"
                    ></span>
                  {/each}
                {/if}
                {#if treeMode}
                  {#if item.row.hasChildren}
                    <button
                      type="button"
                      class="tree-toggle"
                      aria-label={item.row.expanded ? `Collapse ${item.row.process.name}` : `Expand ${item.row.process.name}`}
                      onclick={(e) => {
                        e.stopPropagation();
                        onToggleGroup(item.row.id);
                      }}
                    >
                      <Icon name={item.row.expanded ? 'chevron-down' : 'chevron-right'} size={13} />
                    </button>
                  {:else}
                    <span class="tree-spacer" aria-hidden="true"></span>
                  {/if}
                {/if}
                <span class="cell-name-text" title={item.row.process.imagePath.status === 'available' ? item.row.process.imagePath.value : item.row.process.name}>
                  {item.row.process.name}
                </span>
                {#if item.row.process.access === 'accessDenied'}
                  <span class="lock-tag" title="Limited visibility — access denied or protected process">
                    <Icon name="lock" size={12} />
                  </span>
                {/if}
              </div>

              <div class="td align-right num cell-muted">{item.row.process.key.pid}</div>
              <div class="td align-right num cell-muted">{item.row.process.ppid}</div>

              <div class="td td-cpu num" title="CPU is per total logical capacity">
                {#if item.cpuVal != null && item.cpuVal > 0.05}
                  <div
                    class={['cpu-bar', item.cpuVal >= 20 && 'high']}
                    style="width:100%;transform:scaleX({Math.min(1, item.cpuVal / 100)});"
                  ></div>
                {/if}
                <span class="td-cpu-text">{formatCpu(item.cpuVal)}</span>
              </div>

              <div class="td align-right num" title={item.row.process.privateWorkingSetBytes.status === 'available' ? 'Private working set' : 'Working set'}>
                {formatBytes(item.memVal)}
              </div>

              <div class="td align-right num cell-muted">
                {formatStartTime(item.row.process.key.creationTimeMs)}
              </div>
            </div>
          {/if}
        {/each}
      </div>
    </div>
  {/if}
</div>
