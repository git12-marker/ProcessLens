import { getSnapshot, setRefreshInterval, subscribeTicks, triggerManualSample } from '../ipc';
import {
  processKeyId,
  type Capabilities,
  type ProcessRecord,
  type SnapshotDiff,
  type SnapshotDto,
  type TickDiffDto
} from '../types';

export type SortColumn = 'name' | 'pid' | 'ppid' | 'cpu' | 'memory' | 'startTime';
export type SortDirection = 'asc' | 'desc';

export interface DiffApplyResult {
  topologyChanged: boolean;
  metricsChanged: boolean;
  removedIds: string[];
  addedIds: string[];
}

/**
 * Pure helper that applies a SnapshotDiff into an existing Map<string, ProcessRecord>
 * keyed by `processKeyId(row.key)`. Returns flags so the store can bump
 * `topologyVersion` and `metricsVersion` independently.
 */
export function applyDiffToMap(
  map: Map<string, ProcessRecord>,
  diff: SnapshotDiff
): DiffApplyResult {
  let topologyChanged = false;
  let metricsChanged = false;
  const removedIds: string[] = [];
  const addedIds: string[] = [];

  for (const rem of diff.removed) {
    if (map.delete(rem.id)) {
      removedIds.push(rem.id);
      topologyChanged = true;
    }
  }

  for (const rec of diff.added) {
    const id = processKeyId(rec.key);
    map.set(id, rec);
    addedIds.push(id);
    topologyChanged = true;
  }

  for (const rec of diff.topologyChanged) {
    const id = processKeyId(rec.key);
    map.set(id, rec);
    topologyChanged = true;
  }

  for (const delta of diff.metricsUpdated) {
    const existing = map.get(delta.id);
    if (!existing) continue;
    map.set(delta.id, {
      ...existing,
      cpuPercent: delta.cpuPercent,
      privateWorkingSetBytes: delta.privateWorkingSetBytes,
      workingSetBytes: delta.workingSetBytes,
      threadCount: delta.threadCount
    });
    metricsChanged = true;
  }

  return { topologyChanged, metricsChanged, removedIds, addedIds };
}

export function isSeqGap(prevSeq: number, nextSeq: number): boolean {
  return prevSeq > 0 && nextSeq !== prevSeq + 1;
}

export interface TableDisplayRow {
  kind: 'process' | 'group';
  id: string;
  depth: number;
  hasChildren: boolean;
  expanded: boolean;
  process?: ProcessRecord;
  groupLabel?: string;
  groupCount?: number;
}

export const ORPHAN_GROUP_ID = '__group:orphans__';

class ProcessStore {
  byId = $state.raw<Map<string, ProcessRecord>>(new Map());
  topologyVersion = $state(0);
  metricsVersion = $state(0);
  seq = $state(0);
  sampledAtMs = $state<number | null>(null);
  monitoringStartedAtMs = $state<number | null>(null);
  intervalMs = $state<number | null>(1000);
  paused = $state(false);
  capabilities = $state<Capabilities>({
    platform: 'windows',
    isElevated: false,
    class60Enabled: true,
    signatureCacheOnly: true
  });
  loading = $state(true);
  error = $state<string | null>(null);

  searchQuery = $state('');
  treeMode = $state(false);
  sortColumn = $state<SortColumn>('cpu');
  sortDirection = $state<SortDirection>('desc');
  collapsedGroups = $state.raw<Set<string>>(new Set());

  private unsubscribe: (() => void) | null = null;
  private onTickListeners = new Set<(tick: TickDiffDto, resynced: boolean) => void>();
  private resyncing = false;

  addTickListener(fn: (tick: TickDiffDto, resynced: boolean) => void): () => void {
    this.onTickListeners.add(fn);
    return () => this.onTickListeners.delete(fn);
  }

  async init(initialIntervalMs: number | null = 1000, startPaused = false): Promise<void> {
    this.intervalMs = startPaused ? null : initialIntervalMs;
    this.paused = startPaused || initialIntervalMs === null;
    await this.loadSnapshot();
    await this.restartSubscription();
  }

  destroy(): void {
    if (this.unsubscribe) {
      this.unsubscribe();
      this.unsubscribe = null;
    }
  }

  async loadSnapshot(): Promise<void> {
    this.loading = this.byId.size === 0;
    this.error = null;
    try {
      const snap = await getSnapshot();
      this.replaceSnapshot(snap);
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'ProcessLens could not read the process list.';
    } finally {
      this.loading = false;
    }
  }

  private replaceSnapshot(snap: SnapshotDto): void {
    const next = new Map<string, ProcessRecord>();
    for (const row of snap.rows) {
      next.set(processKeyId(row.key), row);
    }
    this.byId = next;
    this.seq = snap.seq;
    this.sampledAtMs = snap.sampledAtMs;
    this.monitoringStartedAtMs = snap.monitoringStartedAtMs;
    this.capabilities = snap.capabilities;
    if (snap.lastError) {
      this.error = snap.lastError;
    }
    this.topologyVersion += 1;
    this.metricsVersion += 1;
  }

  private async restartSubscription(): Promise<void> {
    if (this.unsubscribe) {
      this.unsubscribe();
      this.unsubscribe = null;
    }
    if (this.paused || this.intervalMs === null) return;
    try {
      this.unsubscribe = await subscribeTicks((tick) => this.handleTick(tick), this.intervalMs);
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Live updates could not start.';
    }
  }

  private async handleTick(tick: TickDiffDto): Promise<void> {
    if (this.paused) return;
    if (isSeqGap(this.seq, tick.seq)) {
      if (this.resyncing) return;
      this.resyncing = true;
      try {
        const snap = await getSnapshot();
        this.replaceSnapshot(snap);
        for (const fn of this.onTickListeners) fn(tick, true);
      } finally {
        this.resyncing = false;
      }
      return;
    }

    const next = new Map(this.byId);
    const res = applyDiffToMap(next, tick.diff);
    this.byId = next;
    this.seq = tick.seq;
    this.sampledAtMs = tick.sampledAtMs;
    if (res.topologyChanged) this.topologyVersion += 1;
    if (res.metricsChanged) this.metricsVersion += 1;
    for (const fn of this.onTickListeners) fn(tick, false);
  }

  async setInterval(intervalMs: number | null): Promise<void> {
    this.intervalMs = intervalMs;
    this.paused = intervalMs === null;
    try {
      await setRefreshInterval(intervalMs);
    } catch {
      // Keep UI responsive in preview
    }
    await this.restartSubscription();
  }

  async togglePause(resumeIntervalMs = 1000): Promise<boolean> {
    if (this.paused) {
      await this.setInterval(resumeIntervalMs);
    } else {
      await this.setInterval(null);
    }
    return this.paused;
  }

  async manualRefresh(): Promise<void> {
    try {
      const snap = await triggerManualSample();
      this.replaceSnapshot(snap);
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Could not refresh the process list.';
    }
  }

  toggleSort(col: SortColumn): void {
    if (this.sortColumn === col) {
      this.sortDirection = this.sortDirection === 'asc' ? 'desc' : 'asc';
    } else {
      this.sortColumn = col;
      this.sortDirection = col === 'name' || col === 'pid' || col === 'ppid' ? 'asc' : 'desc';
    }
  }

  toggleGroup(id: string): void {
    const next = new Set(this.collapsedGroups);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    this.collapsedGroups = next;
  }

  setTreeMode(enabled: boolean): void {
    this.treeMode = enabled;
    if (enabled && this.sortColumn === 'cpu') {
      this.sortColumn = 'startTime';
      this.sortDirection = 'asc';
    }
  }

  getProcess(id: string): ProcessRecord | undefined {
    return this.byId.get(id);
  }

  get count(): number {
    return this.byId.size;
  }

  private compareRecords(a: ProcessRecord, b: ProcessRecord): number {
    const dir = this.sortDirection === 'asc' ? 1 : -1;
    let cmp = 0;
    switch (this.sortColumn) {
      case 'name':
        cmp = a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
        break;
      case 'pid':
        cmp = a.key.pid - b.key.pid;
        break;
      case 'ppid':
        cmp = a.ppid - b.ppid;
        break;
      case 'cpu': {
        const av = a.cpuPercent.status === 'available' ? a.cpuPercent.value : -1;
        const bv = b.cpuPercent.status === 'available' ? b.cpuPercent.value : -1;
        cmp = av - bv;
        break;
      }
      case 'memory': {
        const av = a.privateWorkingSetBytes.status === 'available'
          ? a.privateWorkingSetBytes.value
          : a.workingSetBytes.status === 'available'
            ? a.workingSetBytes.value
            : -1;
        const bv = b.privateWorkingSetBytes.status === 'available'
          ? b.privateWorkingSetBytes.value
          : b.workingSetBytes.status === 'available'
            ? b.workingSetBytes.value
            : -1;
        cmp = av - bv;
        break;
      }
      case 'startTime': {
        const av = a.key.creationTimeMs ?? Number.MAX_SAFE_INTEGER;
        const bv = b.key.creationTimeMs ?? Number.MAX_SAFE_INTEGER;
        cmp = av - bv;
        break;
      }
    }
    if (cmp !== 0) return cmp * dir;
    return a.key.pid - b.key.pid;
  }

  getFilteredRows(): ProcessRecord[] {
    const q = this.searchQuery.trim().toLowerCase();
    const list: ProcessRecord[] = [];
    for (const r of this.byId.values()) {
      if (!q) {
        list.push(r);
        continue;
      }
      const pathText = r.imagePath.status === 'available' ? r.imagePath.value.toLowerCase() : '';
      if (
        r.name.toLowerCase().includes(q) ||
        String(r.key.pid).includes(q) ||
        String(r.ppid).includes(q) ||
        pathText.includes(q)
      ) {
        list.push(r);
      }
    }
    return list;
  }

  getDisplayRows(): TableDisplayRow[] {
    // Subscribe to both versions so Svelte tracks incremental updates cleanly
    void this.topologyVersion;
    void this.metricsVersion;

    const filtered = this.getFilteredRows();
    if (!this.treeMode) {
      return [...filtered]
        .sort((a, b) => this.compareRecords(a, b))
        .map((process) => ({
          kind: 'process' as const,
          id: processKeyId(process.key),
          depth: 0,
          hasChildren: false,
          expanded: false,
          process
        }));
    }

    // Build PID lookup for current snapshot (valid parent requires parentStart <= childStart + 1000)
    const byPid = new Map<number, ProcessRecord>();
    for (const r of this.byId.values()) {
      byPid.set(r.key.pid, r);
    }

    const filteredIds = new Set(filtered.map((r) => processKeyId(r.key)));
    const childrenMap = new Map<string, ProcessRecord[]>();
    const roots: ProcessRecord[] = [];
    const orphans: ProcessRecord[] = [];

    const hasSearch = this.searchQuery.trim().length > 0;
    const pool = hasSearch ? filtered : Array.from(this.byId.values());

    for (const r of pool) {
      if (r.ppid === 0) {
        roots.push(r);
        continue;
      }
      const parent = byPid.get(r.ppid);
      if (!parent || parent.key.pid === r.key.pid) {
        orphans.push(r);
        continue;
      }
      const pStart = parent.key.creationTimeMs;
      const cStart = r.key.creationTimeMs;
      if (pStart != null && cStart != null && pStart > cStart + 1000) {
        // PID reused — do not attach under newer process
        orphans.push(r);
        continue;
      }
      const parentId = processKeyId(parent.key);
      if (hasSearch && !filteredIds.has(parentId)) {
        roots.push(r);
        continue;
      }
      let arr = childrenMap.get(parentId);
      if (!arr) {
        arr = [];
        childrenMap.set(parentId, arr);
      }
      arr.push(r);
    }

    const result: TableDisplayRow[] = [];
    const visited = new Set<string>();

    const visit = (proc: ProcessRecord, depth: number) => {
      const id = processKeyId(proc.key);
      if (visited.has(id)) return;
      visited.add(id);
      const kids = childrenMap.get(id);
      const hasChildren = Boolean(kids && kids.length > 0);
      const expanded = !this.collapsedGroups.has(id);
      result.push({
        kind: 'process',
        id,
        depth,
        hasChildren,
        expanded,
        process: proc
      });
      if (hasChildren && expanded && kids) {
        kids.sort((a, b) => this.compareRecords(a, b));
        for (const k of kids) visit(k, Math.min(depth + 1, 10));
      }
    };

    roots.sort((a, b) => this.compareRecords(a, b));
    for (const r of roots) visit(r, 0);

    if (orphans.length > 0) {
      const orphanExpanded = !this.collapsedGroups.has(ORPHAN_GROUP_ID);
      result.push({
        kind: 'group',
        id: ORPHAN_GROUP_ID,
        depth: 0,
        hasChildren: true,
        expanded: orphanExpanded,
        groupLabel: 'Parent exited or unknown',
        groupCount: orphans.length
      });
      if (orphanExpanded) {
        orphans.sort((a, b) => this.compareRecords(a, b));
        for (const o of orphans) visit(o, 1);
      }
    }

    return result;
  }
}

export const processStore = new ProcessStore();
