<script lang="ts">
  import { GLOSSARY_ENTRIES } from '../lib/glossary';
  import Icon from './Icon.svelte';

  interface Props {
    onClose: () => void;
  }

  let { onClose }: Props = $props();
  let query = $state('');

  let filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return GLOSSARY_ENTRIES;
    return GLOSSARY_ENTRIES.filter(
      (e) => e.term.toLowerCase().includes(q) || e.definition.toLowerCase().includes(q)
    );
  });
</script>

<div
  class="overlay overlay-drawer"
  role="dialog"
  aria-modal="true"
  aria-label="Glossary"
  tabindex="-1"
  onclick={(e) => {
    if (e.target === e.currentTarget) onClose();
  }}
  onkeydown={(e) => {
    if (e.key === 'Escape') onClose();
  }}
>
  <div class="drawer">
    <div class="modal-header">
      <h2 class="modal-title">Glossary</h2>
      <button type="button" class="icon-btn" aria-label="Close glossary" onclick={onClose}>
        <Icon name="close" size={16} />
      </button>
    </div>

    <div style="padding:12px 16px;border-bottom:1px solid var(--color-rule);">
      <div class="search-wrap">
        <span class="search-icon"><Icon name="search" size={14} /></span>
        <input
          type="text"
          class="input"
          placeholder="Search terms…"
          aria-label="Search glossary"
          value={query}
          oninput={(e) => (query = (e.currentTarget as HTMLInputElement).value)}
        />
        {#if query}
          <button
            type="button"
            class="search-clear"
            aria-label="Clear glossary search"
            onclick={() => (query = '')}
          >
            <Icon name="close" size={12} />
          </button>
        {/if}
      </div>
    </div>

    <div class="modal-body" style="gap:0;padding-top:4px;">
      {#if filtered.length === 0}
        <p class="footnote" style="padding:16px 0;">No glossary terms match “{query}”.</p>
      {:else}
        {#each filtered as entry (entry.term)}
          <div class="glossary-item">
            <div class="glossary-term">{entry.term}</div>
            <p class="glossary-def">{entry.definition}</p>
          </div>
        {/each}
      {/if}
    </div>
  </div>
</div>
