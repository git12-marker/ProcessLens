import { describe, expect, it } from 'vitest';
import { processKeyId, type ProcessRecord } from '../types';
import { applyDiffToMap, isSeqGap } from './processes.svelte';

function makeProc(pid: number, creationTimeMs: number, name: string, cpu = 0.5): ProcessRecord {
  return {
    key: { pid, creationTimeMs },
    ppid: 1,
    name,
    imagePath: { status: 'available', value: `C:\\${name}` },
    privateWorkingSetBytes: { status: 'available', value: 1024 * 1024 },
    workingSetBytes: { status: 'available', value: 2 * 1024 * 1024 },
    cpuPercent: { status: 'available', value: cpu },
    access: 'accessible',
    identityVerified: true,
    threadCount: 4
  };
}

describe('applyDiffToMap', () => {
  it('separates metrics-only ticks from topology changes', () => {
    const p1 = makeProc(100, 1000, 'alpha.exe', 1.0);
    const id1 = processKeyId(p1.key);
    const map = new Map([[id1, p1]]);

    const res = applyDiffToMap(map, {
      added: [],
      removed: [],
      topologyChanged: [],
      metricsUpdated: [
        {
          id: id1,
          cpuPercent: { status: 'available', value: 4.5 },
          privateWorkingSetBytes: { status: 'available', value: 3 * 1024 * 1024 },
          workingSetBytes: { status: 'available', value: 4 * 1024 * 1024 },
          threadCount: 6
        }
      ]
    });

    expect(res.topologyChanged).toBe(false);
    expect(res.metricsChanged).toBe(true);
    expect(map.get(id1)?.cpuPercent).toEqual({ status: 'available', value: 4.5 });
    expect(map.get(id1)?.threadCount).toBe(6);
  });

  it('handles add, remove, and PID reuse with distinct creation timestamps', () => {
    const oldProc = makeProc(555, 1000, 'old.exe');
    const oldId = processKeyId(oldProc.key);
    const map = new Map([[oldId, oldProc]]);

    const reusedProc = makeProc(555, 9000, 'new.exe');
    const reusedId = processKeyId(reusedProc.key);

    const res = applyDiffToMap(map, {
      added: [reusedProc],
      removed: [{ id: oldId, key: oldProc.key, name: oldProc.name }],
      topologyChanged: [],
      metricsUpdated: []
    });

    expect(res.topologyChanged).toBe(true);
    expect(res.removedIds).toEqual([oldId]);
    expect(res.addedIds).toEqual([reusedId]);
    expect(map.has(oldId)).toBe(false);
    expect(map.get(reusedId)?.name).toBe('new.exe');
  });

  it('detects topologyChanged updates', () => {
    const p1 = makeProc(200, 2000, 'worker.exe');
    const id1 = processKeyId(p1.key);
    const map = new Map([[id1, p1]]);

    const updated = { ...p1, ppid: 400 };
    const res = applyDiffToMap(map, {
      added: [],
      removed: [],
      topologyChanged: [updated],
      metricsUpdated: []
    });

    expect(res.topologyChanged).toBe(true);
    expect(map.get(id1)?.ppid).toBe(400);
  });

  it('detects sequence gaps accurately', () => {
    expect(isSeqGap(0, 1)).toBe(false);
    expect(isSeqGap(5, 6)).toBe(false);
    expect(isSeqGap(5, 7)).toBe(true);
    expect(isSeqGap(5, 5)).toBe(true);
  });
});
