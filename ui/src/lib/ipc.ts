import { Channel, invoke } from '@tauri-apps/api/core';
import {
  mockGetProcessDetail,
  mockGetRoadmap,
  mockGetSettings,
  mockGetSnapshot,
  mockNextTick,
  mockResetSettings,
  mockSaveSettings,
  mockVerifySignature
} from './mockData';
import type {
  Field,
  ProcessKey,
  QuickDetail,
  RoadmapModel,
  RoadmapOptions,
  SettingsDto,
  SignatureInfo,
  SnapshotDto,
  TickDiffDto
} from './types';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function getSnapshot(): Promise<SnapshotDto> {
  if (!isTauriRuntime()) return mockGetSnapshot();
  return invoke<SnapshotDto>('get_snapshot');
}

export async function subscribeTicks(
  onTick: (tick: TickDiffDto) => void,
  intervalMs: number | null = 1000
): Promise<() => void> {
  if (!isTauriRuntime()) {
    if (intervalMs === null) {
      return () => {};
    }
    let active = true;
    const timer = window.setInterval(() => {
      if (active) onTick(mockNextTick());
    }, intervalMs);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }

  const channel = new Channel<TickDiffDto>();
  channel.onmessage = onTick;
  await invoke('subscribe_ticks', { channel });
  return () => {
    channel.onmessage = () => {};
  };
}

export async function setRefreshInterval(intervalMs: number | null): Promise<void> {
  if (!isTauriRuntime()) {
    mockSaveSettings({
      ...mockGetSettings(),
      refreshIntervalMs: intervalMs,
      startPaused: intervalMs === null
    });
    return;
  }
  await invoke('set_refresh_interval', { intervalMs });
}

export async function triggerManualSample(): Promise<SnapshotDto> {
  if (!isTauriRuntime()) return mockGetSnapshot();
  return invoke<SnapshotDto>('trigger_manual_sample');
}

export async function getProcessDetail(key: ProcessKey): Promise<QuickDetail> {
  if (!isTauriRuntime()) return mockGetProcessDetail(key);
  return invoke<QuickDetail>('get_process_detail', { key });
}

export async function verifySignature(key: ProcessKey): Promise<Field<SignatureInfo>> {
  if (!isTauriRuntime()) return mockVerifySignature(key);
  return invoke<Field<SignatureInfo>>('verify_signature', { key });
}

export async function getRoadmap(
  key: ProcessKey,
  options: RoadmapOptions,
  refresh = false
): Promise<RoadmapModel> {
  if (!isTauriRuntime()) return mockGetRoadmap(key, options);
  return invoke<RoadmapModel>('get_roadmap', { key, options, refresh });
}

export async function getSettings(): Promise<SettingsDto> {
  if (!isTauriRuntime()) return mockGetSettings();
  return invoke<SettingsDto>('get_settings');
}

export async function saveSettings(settings: SettingsDto): Promise<SettingsDto> {
  if (!isTauriRuntime()) return mockSaveSettings(settings);
  return invoke<SettingsDto>('save_settings', { settings });
}

export async function resetSettings(): Promise<SettingsDto> {
  if (!isTauriRuntime()) return mockResetSettings();
  return invoke<SettingsDto>('reset_settings');
}
