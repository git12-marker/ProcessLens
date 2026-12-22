<script lang="ts">
  export type IconName =
    | 'brand'
    | 'list'
    | 'map'
    | 'search'
    | 'close'
    | 'chevron-right'
    | 'chevron-down'
    | 'chevron-left'
    | 'arrow-right'
    | 'arrow-up'
    | 'arrow-down'
    | 'pause'
    | 'play'
    | 'refresh'
    | 'settings'
    | 'book'
    | 'keyboard'
    | 'shield-off'
    | 'eye'
    | 'eye-off'
    | 'lock'
    | 'check'
    | 'help'
    | 'clock'
    | 'copy'
    | 'fit'
    | 'center'
    | 'plus'
    | 'minus'
    | 'info'
    | 'alert'
    | 'sidebar'
    | 'sun'
    | 'moon'
    | 'layers'
    | 'globe'
    | 'server'
    | 'cpu'
    | 'filter'
    | 'grip';

  interface Props {
    name: IconName;
    size?: number;
    class?: string;
  }

  let { name, size = 16, class: className = '' }: Props = $props();
</script>

{#if name === 'brand'}
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    class={className}
    aria-hidden="true"
  >
    <circle cx="10.5" cy="10.5" r="7" />
    <path d="M15.8 15.8L21 21" />
    <circle cx="8" cy="10.5" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="13" cy="8.2" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="13" cy="12.8" r="1.4" fill="currentColor" stroke="none" />
    <path d="M9.3 9.9L11.7 8.8M9.3 11.1L11.7 12.2" stroke-width="1.4" />
  </svg>
{:else}
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    class={className}
    aria-hidden="true"
  >
    {#if name === 'list'}
      <path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01" />
    {:else if name === 'map'}
      <rect x="3" y="9.5" width="5" height="5" rx="1" />
      <rect x="16" y="4" width="5" height="5" rx="1" />
      <rect x="16" y="15" width="5" height="5" rx="1" />
      <path d="M8 12h4M12 6.5v11M12 6.5h4M12 17.5h4" />
    {:else if name === 'search'}
      <circle cx="11" cy="11" r="7" />
      <path d="M20 20l-3.5-3.5" />
    {:else if name === 'close'}
      <path d="M18 6L6 18M6 6l12 12" />
    {:else if name === 'chevron-right'}
      <path d="M9 18l6-6-6-6" />
    {:else if name === 'chevron-down'}
      <path d="M6 9l6 6 6-6" />
    {:else if name === 'chevron-left'}
      <path d="M15 18l-6-6 6-6" />
    {:else if name === 'arrow-right'}
      <path d="M5 12h14M13 6l6 6-6 6" />
    {:else if name === 'arrow-up'}
      <path d="M12 19V5M6 11l6-6 6 6" />
    {:else if name === 'arrow-down'}
      <path d="M12 5v14M6 13l6 6 6-6" />
    {:else if name === 'pause'}
      <rect x="6" y="5" width="4" height="14" rx="1" />
      <rect x="14" y="5" width="4" height="14" rx="1" />
    {:else if name === 'play'}
      <path d="M7 5l12 7-12 7V5z" />
    {:else if name === 'refresh'}
      <path d="M20 11a8 8 0 1 0 2 5.3" />
      <path d="M20 4v7h-7" />
    {:else if name === 'settings'}
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
    {:else if name === 'book'}
      <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" />
      <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z" />
    {:else if name === 'keyboard'}
      <rect x="2" y="6" width="20" height="12" rx="2" />
      <path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10" />
    {:else if name === 'shield-off'}
      <path d="M19.7 14a6.9 6.9 0 0 0 .3-2V5l-8-3-3.2 1.2" />
      <path d="M4.7 4.7L4 5v7c0 6 8 10 8 10a20.3 20.3 0 0 0 5.6-4" />
      <path d="M2 2l20 20" />
    {:else if name === 'eye'}
      <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z" />
      <circle cx="12" cy="12" r="3" />
    {:else if name === 'eye-off'}
      <path d="M9.9 4.24A9.1 9.1 0 0 1 12 4c6.5 0 10 8 10 8a18.5 18.5 0 0 1-2.16 3.19" />
      <path d="M6.61 6.61A13.5 13.5 0 0 0 2 12s3.5 8 10 8a9.7 9.7 0 0 0 5.39-1.61" />
      <path d="M14.12 14.12a3 3 0 1 1-4.24-4.24" />
      <path d="M2 2l20 20" />
    {:else if name === 'lock'}
      <rect x="4" y="11" width="16" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 8 0v4" />
    {:else if name === 'check'}
      <path d="M20 6L9 17l-5-5" />
    {:else if name === 'help'}
      <circle cx="12" cy="12" r="9" />
      <path d="M9.1 9a3 3 0 0 1 5.8 1c0 2-3 2.5-3 4" />
      <path d="M12 17h.01" />
    {:else if name === 'clock'}
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    {:else if name === 'copy'}
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
    {:else if name === 'fit'}
      <path d="M3 8V5a2 2 0 0 1 2-2h3M16 3h3a2 2 0 0 1 2 2v3M21 16v3a2 2 0 0 1-2 2h-3M8 21H5a2 2 0 0 1-2-2v-3" />
    {:else if name === 'center'}
      <circle cx="12" cy="12" r="3" />
      <path d="M12 2v4M12 18v4M2 12h4M18 12h4" />
    {:else if name === 'plus'}
      <path d="M12 5v14M5 12h14" />
    {:else if name === 'minus'}
      <path d="M5 12h14" />
    {:else if name === 'info'}
      <circle cx="12" cy="12" r="9" />
      <path d="M12 16v-4M12 8h.01" />
    {:else if name === 'alert'}
      <path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
      <path d="M12 9v4M12 17h.01" />
    {:else if name === 'sidebar'}
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M15 4v16" />
    {:else if name === 'sun'}
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41" />
    {:else if name === 'moon'}
      <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
    {:else if name === 'layers'}
      <polygon points="12 2 2 7 12 12 22 7 12 2" />
      <polyline points="2 17 12 22 22 17" />
      <polyline points="2 12 12 17 22 12" />
    {:else if name === 'globe'}
      <circle cx="12" cy="12" r="9" />
      <path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" />
    {:else if name === 'server'}
      <rect x="3" y="4" width="18" height="6" rx="1.5" />
      <rect x="3" y="14" width="18" height="6" rx="1.5" />
      <path d="M7 7h.01M7 17h.01" />
    {:else if name === 'cpu'}
      <rect x="6" y="6" width="12" height="12" rx="2" />
      <rect x="9" y="9" width="6" height="6" rx="1" />
      <path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4" />
    {:else if name === 'filter'}
      <polygon points="3 4 21 4 14 12.5 14 19 10 21 10 12.5 3 4" />
    {:else if name === 'grip'}
      <circle cx="9" cy="6" r="1" fill="currentColor" stroke="none" />
      <circle cx="9" cy="12" r="1" fill="currentColor" stroke="none" />
      <circle cx="9" cy="18" r="1" fill="currentColor" stroke="none" />
      <circle cx="15" cy="6" r="1" fill="currentColor" stroke="none" />
      <circle cx="15" cy="12" r="1" fill="currentColor" stroke="none" />
      <circle cx="15" cy="18" r="1" fill="currentColor" stroke="none" />
    {/if}
  </svg>
{/if}
