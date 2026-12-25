<script lang="ts">
  import Icon from './Icon.svelte';

  interface Props {
    onClose: () => void;
  }

  let { onClose }: Props = $props();

  const shortcuts = [
    { keys: ['/', 'Ctrl+F'], action: 'Focus search in active view' },
    { keys: ['Ctrl+R'], action: 'Pause or resume live updates' },
    { keys: ['Ctrl+Enter'], action: 'Open Process Graph for selected process' },
    { keys: ['W'], action: 'Open “Why is this here?” evidence panel' },
    { keys: ['Alt+Left', 'Backspace'], action: 'Go back in Process Graph history' },
    { keys: ['Esc'], action: 'Clear graph highlight, or close dialog / return to Explorer' },
    { keys: ['Arrows'], action: 'Navigate process rows or graph cards' },
    { keys: ['R'], action: 'Focus Process Graph on selected node' },
    { keys: ['+', '-'], action: 'Zoom Process Graph in or out' },
    { keys: ['0'], action: 'Fit Process Graph to view' },
    { keys: ['?'], action: 'Open this keyboard shortcuts sheet' }
  ];
</script>

<div
  class="overlay"
  role="dialog"
  aria-modal="true"
  aria-label="Keyboard shortcuts"
  tabindex="-1"
  onclick={(e) => {
    if (e.target === e.currentTarget) onClose();
  }}
  onkeydown={(e) => {
    if (e.key === 'Escape') onClose();
  }}
>
  <div class="modal" style="max-width:460px;">
    <div class="modal-header">
      <h2 class="modal-title">Keyboard shortcuts</h2>
      <button type="button" class="icon-btn" aria-label="Close shortcuts" onclick={onClose}>
        <Icon name="close" size={16} />
      </button>
    </div>

    <div class="modal-body">
      <div class="shortcut-grid">
        {#each shortcuts as s}
          <div class="shortcut-row">
            <span>{s.action}</span>
            <span style="display:flex;align-items:center;gap:4px;flex:0 0 auto;">
              {#each s.keys as k, idx}
                {#if idx > 0}
                  <span class="footnote">or</span>
                {/if}
                <span class="kbd">{k}</span>
              {/each}
            </span>
          </div>
        {/each}
      </div>
    </div>

    <div class="modal-footer" style="justify-content:flex-end;">
      <button type="button" class="btn btn-primary" onclick={onClose}>Done</button>
    </div>
  </div>
</div>
