<script lang="ts">
  import { version } from '../../package.json';
  import { formatTime } from '../lib/types';
  import Icon from './Icon.svelte';

  interface Props {
    processCount: number;
    paused: boolean;
    intervalMs: number | null;
    sampledAtMs: number | null;
    isElevated: boolean;
    hideSensitive: boolean;
    onToggleHideSensitive: () => void;
  }

  let {
    processCount,
    paused,
    intervalMs,
    sampledAtMs,
    isElevated,
    hideSensitive,
    onToggleHideSensitive
  }: Props = $props();

  let rateText = $derived.by(() => {
    if (paused || intervalMs === null) return 'Paused';
    if (intervalMs === 1000) return '1/s';
    if (intervalMs < 1000) return `${Math.round(1000 / intervalMs)}/s`;
    return `1/${intervalMs / 1000}s`;
  });
</script>

<footer class="statusbar">
  <div class="statusbar-group">
    <span class="num">{processCount.toLocaleString()} processes</span>
    <span class="status-sep" aria-hidden="true"></span>
    {#if paused}
      <span class="pill pill-paused">
        <Icon name="pause" size={11} />
        <span>Paused{#if sampledAtMs}&nbsp;— <span class="num">{formatTime(sampledAtMs)}</span>{/if}</span>
      </span>
    {:else}
      <span class="pill pill-live">
        <span class="live-dot" aria-hidden="true"></span>
        <span>Live · <span class="num">{rateText}</span></span>
      </span>
    {/if}
    <span class="status-sep" aria-hidden="true"></span>
    <span>{isElevated ? 'Elevated — read-only' : 'Standard user — read-only'}</span>
  </div>

  <div class="statusbar-group">
    <button
      type="button"
      class={['status-toggle-btn', hideSensitive && 'active']}
      aria-pressed={hideSensitive}
      onclick={onToggleHideSensitive}
      title="Mask command lines, user names, and full file paths for screen sharing"
    >
      <Icon name={hideSensitive ? 'eye-off' : 'eye'} size={12} />
      <span>{hideSensitive ? 'Sensitive hidden' : 'Hide sensitive values'}</span>
    </button>
    <span class="status-sep" aria-hidden="true"></span>
    <span class="num">v{version}</span>
  </div>
</footer>
