import { getSettings, resetSettings, saveSettings } from '../ipc';
import type { SettingsDto } from '../types';

const FALLBACK_SETTINGS: SettingsDto = {
  theme: 'dark',
  density: 'compact',
  reduceMotion: false,
  refreshIntervalMs: 1000,
  startPaused: false,
  ancestorDepth: 5,
  showExitedChildren: true,
  hideSensitiveValues: false
};

export function shouldSyncRefreshInterval(
  patch: Partial<SettingsDto>,
  prevIntervalMs: number | null,
  nextIntervalMs: number | null
): boolean {
  return 'refreshIntervalMs' in patch && prevIntervalMs !== nextIntervalMs;
}

function resolveTheme(theme: SettingsDto['theme']): 'dark' | 'light' {
  if (theme === 'dark' || theme === 'light') return theme;
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }
  return 'dark';
}

function applyDomAttributes(settings: SettingsDto): 'dark' | 'light' {
  const effectiveTheme = resolveTheme(settings.theme);
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.theme = effectiveTheme;
    document.documentElement.dataset.density = settings.density;
    document.documentElement.dataset.reducedMotion = settings.reduceMotion ? 'true' : 'false';
  }
  return effectiveTheme;
}

class SettingsStore {
  value = $state<SettingsDto>({ ...FALLBACK_SETTINGS });
  resolvedTheme = $state<'dark' | 'light'>('dark');
  loaded = $state(false);
  private mediaQuery: MediaQueryList | null = null;
  private mediaListener: ((e: MediaQueryListEvent) => void) | null = null;

  async init(): Promise<void> {
    try {
      const loaded = await getSettings();
      this.value = { ...FALLBACK_SETTINGS, ...loaded };
    } catch {
      this.value = { ...FALLBACK_SETTINGS };
    }
    this.resolvedTheme = applyDomAttributes(this.value);
    this.loaded = true;

    if (typeof window !== 'undefined' && window.matchMedia && !this.mediaQuery) {
      this.mediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
      this.mediaListener = () => {
        if (this.value.theme === 'system') {
          this.resolvedTheme = applyDomAttributes(this.value);
        }
      };
      this.mediaQuery.addEventListener('change', this.mediaListener);
    }
  }

  destroy(): void {
    if (this.mediaQuery && this.mediaListener) {
      this.mediaQuery.removeEventListener('change', this.mediaListener);
      this.mediaQuery = null;
      this.mediaListener = null;
    }
  }

  async update(patch: Partial<SettingsDto>): Promise<SettingsDto> {
    const next: SettingsDto = { ...this.value, ...patch };
    this.value = next;
    this.resolvedTheme = applyDomAttributes(next);
    try {
      const saved = await saveSettings(next);
      this.value = { ...next, ...saved };
      this.resolvedTheme = applyDomAttributes(this.value);
    } catch {
      // Keep local choice in memory for responsive UI
    }
    return this.value;
  }

  async toggleHideSensitive(): Promise<void> {
    await this.update({ hideSensitiveValues: !this.value.hideSensitiveValues });
  }

  async reset(): Promise<SettingsDto> {
    try {
      const reset = await resetSettings();
      this.value = { ...FALLBACK_SETTINGS, ...reset };
    } catch {
      this.value = { ...FALLBACK_SETTINGS };
    }
    this.resolvedTheme = applyDomAttributes(this.value);
    return this.value;
  }

  maskSensitive(input: string, kind: 'path' | 'command' | 'user' = 'command'): string {
    if (!this.value.hideSensitiveValues) return input;
    if (!input) return input;
    if (kind === 'user') return '[hidden user]';
    if (kind === 'path') {
      const parts = input.split(/[\\/]/);
      const file = parts[parts.length - 1] || input;
      return `…\\${file}`;
    }
    return '[hidden — Hide sensitive values is on]';
  }
}

export const settingsStore = new SettingsStore();
