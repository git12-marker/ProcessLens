import { describe, expect, it } from 'vitest';
import type { RoadmapModel, RoadmapNode } from '../types';
import { LAYOUT_CONSTANTS, layoutRoadmap, type LayoutNode } from './layout';

function makeNode(id: string, label: string, role: RoadmapNode['role']): RoadmapNode {
  return {
    id,
    kind: role === 'hub' ? 'resourceHub' : 'process',
    role,
    key: { pid: Number(id.split(':')[0]) || 100, creationTimeMs: 1000 },
    pid: Number(id.split(':')[0]) || 100,
    label,
    subtitle: `PID ${id}`,
    access: 'accessible',
    identityVerified: true,
    isAlive: true,
    exitedAtMs: null,
    state: 'reportedByWindows',
    inference: null,
    evidence: {
      source: 'test',
      observedAtMs: 1000,
      note: 'test',
      limit: 'test limit',
      technicalDetail: null
    }
  };
}

function makeModel(childCount: number, modItemCount = 15): RoadmapModel {
  const children = Array.from({ length: childCount }, (_, i) =>
    makeNode(`${200 + i}:1000`, `child-${i}.exe`, 'child')
  );
  const previewItems = Array.from({ length: Math.min(modItemCount, 14) }, (_, i) => ({
    id: `mod:${i}`,
    primary: `lib${i}.dll`,
    secondary: 'Test Corp'
  }));
  const evidence = {
    source: 'test',
    observedAtMs: 1000,
    note: 'ok',
    limit: 'limit',
    technicalDetail: null
  };

  return {
    mode: 'live',
    generatedAtMs: 1000,
    monitoringStartedAtMs: 500,
    summarySentence: 'summary',
    focus: makeNode('100:1000', 'focus.exe', 'focus'),
    launchFacts: {
      imagePath: { status: 'available', value: 'C:\\focus.exe' },
      commandLine: { status: 'available', value: 'focus.exe' },
      user: { status: 'available', value: 'alice' },
      sessionId: { status: 'available', value: 1 },
      startTimeMs: { status: 'available', value: 1000 },
      elevation: { status: 'available', value: 'standard' },
      signature: null,
      fileMetadata: { status: 'available', value: { companyName: 'Test', productName: 'Test', fileDescription: 'Test', fileVersion: '1.0' } }
    },
    ancestors: [
      makeNode('50:900', 'pwsh.exe', 'ancestor'),
      makeNode('10:800', 'explorer.exe', 'ancestor')
    ],
    ancestorEdges: [
      { id: 'e1', source: '50:900', target: '100:1000', state: 'reportedByWindows', inference: null, label: 'Reported', evidence },
      { id: 'e2', source: '10:800', target: '50:900', state: 'reportedByWindows', inference: null, label: 'Reported', evidence }
    ],
    children: children.slice(0, 8),
    childEdges: children.slice(0, 8).map((c) => ({
      id: `ec:${c.id}`,
      source: '100:1000',
      target: c.id,
      state: 'reportedByWindows' as const,
      inference: null,
      label: 'Reported child',
      evidence
    })),
    totalChildrenCount: childCount,
    overflowChildren: children.slice(8),
    modulesHub: {
      id: 'hub:modules:100:1000',
      kind: 'modules',
      label: 'Modules',
      state: 'observed',
      unavailableReason: null,
      count: modItemCount,
      checkedAtMs: 1000,
      previewItems,
      items: [],
      edgeState: 'reportedByWindows',
      evidence
    },
    networkHub: {
      id: 'hub:network:100:1000',
      kind: 'network',
      label: 'Network',
      state: 'noneObserved',
      unavailableReason: null,
      count: 0,
      checkedAtMs: 1000,
      previewItems: [],
      items: [],
      edgeState: 'reportedByWindows',
      evidence
    },
    servicesHub: {
      id: 'hub:services:100:1000',
      kind: 'services',
      label: 'Services',
      state: 'noneObserved',
      unavailableReason: null,
      count: 0,
      checkedAtMs: 1000,
      previewItems: [],
      items: [],
      edgeState: 'reportedByWindows',
      evidence
    },
    limits: [],
    canExtendAncestors: false
  };
}

function overlaps(a: LayoutNode, b: LayoutNode): boolean {
  const ax1 = a.x - a.width / 2;
  const ax2 = a.x + a.width / 2;
  const ay1 = a.y - a.height / 2;
  const ay2 = a.y + a.height / 2;
  const bx1 = b.x - b.width / 2;
  const bx2 = b.x + b.width / 2;
  const by1 = b.y - b.height / 2;
  const by2 = b.y + b.height / 2;
  return ax1 < bx2 && ax2 > bx1 && ay1 < by2 && ay2 > by1;
}

describe('layoutRoadmap', () => {
  it('is strictly deterministic across repeated runs', () => {
    const model = makeModel(5);
    const a = layoutRoadmap(model);
    const b = layoutRoadmap(model);
    expect(a.nodes).toEqual(b.nodes);
    expect(a.edges).toEqual(b.edges);
  });

  it('produces zero overlapping nodes including when a hub is expanded', () => {
    const model = makeModel(11, 15);
    const result = layoutRoadmap(model, {
      expandedHubs: new Set(['hub:modules:100:1000'])
    });
    for (let i = 0; i < result.nodes.length; i++) {
      for (let j = i + 1; j < result.nodes.length; j++) {
        expect(
          overlaps(result.nodes[i], result.nodes[j]),
          `overlap between ${result.nodes[i].id} and ${result.nodes[j].id}`
        ).toBe(false);
      }
    }
  });

  it('preserves existing child coordinates when a new child is appended', () => {
    const before = layoutRoadmap(makeModel(3));
    const after = layoutRoadmap(makeModel(4));
    for (let i = 0; i < 3; i++) {
      const id = `${200 + i}:1000`;
      const prevNode = before.nodes.find((n) => n.id === id)!;
      const nextNode = after.nodes.find((n) => n.id === id)!;
      expect(nextNode.x).toBe(prevNode.x);
      expect(nextNode.y).toBe(prevNode.y);
    }
  });

  it('enforces max 8 visible children + overflow node and max 12 expanded hub items', () => {
    const model = makeModel(12, 20);
    const result = layoutRoadmap(model, {
      expandedHubs: new Set(['hub:modules:100:1000'])
    });
    const childNodes = result.nodes.filter((n) => n.kind === 'child');
    const overflowNodes = result.nodes.filter((n) => n.kind === 'overflow');
    const itemNodes = result.nodes.filter((n) => n.kind === 'hubItem');

    expect(childNodes).toHaveLength(LAYOUT_CONSTANTS.MAX_VISIBLE_CHILDREN);
    expect(overflowNodes).toHaveLength(1);
    expect(overflowNodes[0].label).toBe('+4 more');
    expect(itemNodes).toHaveLength(LAYOUT_CONSTANTS.MAX_HUB_ITEMS);
  });

  it('places expanded hub items strictly to the right of their parent hub', () => {
    const model = makeModel(2, 6);
    const result = layoutRoadmap(model, {
      expandedHubs: new Set(['hub:modules:100:1000'])
    });
    const hub = result.nodes.find((n) => n.id === 'hub:modules:100:1000')!;
    const items = result.nodes.filter((n) => n.parentHubId === hub.id);
    expect(items.length).toBe(6);
    for (const item of items) {
      expect(item.x - item.width / 2).toBeGreaterThan(hub.x + hub.width / 2);
    }
  });

  it('computes column header coordinates aligned above origin, focus, and dependencies', () => {
    const model = makeModel(3);
    const result = layoutRoadmap(model);
    expect(result.columns.originX).not.toBeNull();
    expect(result.columns.originX!).toBeLessThan(result.columns.focusX);
    expect(result.columns.depsX).toBeGreaterThan(result.columns.focusX);
    expect(result.columns.headerY).toBeLessThan(
      Math.min(...result.nodes.map((n) => n.y - n.height / 2))
    );
  });
});
