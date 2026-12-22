<script lang="ts">
  import { formatTime, stateLabel, type WhyTarget } from '../lib/types';
  import Icon from './Icon.svelte';

  interface Props {
    target: WhyTarget;
    onClose: () => void;
    modal?: boolean;
  }

  let { target, onClose, modal = false }: Props = $props();

  let closeBtn = $state<HTMLButtonElement | null>(null);

  $effect(() => {
    if (modal && closeBtn) {
      closeBtn.focus();
    }
  });

  let chipClass = $derived.by(() => {
    if (target.exitedAtMs) return 'exited';
    if (target.state === 'reportedByWindows') return 'reported';
    if (target.state === 'inferred') return 'inferred';
    return 'unavailable';
  });

  let chipIcon = $derived.by(() => {
    if (target.exitedAtMs) return 'clock' as const;
    if (target.state === 'reportedByWindows') return 'check' as const;
    if (target.state === 'inferred') return 'help' as const;
    return 'lock' as const;
  });

  let chipText = $derived(
    target.exitedAtMs
      ? `Exited at ${formatTime(target.exitedAtMs)} — last seen`
      : stateLabel(target.state, target.inference)
  );
</script>

{#snippet content()}
  <div class="why-card">
    <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:8px;">
      <div style="min-width:0;">
        <div style="font-weight:600;font-size:var(--text-sm);color:var(--color-ink);">
          {target.title}
        </div>
        {#if target.subtitle}
          <div style="font-size:var(--text-xs);color:var(--color-ink-3);" class="num">
            {target.subtitle}
          </div>
        {/if}
      </div>
      {#if !modal}
        <button
          bind:this={closeBtn}
          type="button"
          class="icon-btn"
          aria-label="Close evidence panel"
          onclick={onClose}
        >
          <Icon name="close" size={14} />
        </button>
      {/if}
    </div>

    <div>
      <span class="state-chip {chipClass}">
        <Icon name={chipIcon} size={12} />
        <span>{chipText}</span>
      </span>
    </div>

    <p style="margin:0;font-size:var(--text-sm);color:var(--color-ink);line-height:var(--leading-normal);">
      {target.evidence.note}
    </p>

    <dl class="kv-list">
      <dt>Source</dt>
      <dd class="mono" style="font-size:var(--text-xs);">{target.evidence.source}</dd>
      <dt>Observed</dt>
      <dd class="num">{formatTime(target.evidence.observedAtMs)}</dd>
    </dl>

    <div class="why-limit">
      <strong>Limit:</strong> {target.evidence.limit}
    </div>

    {#if target.evidence.technicalDetail}
      <details class="why-details">
        <summary>Technical detail</summary>
        <div class="code-block" style="margin-top:6px;">{target.evidence.technicalDetail}</div>
      </details>
    {/if}
  </div>
{/snippet}

{#if modal}
  <div
    class="overlay"
    role="dialog"
    aria-modal="true"
    aria-label="Why is this here?"
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
    onkeydown={(e) => {
      if (e.key === 'Escape') onClose();
    }}
  >
    <div class="modal" style="max-width:440px;">
      <div class="modal-header">
        <h2 class="modal-title">Why is this here?</h2>
        <button bind:this={closeBtn} type="button" class="icon-btn" aria-label="Close" onclick={onClose}>
          <Icon name="close" size={16} />
        </button>
      </div>
      <div class="modal-body">
        {@render content()}
      </div>
    </div>
  </div>
{:else}
  {@render content()}
{/if}
