import { getRoadmap } from '../ipc';
import type { GraphLayoutMode } from '../roadmap/layout';
import {
  extractErrorMessage,
  formatTime,
  processKeyId,
  type ProcessKey,
  type ProcessRecord,
  type RoadmapEdge,
  type RoadmapModel,
  type RoadmapNode,
  type RoadmapOptions,
  type TickDiffDto,
  type WhyTarget
} from '../types';
import { processStore } from './processes.svelte';
import { selectionStore } from './selection.svelte';
import { settingsStore } from './settings.svelte';

export interface RelationFilters {
  children: boolean;
  modules: boolean;
  network: boolean;
  services: boolean;
}

export interface NodeSearchMatch {
  id: string;
  label: string;
  region: 'origin' | 'focus' | 'children' | 'modules' | 'network' | 'services';
  subtitle: string;
  collapsedHubId?: string;
}

export interface BreadcrumbEntry {
  key: ProcessKey;
  label: string;
}

export type SidePanelTab = 'selected' | 'children' | 'modules' | 'network' | 'services';

export function projectRoadmapModel(
  model: RoadmapModel | null,
  showExitedChildren: boolean
): RoadmapModel | null {
  if (!model || showExitedChildren) return model;
  const children = model.children.filter((c) => c.isAlive);
  const overflowChildren = model.overflowChildren.filter((c) => c.isAlive);
  const visibleChildIds = new Set(children.map((c) => c.id));
  const childEdges = model.childEdges.filter((e) => visibleChildIds.has(e.target));
  return {
    ...model,
    children,
    overflowChildren,
    childEdges,
    totalChildrenCount: children.length + overflowChildren.length
  };
}

export function reconcileRoadmapWithSnapshot(
  model: RoadmapModel,
  liveById: Map<string, ProcessRecord>,
  sampledAtMs: number
): RoadmapModel {
  if (model.mode === 'historical') return model;

  let changed = false;
  let mode: RoadmapModel['mode'] = model.mode;
  let focus = model.focus;

  if (!liveById.has(focus.id)) {
    mode = 'historical';
    focus = { ...focus, isAlive: false, exitedAtMs: sampledAtMs };
    changed = true;
  }

  const ancestors = model.ancestors.map((a) => {
    if (a.kind === 'process' && !liveById.has(a.id)) {
      changed = true;
      return {
        ...a,
        kind: 'missingParent' as const,
        isAlive: false,
        exitedAtMs: sampledAtMs,
        state: 'inferred' as const,
        inference: 'parentExited' as const,
        subtitle: `Exited at ${formatTime(sampledAtMs)}`,
        evidence: {
          ...a.evidence,
          observedAtMs: sampledAtMs,
          note: `Parent ${a.label} (PID ${a.pid}) exited at ${formatTime(sampledAtMs)} while monitoring.`
        }
      };
    }
    return a;
  });

  const ancestorEdges = model.ancestorEdges.map((e) => {
    const src = ancestors.find((a) => a.id === e.source);
    if (src && src.kind === 'missingParent' && e.state === 'reportedByWindows') {
      changed = true;
      return {
        ...e,
        state: 'inferred' as const,
        inference: 'parentExited' as const,
        label: 'Inferred — parent exited'
      };
    }
    return e;
  });

  const markExitedChild = (c: RoadmapNode): RoadmapNode => {
    if (c.isAlive && !liveById.has(c.id)) {
      changed = true;
      return {
        ...c,
        isAlive: false,
        exitedAtMs: sampledAtMs,
        subtitle: `Exited at ${formatTime(sampledAtMs)}`
      };
    }
    return c;
  };

  const children = model.children.map(markExitedChild);
  const overflowChildren = model.overflowChildren.map(markExitedChild);

  if (!changed) return model;
  return {
    ...model,
    mode,
    focus,
    ancestors,
    ancestorEdges,
    children,
    overflowChildren
  };
}

class RoadmapStore {
  model = $state.raw<RoadmapModel | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);

  focusKey = $state<ProcessKey | null>(null);
  backStack = $state.raw<BreadcrumbEntry[]>([]);
  breadcrumb = $state.raw<BreadcrumbEntry[]>([]);

  selectedNodeId = $state<string | null>(null);
  expandedHubs = $state.raw<Set<string>>(new Set());
  filters = $state<RelationFilters>({
    children: true,
    modules: true,
    network: true,
    services: true
  });
  viewMode = $state<'map' | 'list'>('map');
  layoutMode = $state<GraphLayoutMode>('standard');
  sidePanelOpen = $state(true);
  sidePanelTab = $state<SidePanelTab>('selected');
  searchQuery = $state('');
  hintDismissed = $state(false);
  ancestorDepthOverride = $state<number | null>(null);

  whyTarget = $state<WhyTarget | null>(null);
  private whyReturnFocus: HTMLElement | null = null;

  private loadToken = 0;

  private getOptions(): RoadmapOptions {
    const defaultDepth =
      this.ancestorDepthOverride ??
      (typeof window !== 'undefined' && window.innerWidth < 1200
        ? Math.min(3, settingsStore.value.ancestorDepth)
        : settingsStore.value.ancestorDepth);
    return {
      ancestorDepth: Math.max(1, Math.min(32, defaultDepth)),
      maxChildren: 8
    };
  }

  async open(key: ProcessKey, label: string, pushHistory = true): Promise<void> {
    const prevKey = this.focusKey;
    const prevLabel = this.model?.focus.label;

    if (pushHistory && prevKey && prevLabel && processKeyId(prevKey) !== processKeyId(key)) {
      this.backStack = [...this.backStack, { key: prevKey, label: prevLabel }];
      const existingIdx = this.breadcrumb.findIndex(
        (b) => processKeyId(b.key) === processKeyId(key)
      );
      if (existingIdx >= 0) {
        this.breadcrumb = this.breadcrumb.slice(0, existingIdx + 1);
      } else {
        this.breadcrumb = [...this.breadcrumb, { key, label }];
      }
    } else if (!pushHistory && this.breadcrumb.length === 0) {
      this.breadcrumb = [{ key, label }];
    } else if (this.backStack.length === 0) {
      this.breadcrumb = [{ key, label }];
    }

    this.focusKey = key;
    this.ancestorDepthOverride = null;
    this.expandedHubs = new Set();
    this.searchQuery = '';
    this.sidePanelTab = 'selected';
    await this.loadCurrent(false);
  }

  async recenter(key: ProcessKey, label: string): Promise<void> {
    const live = processStore.getProcess(processKeyId(key));
    if (live) {
      selectionStore.select(live);
    }
    await this.open(key, label, true);
  }

  async goBack(): Promise<boolean> {
    if (this.backStack.length === 0) return false;
    const stack = [...this.backStack];
    const prev = stack.pop()!;
    this.backStack = stack;
    if (this.breadcrumb.length > 1) {
      this.breadcrumb = this.breadcrumb.slice(0, -1);
    } else {
      this.breadcrumb = [prev];
    }
    this.focusKey = prev.key;
    this.expandedHubs = new Set();
    await this.loadCurrent(false);
    return true;
  }

  async jumpToBreadcrumb(index: number): Promise<void> {
    const target = this.breadcrumb[index];
    if (!target) return;
    this.breadcrumb = this.breadcrumb.slice(0, index + 1);
    this.backStack = this.breadcrumb.slice(0, index);
    this.focusKey = target.key;
    this.expandedHubs = new Set();
    await this.loadCurrent(false);
  }

  async refreshDetails(): Promise<void> {
    if (!this.focusKey) return;
    await this.loadCurrent(true);
    selectionStore.announce('Details refreshed.');
  }

  async extendAncestors(): Promise<void> {
    const current = this.getOptions().ancestorDepth;
    this.ancestorDepthOverride = Math.min(32, current + 3);
    await this.loadCurrent(false);
  }

  private async loadCurrent(refresh: boolean): Promise<void> {
    if (!this.focusKey) return;
    const token = ++this.loadToken;
    this.loading = true;
    this.error = null;
    try {
      const m = await getRoadmap(this.focusKey, this.getOptions(), refresh);
      if (token !== this.loadToken) return;
      this.model = m;
      this.selectedNodeId = m.focus.id;
    } catch (err) {
      if (token !== this.loadToken) return;
      this.error = extractErrorMessage(err, 'Could not load process graph.');
    } finally {
      if (token === this.loadToken) {
        this.loading = false;
      }
    }
  }

  toggleHub(hubId: string): void {
    const next = new Set(this.expandedHubs);
    if (next.has(hubId)) {
      next.delete(hubId);
    } else {
      next.add(hubId);
      if (this.model) {
        if (hubId === this.model.modulesHub.id) this.sidePanelTab = 'modules';
        else if (hubId === this.model.networkHub.id) this.sidePanelTab = 'network';
        else if (hubId === this.model.servicesHub.id) this.sidePanelTab = 'services';
        this.sidePanelOpen = true;
      }
    }
    this.expandedHubs = next;
  }

  expandHub(hubId: string): void {
    if (!this.expandedHubs.has(hubId)) {
      const next = new Set(this.expandedHubs);
      next.add(hubId);
      this.expandedHubs = next;
    }
  }

  selectNode(nodeId: string): void {
    this.selectedNodeId = nodeId;
    if (!this.model) return;
    if (nodeId === this.model.modulesHub.id) {
      this.sidePanelTab = 'modules';
    } else if (nodeId === this.model.networkHub.id) {
      this.sidePanelTab = 'network';
    } else if (nodeId === this.model.servicesHub.id) {
      this.sidePanelTab = 'services';
    } else if (nodeId === `overflow:${this.model.focus.id}`) {
      this.sidePanelTab = 'children';
    } else {
      this.sidePanelTab = 'selected';
    }
    this.sidePanelOpen = true;
  }

  clearSelection(): void {
    this.selectedNodeId = null;
  }

  setLayoutMode(mode: GraphLayoutMode): void {
    this.layoutMode = mode;
  }

  openWhy(target: WhyTarget, triggerEl?: HTMLElement | null): void {
    this.whyReturnFocus = triggerEl ?? (document.activeElement as HTMLElement | null);
    this.whyTarget = target;
  }

  openWhyForSelected(): void {
    if (!this.model) return;
    const node = this.getNodeById(this.selectedNodeId ?? this.model.focus.id);
    if (!node) return;
    this.openWhy({
      title: node.label,
      subtitle: node.subtitle,
      state: node.state,
      inference: node.inference,
      evidence: node.evidence,
      exitedAtMs: node.exitedAtMs
    });
  }

  closeWhy(): void {
    this.whyTarget = null;
    const el = this.whyReturnFocus;
    this.whyReturnFocus = null;
    if (el && typeof el.focus === 'function') {
      queueMicrotask(() => el.focus());
    }
  }

  getNodeById(id: string): RoadmapNode | null {
    const m = this.model;
    if (!m) return null;
    if (m.focus.id === id) return m.focus;
    const anc = m.ancestors.find((a) => a.id === id);
    if (anc) return anc;
    const child = m.children.find((c) => c.id === id);
    if (child) return child;
    const over = m.overflowChildren.find((c) => c.id === id);
    if (over) return over;
    for (const hub of [m.modulesHub, m.networkHub, m.servicesHub]) {
      if (hub.id === id) {
        return {
          id: hub.id,
          kind: 'resourceHub',
          role: 'hub',
          key: null,
          pid: m.focus.pid,
          label: `${hub.label} (${hub.count})`,
          subtitle:
            hub.state === 'notVisible'
              ? 'Not visible'
              : hub.state === 'noneObserved'
                ? `None observed (${formatTime(hub.checkedAtMs)})`
                : `Checked ${formatTime(hub.checkedAtMs)}`,
          access: null,
          identityVerified: true,
          isAlive: true,
          exitedAtMs: null,
          state: hub.edgeState,
          inference: null,
          evidence: hub.evidence
        };
      }
    }
    if (id === `overflow:${m.focus.id}`) {
      return {
        id,
        kind: 'childrenOverflow',
        role: 'overflow',
        key: null,
        pid: m.focus.pid,
        label: `+${m.overflowChildren.length} more children`,
        subtitle: `Total ${m.totalChildrenCount}`,
        access: null,
        identityVerified: true,
        isAlive: true,
        exitedAtMs: null,
        state: 'reportedByWindows',
        inference: null,
        evidence: {
          source: 'Snapshot PPID + creation time',
          observedAtMs: m.generatedAtMs,
          note: `${m.totalChildrenCount} children observed; showing the first ${m.children.length} on the map to keep it readable.`,
          limit: 'Full list is available in the side panel and List view.',
          technicalDetail: `visible=${m.children.length} overflow=${m.overflowChildren.length}`
        }
      };
    }
    return null;
  }

  getEdgeById(id: string): RoadmapEdge | null {
    const m = this.model;
    if (!m) return null;
    const direct =
      m.ancestorEdges.find((e) => e.id === id) ??
      m.childEdges.find((e) => e.id === id);
    if (direct) return direct;

    // Resource hub edges
    for (const hub of [m.modulesHub, m.networkHub, m.servicesHub]) {
      if (id === `edge:${m.focus.id}->${hub.id}`) {
        return {
          id,
          source: m.focus.id,
          target: hub.id,
          state: hub.state === 'notVisible' ? 'unavailable' : hub.edgeState,
          inference: null,
          label: `${hub.label} (${hub.count})`,
          evidence: hub.evidence
        };
      }
      if (id.startsWith(`edge:${hub.id}->`)) {
        return {
          id,
          source: hub.id,
          target: id.slice(`edge:${hub.id}->`.length),
          state: hub.state === 'notVisible' ? 'unavailable' : hub.edgeState,
          inference: null,
          label: hub.label,
          evidence: hub.evidence
        };
      }
    }

    // Overflow children edge
    const overflowId = `overflow:${m.focus.id}`;
    if (id === `edge:${m.focus.id}->${overflowId}`) {
      return {
        id,
        source: m.focus.id,
        target: overflowId,
        state: 'reportedByWindows',
        inference: null,
        label: `+${m.overflowChildren.length} more children`,
        evidence: {
          source: 'Snapshot PPID + creation time',
          observedAtMs: m.generatedAtMs,
          note: `${m.totalChildrenCount} children observed; showing the first ${m.children.length} on the map to keep it readable.`,
          limit: 'Full list is available in the side panel and List view.',
          technicalDetail: `visible=${m.children.length} overflow=${m.overflowChildren.length}`
        }
      };
    }

    return null;
  }

  getDisplayModel(showExitedChildren = settingsStore.value.showExitedChildren): RoadmapModel | null {
    return projectRoadmapModel(this.model, showExitedChildren);
  }

  getSearchMatches(): NodeSearchMatch[] {
    const q = this.searchQuery.trim().toLowerCase();
    const m = this.getDisplayModel();
    if (!q || !m) return [];
    const matches: NodeSearchMatch[] = [];

    const check = (
      id: string,
      label: string,
      subtitle: string,
      region: NodeSearchMatch['region'],
      collapsedHubId?: string
    ) => {
      if (label.toLowerCase().includes(q) || subtitle.toLowerCase().includes(q)) {
        matches.push({ id, label, subtitle, region, collapsedHubId });
      }
    };

    check(m.focus.id, m.focus.label, m.focus.subtitle, 'focus');
    for (const a of m.ancestors) check(a.id, a.label, a.subtitle, 'origin');
    for (const c of m.children) check(c.id, c.label, c.subtitle, 'children');
    for (const c of m.overflowChildren) check(c.id, c.label, c.subtitle, 'children', `overflow:${m.focus.id}`);

    const modExpanded = this.expandedHubs.has(m.modulesHub.id);
    for (const mod of m.modulesHub.items) {
      check(m.modulesHub.id, mod.name, mod.path, 'modules', modExpanded ? undefined : m.modulesHub.id);
    }

    const netExpanded = this.expandedHubs.has(m.networkHub.id);
    for (const net of m.networkHub.items) {
      const text = `${net.protocol} ${net.localAddr}:${net.localPort} ${net.remoteAddr ?? ''}`;
      check(m.networkHub.id, text, net.state ?? 'UDP', 'network', netExpanded ? undefined : m.networkHub.id);
    }

    const svcExpanded = this.expandedHubs.has(m.servicesHub.id);
    for (const svc of m.servicesHub.items) {
      check(m.servicesHub.id, svc.serviceName, svc.displayName, 'services', svcExpanded ? undefined : m.servicesHub.id);
    }

    return matches.slice(0, 40);
  }

  /**
   * Apply live tick changes to the currently open Roadmap model without shifting existing nodes.
   * Marks exited focus as historical, marks exited children dimmed, flips exited ancestors to ghost.
   */
  applyTick(tick: TickDiffDto): void {
    const m = this.model;
    if (!m || m.mode === 'historical') return;

    const removedSet = new Set(tick.diff.removed.map((r) => r.id));
    let changed = false;

    let mode: RoadmapModel['mode'] = m.mode;
    let focus = m.focus;
    if (removedSet.has(focus.id)) {
      mode = 'historical';
      focus = { ...focus, isAlive: false, exitedAtMs: tick.sampledAtMs };
      changed = true;
      selectionStore.announce(`${focus.label} exited at ${formatTime(tick.sampledAtMs)}.`);
    } else {
      const delta = tick.diff.metricsUpdated.find((d) => d.id === focus.id);
      if (delta) {
        const cpuText = delta.cpuPercent.status === 'available' ? `${delta.cpuPercent.value.toFixed(1)}%` : '—';
        focus = { ...focus, subtitle: `PID ${focus.pid} · ${cpuText}` };
        changed = true;
      }
    }

    const ancestors = m.ancestors.map((a) => {
      if (a.kind === 'process' && removedSet.has(a.id)) {
        changed = true;
        return {
          ...a,
          kind: 'missingParent' as const,
          isAlive: false,
          exitedAtMs: tick.sampledAtMs,
          state: 'inferred' as const,
          inference: 'parentExited' as const,
          subtitle: `Exited at ${formatTime(tick.sampledAtMs)}`,
          evidence: {
            ...a.evidence,
            observedAtMs: tick.sampledAtMs,
            note: `Parent ${a.label} (PID ${a.pid}) exited at ${formatTime(tick.sampledAtMs)} while monitoring.`
          }
        };
      }
      return a;
    });

    const ancestorEdges = m.ancestorEdges.map((e) => {
      const src = ancestors.find((a) => a.id === e.source);
      if (src && src.kind === 'missingParent' && e.state === 'reportedByWindows') {
        changed = true;
        return {
          ...e,
          state: 'inferred' as const,
          inference: 'parentExited' as const,
          label: 'Inferred — parent exited'
        };
      }
      return e;
    });

    const markExitedChild = (c: RoadmapNode): RoadmapNode => {
      if (c.isAlive && removedSet.has(c.id)) {
        changed = true;
        return {
          ...c,
          isAlive: false,
          exitedAtMs: tick.sampledAtMs,
          subtitle: `Exited at ${formatTime(tick.sampledAtMs)}`
        };
      }
      return c;
    };

    const children = m.children.map(markExitedChild);
    const overflowChildren = m.overflowChildren.map(markExitedChild);

    if (changed) {
      this.model = {
        ...m,
        mode,
        focus,
        ancestors,
        ancestorEdges,
        children,
        overflowChildren
      };
    }
  }

  reconcileWithSnapshot(liveById: Map<string, ProcessRecord>, sampledAtMs: number): void {
    const m = this.model;
    if (!m || m.mode === 'historical') return;
    const next = reconcileRoadmapWithSnapshot(m, liveById, sampledAtMs);
    if (next !== m) {
      if (m.focus.isAlive && !next.focus.isAlive) {
        selectionStore.announce(`${next.focus.label} exited at ${formatTime(sampledAtMs)}.`);
      }
      this.model = next;
    }
  }
}

export const roadmapStore = new RoadmapStore();
