<script lang="ts">
  import type { SettingsDto } from '../lib/types';
  import Icon from './Icon.svelte';

  interface Props {
    settings: SettingsDto;
    onSave: (next: Partial<SettingsDto>) => void;
    onReset: () => void;
    onClose: () => void;
  }

  let { settings, onSave, onReset, onClose }: Props = $props();
  let draft = $state<SettingsDto>({
    theme: 'dark',
    density: 'compact',
    reduceMotion: false,
    refreshIntervalMs: 1000,
    startPaused: false,
    ancestorDepth: 5,
    showExitedChildren: true,
    hideSensitiveValues: false
  });

  let prevSettings: SettingsDto | null = null;

  $effect(() => {
    const incoming = { ...settings };
    if (!prevSettings) {
      draft = incoming;
    } else {
      const nextDraft = { ...draft };
      if (incoming.theme !== prevSettings.theme) nextDraft.theme = incoming.theme;
      if (incoming.density !== prevSettings.density) nextDraft.density = incoming.density;
      if (incoming.reduceMotion !== prevSettings.reduceMotion) {
        nextDraft.reduceMotion = incoming.reduceMotion;
      }
      if (incoming.refreshIntervalMs !== prevSettings.refreshIntervalMs) {
        nextDraft.refreshIntervalMs = incoming.refreshIntervalMs;
      }
      if (incoming.startPaused !== prevSettings.startPaused) {
        nextDraft.startPaused = incoming.startPaused;
      }
      if (incoming.ancestorDepth !== prevSettings.ancestorDepth) {
        nextDraft.ancestorDepth = incoming.ancestorDepth;
      }
      if (incoming.showExitedChildren !== prevSettings.showExitedChildren) {
        nextDraft.showExitedChildren = incoming.showExitedChildren;
      }
      if (incoming.hideSensitiveValues !== prevSettings.hideSensitiveValues) {
        nextDraft.hideSensitiveValues = incoming.hideSensitiveValues;
      }
      draft = nextDraft;
    }
    prevSettings = incoming;
  });

  function applyAndClose() {
    onSave({ ...draft });
    onClose();
  }
</script>

<div
  class="overlay"
  role="dialog"
  aria-modal="true"
  aria-label="Settings"
  tabindex="-1"
  onclick={(e) => {
    if (e.target === e.currentTarget) onClose();
  }}
  onkeydown={(e) => {
    if (e.key === 'Escape') onClose();
  }}
>
  <div class="modal">
    <div class="modal-header">
      <h2 class="modal-title">Settings</h2>
      <button type="button" class="icon-btn" aria-label="Close settings" onclick={onClose}>
        <Icon name="close" size={16} />
      </button>
    </div>

    <div class="modal-body">
      <div class="setting-row">
        <div class="setting-info">
          <label class="setting-label" for="set-theme">Theme</label>
          <span class="setting-desc">Choose dark, light, or follow Windows system appearance.</span>
        </div>
        <select
          id="set-theme"
          class="select"
          value={draft.theme}
          onchange={(e) => {
            const theme = (e.currentTarget as HTMLSelectElement).value as SettingsDto['theme'];
            draft = { ...draft, theme };
            onSave({ theme });
          }}
        >
          <option value="dark">Dark</option>
          <option value="light">Light</option>
          <option value="system">Follow Windows</option>
        </select>
      </div>

      <div class="setting-row">
        <div class="setting-info">
          <label class="setting-label" for="set-density">Row density</label>
          <span class="setting-desc">Minimum 28 px row height for comfortable scanning.</span>
        </div>
        <select
          id="set-density"
          class="select"
          value={draft.density}
          onchange={(e) => {
            const density = (e.currentTarget as HTMLSelectElement).value as SettingsDto['density'];
            draft = { ...draft, density };
            onSave({ density });
          }}
        >
          <option value="compact">Compact (28 px)</option>
          <option value="comfortable">Comfortable (36 px)</option>
        </select>
      </div>

      <div class="setting-row">
        <div class="setting-info">
          <label class="setting-label" for="set-interval">Default refresh interval</label>
          <span class="setting-desc">Live sampling rate for the Explorer process table.</span>
        </div>
        <select
          id="set-interval"
          class="select"
          value={draft.refreshIntervalMs === null ? 'paused' : String(draft.refreshIntervalMs)}
          onchange={(e) => {
            const val = (e.currentTarget as HTMLSelectElement).value;
            draft = { ...draft, refreshIntervalMs: val === 'paused' ? null : Number(val) };
          }}
        >
          <option value="500">0.5 seconds</option>
          <option value="1000">1 second</option>
          <option value="2000">2 seconds</option>
          <option value="5000">5 seconds</option>
          <option value="paused">Paused</option>
        </select>
      </div>

      <div class="setting-row">
        <div class="setting-info">
          <label class="setting-label" for="set-depth">Default ancestor depth</label>
          <span class="setting-desc">How many parent hops the Process Graph fetches initially (3–10).</span>
        </div>
        <input
          id="set-depth"
          type="number"
          min="3"
          max="10"
          class="input num"
          style="width:76px;"
          value={draft.ancestorDepth}
          oninput={(e) => {
            const n = Number((e.currentTarget as HTMLInputElement).value);
            if (Number.isFinite(n)) {
              draft = { ...draft, ancestorDepth: Math.max(3, Math.min(10, Math.round(n))) };
            }
          }}
        />
      </div>

      <label class="setting-row" style="cursor:pointer;">
        <div class="setting-info">
          <span class="setting-label">Reduce motion</span>
          <span class="setting-desc">Disable short UI transitions (also respects OS setting).</span>
        </div>
        <input
          type="checkbox"
          checked={draft.reduceMotion}
          onchange={(e) => {
            const reduceMotion = (e.currentTarget as HTMLInputElement).checked;
            draft = { ...draft, reduceMotion };
            onSave({ reduceMotion });
          }}
        />
      </label>

      <label class="setting-row" style="cursor:pointer;">
        <div class="setting-info">
          <span class="setting-label">Start paused</span>
          <span class="setting-desc">Take one initial snapshot at launch without live polling.</span>
        </div>
        <input
          type="checkbox"
          checked={draft.startPaused}
          onchange={(e) => {
            draft = { ...draft, startPaused: (e.currentTarget as HTMLInputElement).checked };
          }}
        />
      </label>

      <label class="setting-row" style="cursor:pointer;">
        <div class="setting-info">
          <span class="setting-label">Show exited children</span>
          <span class="setting-desc">Keep exited child nodes dimmed until the map is refreshed.</span>
        </div>
        <input
          type="checkbox"
          checked={draft.showExitedChildren}
          onchange={(e) => {
            draft = { ...draft, showExitedChildren: (e.currentTarget as HTMLInputElement).checked };
          }}
        />
      </label>

      <label class="setting-row" style="cursor:pointer;">
        <div class="setting-info">
          <span class="setting-label">Hide sensitive values</span>
          <span class="setting-desc">Mask command lines, user names, and full paths for screen sharing.</span>
        </div>
        <input
          type="checkbox"
          checked={draft.hideSensitiveValues}
          onchange={(e) => {
            const hideSensitiveValues = (e.currentTarget as HTMLInputElement).checked;
            draft = { ...draft, hideSensitiveValues };
            onSave({ hideSensitiveValues });
          }}
        />
      </label>
    </div>

    <div class="modal-footer">
      <button type="button" class="btn btn-ghost" onclick={onReset}>Reset defaults</button>
      <div style="display:flex;gap:8px;">
        <button type="button" class="btn" onclick={onClose}>Cancel</button>
        <button type="button" class="btn btn-primary" onclick={applyAndClose}>Save</button>
      </div>
    </div>
  </div>
</div>
