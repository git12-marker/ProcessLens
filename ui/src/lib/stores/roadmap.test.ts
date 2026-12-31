import { describe, expect, it } from 'vitest';
import type { ProcessRecord, RoadmapModel, RoadmapNode, TickDiffDto } from '../types';
import {
  projectRoadmapModel,
  reconcileRoadmapWithSnapshot,
  roadmapStore
} from './roadmap.svelte';
import { shouldSyncRefreshInterval } from './settings.svelte';

function makeNode(overrides: Partial<RoadmapNode> & { id: string; label: string }): RoadmapNode {
  return {
    kind: 'process',
    role: 'child',
    key: { pid: 100, creationTimeMs: 1000 },
    pid: 100,
    subtitle: 'PID 100',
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
      limit: 'none',
      technicalDetail: null
    },
    ...overrides
  };
}

function makeModel(): RoadmapModel {
  const focus = makeNode({
    id: '200:1000',
    label: 'app.exe',
    role: 'focus',
    key: { pid: 200, creationTimeMs: 1000 },
    pid: 200
  });
  const parent = makeNode({
    id: '100:500',
    label: 'explorer.exe',
    role: 'ancestor',
    key: { pid: 100, creationTimeMs: 500 },
    pid: 100
  });
  const liveChild = makeNode({
    id: '301:1200',
    label: 'worker-live.exe',
    key: { pid: 301, creationTimeMs: 1200 },
    pid: 301
  });
  const exitedChild = makeNode({
    id: '302:1300',
    label: 'worker-exited.exe',
    key: { pid: 302, creationTimeMs: 1300 },
    pid: 302,
    isAlive: false,
    exitedAtMs: 2500
  });
  const overflowChild = makeNode({
    id: '303:1400',
    label: 'worker-overflow.exe',
    key: { pid: 303, creationTimeMs: 1400 },
    pid: 303
  });

  return {
    focus,
    mode: 'live',
    generatedAtMs: 2000,
    monitoringStartedAtMs: 1000,
    summarySentence: 'app.exe has 3 children.',
    ancestors: [parent],
    ancestorEdges: [
      {
        id: 'edge:100:500->200:1000',
        source: '100:500',
        target: '200:1000',
        state: 'reportedByWindows',
        inference: null,
        label: 'Parent',
        evidence: parent.evidence
      }
    ],
    children: [liveChild, exitedChild],
    childEdges: [
      {
        id: 'edge:200:1000->301:1200',
        source: '200:1000',
        target: '301:1200',
        state: 'reportedByWindows',
        inference: null,
        label: 'Child',
        evidence: liveChild.evidence
      },
      {
        id: 'edge:200:1000->302:1300',
        source: '200:1000',
        target: '302:1300',
        state: 'reportedByWindows',
        inference: null,
        label: 'Child',
        evidence: exitedChild.evidence
      }
    ],
    overflowChildren: [overflowChild],
    totalChildrenCount: 3,
    modulesHub: {
      id: 'hub:modules:200:1000',
      kind: 'modules',
      label: 'Modules',
      state: 'noneObserved',
      unavailableReason: null,
      count: 0,
      checkedAtMs: 2000,
      edgeState: 'reportedByWindows',
      evidence: focus.evidence,
      previewItems: [],
      items: []
    },
    networkHub: {
      id: 'hub:network:200:1000',
      kind: 'network',
      label: 'Network',
      state: 'noneObserved',
      unavailableReason: null,
      count: 0,
      checkedAtMs: 2000,
      edgeState: 'reportedByWindows',
      evidence: focus.evidence,
      previewItems: [],
      items: []
    },
    servicesHub: {
      id: 'hub:services:200:1000',
      kind: 'services',
      label: 'Services',
      state: 'noneObserved',
      unavailableReason: null,
      count: 0,
      checkedAtMs: 2000,
      edgeState: 'reportedByWindows',
      evidence: focus.evidence,
      previewItems: [],
      items: []
    },
    launchFacts: {
      imagePath: { status: 'available', value: 'C:\\app.exe' },
      commandLine: { status: 'unavailable', value: { reason: 'accessDenied' } },
      user: { status: 'available', value: 'USER' },
      sessionId: { status: 'available', value: 1 },
      startTimeMs: { status: 'available', value: 1000 },
      elevation: { status: 'available', value: 'standard' },
      signature: null,
      fileMetadata: { status: 'unavailable', value: { reason: 'notSupportedOnThisSystem' } }
    },
    limits: [],
    canExtendAncestors: false
  };
}

describe('exited-child visibility projection', () => {
  it('keeps exited children when showExitedChildren is true', () => {
    const model = makeModel();
    const projected = projectRoadmapModel(model, true);
    expect(projected).toBe(model);
    expect(projected?.children).toHaveLength(2);
    expect(projected?.totalChildrenCount).toBe(3);
  });

  it('hides exited children, their edges, and updates count when showExitedChildren is false', () => {
    const model = makeModel();
    const projected = projectRoadmapModel(model, false);
    expect(projected).not.toBeNull();
    expect(projected!.children.map((c) => c.id)).toEqual(['301:1200']);
    expect(projected!.childEdges.map((e) => e.target)).toEqual(['301:1200']);
    expect(projected!.overflowChildren.map((c) => c.id)).toEqual(['303:1400']);
    expect(projected!.totalChildrenCount).toBe(2);
  });
});

describe('roadmap live-update consistency', () => {
  it('marks exited overflowChildren on live tick', () => {
    roadmapStore.model = makeModel();
    const tick: TickDiffDto = {
      schemaVersion: 1,
      seq: 2,
      sampledAtMs: 5000,
      payloadBytes: 128,
      sampleDurationMs: 5,
      diff: {
        added: [],
        removed: [{ id: '303:1400', key: { pid: 303, creationTimeMs: 1400 }, name: 'worker-overflow.exe' }],
        topologyChanged: [],
        metricsUpdated: []
      }
    };

    roadmapStore.applyTick(tick);
    expect(roadmapStore.model?.overflowChildren[0].isAlive).toBe(false);
    expect(roadmapStore.model?.overflowChildren[0].exitedAtMs).toBe(5000);
    roadmapStore.model = null;
  });

  it('reconciles exited focus, ancestors, and children against a resynced snapshot', () => {
    const model = makeModel();
    // Only liveChild remains in the resynced snapshot; focus, parent, and overflowChild exited.
    const liveMap = new Map<string, ProcessRecord>([
      [
        '301:1200',
        {
          key: { pid: 301, creationTimeMs: 1200 },
          ppid: 200,
          name: 'worker-live.exe',
          imagePath: { status: 'available', value: 'C:\\worker-live.exe' },
          privateWorkingSetBytes: { status: 'available', value: 1024 },
          workingSetBytes: { status: 'available', value: 1024 },
          cpuPercent: { status: 'available', value: 1.0 },
          access: 'accessible',
          identityVerified: true,
          threadCount: 2
        }
      ]
    ]);

    const updated = reconcileRoadmapWithSnapshot(model, liveMap, 9000);
    expect(updated.mode).toBe('historical');
    expect(updated.focus.isAlive).toBe(false);
    expect(updated.focus.exitedAtMs).toBe(9000);
    expect(updated.ancestors[0].kind).toBe('missingParent');
    expect(updated.ancestors[0].isAlive).toBe(false);
    expect(updated.children[0].isAlive).toBe(true);
    expect(updated.overflowChildren[0].isAlive).toBe(false);
    expect(updated.overflowChildren[0].exitedAtMs).toBe(9000);
  });
});

describe('refresh interval synchronization helper', () => {
  it('syncs only when refreshIntervalMs is in the patch and changed', () => {
    expect(shouldSyncRefreshInterval({ theme: 'light' }, 1000, 1000)).toBe(false);
    expect(shouldSyncRefreshInterval({ refreshIntervalMs: 1000 }, 1000, 1000)).toBe(false);
    expect(shouldSyncRefreshInterval({ refreshIntervalMs: 2000 }, 1000, 2000)).toBe(true);
    expect(shouldSyncRefreshInterval({ refreshIntervalMs: null }, 1000, null)).toBe(true);
    expect(shouldSyncRefreshInterval({ refreshIntervalMs: 1000 }, null, 1000)).toBe(true);
  });
});
