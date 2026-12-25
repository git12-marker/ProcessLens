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

function expectNoOverlaps(nodes: LayoutNode[], context = ''): void {
  for (let i = 0; i < nodes.length; i++) {
    for (let j = i + 1; j < nodes.length; j++) {
      expect(
        overlaps(nodes[i], nodes[j]),
        `${context} overlap between ${nodes[i].id} and ${nodes[j].id}`
      ).toBe(false);
    }
  }
}

type HubKey = 'modulesHub' | 'networkHub' | 'servicesHub';

function withHubItems(model: RoadmapModel, hubKey: HubKey, count: number): RoadmapModel {
  const previewItems = Array.from({ length: Math.min(count, 14) }, (_, i) => ({
    id: `${hubKey}:item:${i}`,
    primary: `${hubKey}-${i}.dll`,
    secondary: 'Test Corp'
  }));
  const patch = {
    state: count > 0 ? ('observed' as const) : ('noneObserved' as const),
    count,
    previewItems,
    items: []
  };
  if (hubKey === 'modulesHub') {
    return { ...model, modulesHub: { ...model.modulesHub, ...patch } };
  }
  if (hubKey === 'networkHub') {
    return { ...model, networkHub: { ...model.networkHub, ...patch } };
  }
  return { ...model, servicesHub: { ...model.servicesHub, ...patch } };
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

  it('places crescent hub items on a right-bulging arc with the middle farthest right', () => {
    const model = withHubItems(makeModel(3), 'modulesHub', 7);
    const hubId = model.modulesHub.id;
    const expandedHubs = new Set([hubId]);
    const standard = layoutRoadmap(model, { expandedHubs });
    const crescent = layoutRoadmap(model, { expandedHubs, layoutMode: 'crescent' });
    const hub = crescent.nodes.find((n) => n.id === hubId)!;
    const baseX = LAYOUT_CONSTANTS.DEPS_X + LAYOUT_CONSTANTS.CRESCENT_BASE_X;
    const tipX = baseX + LAYOUT_CONSTANTS.CRESCENT_DEPTH_X;

    expect(hub.x).toBe(LAYOUT_CONSTANTS.DEPS_X);
    expect(hub.isExpanded).toBe(true);
    expect(hub.y).toBe(standard.nodes.find((n) => n.id === hubId)!.y);

    const items = crescent.nodes
      .filter((n) => n.parentHubId === hubId)
      .sort((a, b) => a.y - b.y);
    expect(items).toHaveLength(7);

    // Endpoints curve back toward the hub; the middle card reaches farthest right.
    expect(items[0].x).toBe(baseX);
    expect(items[6].x).toBe(baseX);
    expect(items[3].x).toBe(tipX);
    expect(items[1].x).toBe(items[5].x);
    expect(items[2].x).toBe(items[4].x);
    expect(items[0].x).toBeLessThan(items[1].x);
    expect(items[1].x).toBeLessThan(items[2].x);
    expect(items[2].x).toBeLessThan(items[3].x);
    expect(items[4].x).toBeGreaterThan(items[5].x);
    expect(items[5].x).toBeGreaterThan(items[6].x);

    const stepY = LAYOUT_CONSTANTS.CRESCENT_ITEM_STEP_Y;
    expect(items[0].y).toBeCloseTo(hub.y - 3 * stepY);
    expect(items[3].y).toBeCloseTo(hub.y);
    expect(items[6].y).toBeCloseTo(hub.y + 3 * stepY);

    // Every item remains strictly to the right of the hub card.
    for (const item of items) {
      expect(item.x - item.width / 2).toBeGreaterThan(hub.x + hub.width / 2);
    }
    expectNoOverlaps(crescent.nodes, 'crescent arc');

    // Left-to-right structure of focus, ancestors, children, and hubs is preserved.
    const sharedIds = [
      model.focus.id,
      ...model.ancestors.map((a) => a.id),
      ...model.children.map((c) => c.id),
      model.networkHub.id,
      model.servicesHub.id
    ];
    for (const id of sharedIds) {
      const a = standard.nodes.find((n) => n.id === id)!;
      const b = crescent.nodes.find((n) => n.id === id)!;
      expect(b.x).toBe(a.x);
    }
    for (const ancestor of model.ancestors) {
      const a = standard.nodes.find((n) => n.id === ancestor.id)!;
      const b = crescent.nodes.find((n) => n.id === ancestor.id)!;
      expect(b.y).toBe(a.y);
    }
  });

  it('handles varying crescent item counts up to the existing preview limit', () => {
    const baseX = LAYOUT_CONSTANTS.DEPS_X + LAYOUT_CONSTANTS.CRESCENT_BASE_X;
    const tipX = baseX + LAYOUT_CONSTANTS.CRESCENT_DEPTH_X;

    for (const count of [1, 2, 3, 4, 6, 9, 12, 15]) {
      const model = withHubItems(makeModel(2), 'modulesHub', count);
      const hubId = model.modulesHub.id;
      const result = layoutRoadmap(model, {
        expandedHubs: new Set([hubId]),
        layoutMode: 'crescent'
      });
      const hub = result.nodes.find((n) => n.id === hubId)!;
      const items = result.nodes
        .filter((n) => n.parentHubId === hubId)
        .sort((a, b) => a.y - b.y);
      const expectedCount = Math.min(count, LAYOUT_CONSTANTS.MAX_HUB_ITEMS);

      expect(items).toHaveLength(expectedCount);
      expect(Math.max(...items.map((item) => item.x))).toBeLessThanOrEqual(tipX);

      if (expectedCount === 1) {
        expect(items[0].x).toBe(tipX);
        expect(items[0].y).toBeCloseTo(hub.y);
      } else {
        expect(items[0].x).toBe(baseX);
        expect(items[expectedCount - 1].x).toBe(baseX);
      }

      if (expectedCount >= 3) {
        const maxX = Math.max(...items.map((item) => item.x));
        expect(maxX).toBeGreaterThan(baseX);
        const farthest = items.filter((item) => item.x === maxX);
        expect(farthest).toHaveLength(expectedCount % 2 === 0 ? 2 : 1);
        if (expectedCount % 2 === 1) {
          expect(items[(expectedCount - 1) / 2].x).toBe(tipX);
        } else {
          expect(items[expectedCount / 2 - 1].x).toBe(items[expectedCount / 2].x);
        }
      }

      for (const item of items) {
        expect(item.x - item.width / 2).toBeGreaterThan(hub.x + hub.width / 2);
      }
      expectNoOverlaps(result.nodes, `crescent count ${count}`);
    }
  });

  it('lays out multiple expanded hubs without overlap in both layouts', () => {
    let model = withHubItems(makeModel(6), 'modulesHub', 7);
    model = withHubItems(model, 'networkHub', 5);
    model = withHubItems(model, 'servicesHub', 9);
    const expandedHubs = new Set([
      model.modulesHub.id,
      model.networkHub.id,
      model.servicesHub.id
    ]);

    for (const layoutMode of ['standard', 'crescent'] as const) {
      const result = layoutRoadmap(model, { expandedHubs, layoutMode });
      const hubs = result.nodes.filter((n) => n.kind === 'hub');
      const hubIds = [model.modulesHub.id, model.networkHub.id, model.servicesHub.id];

      expect(hubs.map((h) => h.id)).toEqual(hubIds);
      expect(hubs.every((h) => h.isExpanded)).toBe(true);
      expect(hubs[0].y).toBeLessThan(hubs[1].y);
      expect(hubs[1].y).toBeLessThan(hubs[2].y);
      for (const hub of hubs) {
        expect(hub.x).toBe(LAYOUT_CONSTANTS.DEPS_X);
      }

      expect(result.nodes.filter((n) => n.parentHubId === hubIds[0])).toHaveLength(7);
      expect(result.nodes.filter((n) => n.parentHubId === hubIds[1])).toHaveLength(5);
      expect(result.nodes.filter((n) => n.parentHubId === hubIds[2])).toHaveLength(9);
      expectNoOverlaps(result.nodes, `${layoutMode} multiple expanded hubs`);
    }
  });

  it('prevents overlap for every hub count combination in both layouts', () => {
    for (const layoutMode of ['standard', 'crescent'] as const) {
      for (const modulesCount of [1, 4, 12]) {
        for (const networkCount of [1, 4, 12]) {
          for (const servicesCount of [1, 4, 12]) {
            let model = withHubItems(makeModel(9), 'modulesHub', modulesCount);
            model = withHubItems(model, 'networkHub', networkCount);
            model = withHubItems(model, 'servicesHub', servicesCount);
            const result = layoutRoadmap(model, {
              expandedHubs: new Set([
                model.modulesHub.id,
                model.networkHub.id,
                model.servicesHub.id
              ]),
              layoutMode
            });
            expectNoOverlaps(
              result.nodes,
              `${layoutMode} counts ${modulesCount}/${networkCount}/${servicesCount}`
            );
          }
        }
      }
    }
  });

  it('switches between Standard and Crescent deterministically while preserving shared structure', () => {
    let model = withHubItems(makeModel(4), 'modulesHub', 5);
    model = withHubItems(model, 'networkHub', 4);
    const expandedHubs = new Set([model.modulesHub.id, model.networkHub.id]);

    const standardDefault = layoutRoadmap(model, { expandedHubs });
    const standard = layoutRoadmap(model, { expandedHubs, layoutMode: 'standard' });
    const crescent = layoutRoadmap(model, { expandedHubs, layoutMode: 'crescent' });
    const standardAgain = layoutRoadmap(model, { expandedHubs, layoutMode: 'standard' });

    expect(standardDefault).toEqual(standard);
    expect(standardAgain).toEqual(standard);
    expect(crescent.nodes.map((n) => n.id)).toEqual(standard.nodes.map((n) => n.id));
    expect(crescent.edges).toEqual(standard.edges);

    for (const id of [
      model.focus.id,
      ...model.ancestors.map((a) => a.id),
      ...model.children.map((c) => c.id)
    ]) {
      const a = standard.nodes.find((n) => n.id === id)!;
      const b = crescent.nodes.find((n) => n.id === id)!;
      expect(b.x).toBe(a.x);
      expect(b.y).toBe(a.y);
    }
    for (const hubId of [model.modulesHub.id, model.networkHub.id, model.servicesHub.id]) {
      expect(crescent.nodes.find((n) => n.id === hubId)!.x).toBe(
        LAYOUT_CONSTANTS.DEPS_X
      );
    }

    const standardItems = standard.nodes.filter((n) => n.kind === 'hubItem');
    const crescentItems = crescent.nodes.filter((n) => n.kind === 'hubItem');
    expect(standardItems).toHaveLength(9);
    expect(crescentItems).toHaveLength(9);
    expect(new Set(crescentItems.map((n) => n.x)).size).toBeGreaterThan(
      new Set(standardItems.map((n) => n.x)).size
    );
  });

  it('repositions branches on expand/collapse and during live item updates in both layouts', () => {
    for (const layoutMode of ['standard', 'crescent'] as const) {
      let model = withHubItems(makeModel(5), 'modulesHub', 3);
      model = withHubItems(model, 'networkHub', 4);
      model = withHubItems(model, 'servicesHub', 2);
      const modulesId = model.modulesHub.id;
      const networkId = model.networkHub.id;
      const servicesId = model.servicesHub.id;
      const hubY = (result: ReturnType<typeof layoutRoadmap>, id: string) =>
        result.nodes.find((n) => n.id === id)!.y;

      const baseline = layoutRoadmap(model, { layoutMode });
      const baseModulesY = hubY(baseline, modulesId);
      const baseNetworkY = hubY(baseline, networkId);
      const baseServicesY = hubY(baseline, servicesId);

      // Expanding the first hub keeps it anchored and pushes later branches down.
      const modulesExpanded = layoutRoadmap(model, {
        expandedHubs: new Set([modulesId]),
        layoutMode
      });
      expect(hubY(modulesExpanded, modulesId)).toBe(baseModulesY);
      expect(hubY(modulesExpanded, networkId)).toBeGreaterThan(baseNetworkY);
      expect(hubY(modulesExpanded, servicesId)).toBeGreaterThan(baseServicesY);
      expectNoOverlaps(modulesExpanded.nodes, `${layoutMode} modules expanded`);

      // Live updates add preview items to the expanded branch: later branches move
      // farther down, with no overlap, and the first hub stays anchored.
      const liveModel = withHubItems(model, 'modulesHub', 9);
      const liveUpdated = layoutRoadmap(liveModel, {
        expandedHubs: new Set([modulesId]),
        layoutMode
      });
      expect(liveUpdated.nodes.filter((n) => n.parentHubId === modulesId)).toHaveLength(9);
      expect(hubY(liveUpdated, modulesId)).toBe(baseModulesY);
      expect(hubY(liveUpdated, networkId)).toBeGreaterThan(hubY(modulesExpanded, networkId));
      expect(hubY(liveUpdated, servicesId)).toBeGreaterThan(hubY(modulesExpanded, servicesId));
      expectNoOverlaps(liveUpdated.nodes, `${layoutMode} live update`);

      // A second simultaneously expanded hub keeps its own items and pushes later
      // branches down while preserving the first branch.
      const bothExpanded = layoutRoadmap(liveModel, {
        expandedHubs: new Set([modulesId, networkId]),
        layoutMode
      });
      expect(bothExpanded.nodes.filter((n) => n.parentHubId === modulesId)).toHaveLength(9);
      expect(bothExpanded.nodes.filter((n) => n.parentHubId === networkId)).toHaveLength(4);
      expect(hubY(bothExpanded, modulesId)).toBe(hubY(liveUpdated, modulesId));
      expect(hubY(bothExpanded, networkId)).toBeGreaterThan(hubY(liveUpdated, networkId));
      expect(hubY(bothExpanded, servicesId)).toBeGreaterThan(hubY(liveUpdated, servicesId));
      expectNoOverlaps(bothExpanded.nodes, `${layoutMode} two hubs expanded`);

      // Collapsing the first hub reclaims its space and moves remaining branches up.
      const networkOnly = layoutRoadmap(liveModel, {
        expandedHubs: new Set([networkId]),
        layoutMode
      });
      expect(networkOnly.nodes.filter((n) => n.parentHubId === modulesId)).toHaveLength(0);
      expect(networkOnly.nodes.filter((n) => n.parentHubId === networkId)).toHaveLength(4);
      expect(hubY(networkOnly, modulesId)).toBe(baseModulesY);
      expect(hubY(networkOnly, networkId)).toBeLessThan(hubY(bothExpanded, networkId));
      expect(hubY(networkOnly, servicesId)).toBeLessThan(hubY(bothExpanded, servicesId));
      expectNoOverlaps(networkOnly.nodes, `${layoutMode} network only`);

      // Collapsing everything restores the baseline spacing regardless of live items.
      const collapsedAll = layoutRoadmap(liveModel, { layoutMode });
      expect(collapsedAll.nodes.some((n) => n.kind === 'hubItem')).toBe(false);
      expect(hubY(collapsedAll, modulesId)).toBe(baseModulesY);
      expect(hubY(collapsedAll, networkId)).toBe(baseNetworkY);
      expect(hubY(collapsedAll, servicesId)).toBe(baseServicesY);
      expectNoOverlaps(collapsedAll.nodes, `${layoutMode} collapsed all`);
    }
  });
});
