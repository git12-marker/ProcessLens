<script lang="ts">
  import Icon from './Icon.svelte';

  interface Props {
    activeView: 'explorer' | 'roadmap';
    roadmapLabel: string | null;
    roadmapPid: number | null;
    onNavigate: (view: 'explorer' | 'roadmap') => void;
    onOpenGlossary: () => void;
    onOpenShortcuts: () => void;
    onOpenSettings: () => void;
  }

  let {
    activeView,
    roadmapLabel,
    roadmapPid,
    onNavigate,
    onOpenGlossary,
    onOpenShortcuts,
    onOpenSettings
  }: Props = $props();
</script>

<header class="topbar">
  <div class="topbar-left">
    <div class="brand">
      <span class="brand-mark">
        <Icon name="brand" size={20} />
      </span>
      <span>ProcessLens</span>
    </div>

    <nav class="nav-tabs" aria-label="Workspace views">
      <button
        type="button"
        class={['nav-tab', activeView === 'explorer' && 'active']}
        aria-current={activeView === 'explorer' ? 'page' : undefined}
        onclick={() => onNavigate('explorer')}
      >
        <Icon name="list" size={14} />
        <span>Explorer</span>
      </button>

      <button
        type="button"
        class={['nav-tab', activeView === 'roadmap' && 'active']}
        aria-current={activeView === 'roadmap' ? 'page' : undefined}
        disabled={!roadmapLabel}
        onclick={() => onNavigate('roadmap')}
        title={roadmapLabel ? `Open Roadmap for ${roadmapLabel}` : 'Select a process to open its Roadmap'}
      >
        <Icon name="map" size={14} />
        <span class="nav-tab-label">
          {#if roadmapLabel}
            Roadmap: {roadmapLabel}{#if roadmapPid != null}&nbsp;<span class="num">({roadmapPid})</span>{/if}
          {:else}
            Roadmap
          {/if}
        </span>
      </button>
    </nav>
  </div>

  <div class="topbar-right">
    <span class="pill" title="ProcessLens does not make network requests. Signature verification is offline and cache-only.">
      <Icon name="shield-off" size={12} />
      <span>No network</span>
    </span>

    <button
      type="button"
      class="icon-btn"
      title="Glossary of terms"
      aria-label="Open glossary"
      onclick={onOpenGlossary}
    >
      <Icon name="book" size={16} />
    </button>

    <button
      type="button"
      class="icon-btn"
      title="Keyboard shortcuts (?)"
      aria-label="Open keyboard shortcuts"
      onclick={onOpenShortcuts}
    >
      <Icon name="keyboard" size={16} />
    </button>

    <button
      type="button"
      class="icon-btn"
      title="Settings"
      aria-label="Open settings"
      onclick={onOpenSettings}
    >
      <Icon name="settings" size={16} />
    </button>
  </div>
</header>
