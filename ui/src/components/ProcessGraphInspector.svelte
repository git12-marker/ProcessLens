<script lang="ts">
  import {
    elevationLabel,
    formatBaseAddress,
    formatBytes,
    formatTime,
    signatureStatusLabel,
    stateLabel,
    unavailableText,
    type ProcessKey,
    type RoadmapModel,
    type RoadmapNode,
    type SignatureInfo,
    type WhyTarget
  } from '../lib/types';
  import type { SidePanelTab } from '../lib/stores/roadmap.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    model: RoadmapModel;
    selectedNode: RoadmapNode | null;
    activeTab: SidePanelTab;
    signature: SignatureInfo | null;
    signatureLoading: boolean;
    signatureError: string | null;
    hideSensitive: boolean;
    maskSensitive: (value: string, kind: 'path' | 'command' | 'user') => string;
    onTabChange: (tab: SidePanelTab) => void;
    onClose: () => void;
    onRecenter: (key: ProcessKey, label: string) => void;
    onOpenWhy: (target: WhyTarget, el?: HTMLElement | null) => void;
    onVerifySignature: (key: ProcessKey) => void;
    onAnnounce: (msg: string) => void;
  }

  let {
    model,
    selectedNode,
    activeTab,
    signature,
    signatureLoading,
    signatureError,
    hideSensitive,
    maskSensitive,
    onTabChange,
    onClose,
    onRecenter,
    onOpenWhy,
    onVerifySignature,
    onAnnounce
  }: Props = $props();

  let filterText = $state('');
  let scrollTop = $state(0);
  let viewportHeight = $state(320);
  let listEl = $state<HTMLDivElement | null>(null);
  let copiedField = $state<string | null>(null);
  const ROW_H = 44;

  $effect(() => {
    void activeTab;
    filterText = '';
    scrollTop = 0;
    if (listEl) listEl.scrollTop = 0;
  });

  $effect(() => {
    const el = listEl;
    if (!el) return;
    const measure = () => {
      viewportHeight = el.clientHeight || 320;
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  });

  async function copyValue(label: string, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      copiedField = label;
      onAnnounce(`${label} copied.`);
      window.setTimeout(() => {
        if (copiedField === label) copiedField = null;
      }, 1600);
    } catch {
      onAnnounce(`Could not copy ${label}.`);
    }
  }

  let effectiveSignature = $derived(
    signature ??
      (model.launchFacts.signature?.status === 'available'
        ? model.launchFacts.signature.value
        : null)
  );

  interface ListRow {
    id: string;
    primary: string;
    secondary: string;
    key?: ProcessKey | null;
    recenterLabel?: string;
  }

  let activeRows = $derived.by<ListRow[]>(() => {
    const q = filterText.trim().toLowerCase();
    const match = (a: string, b: string) =>
      !q || a.toLowerCase().includes(q) || b.toLowerCase().includes(q);

    if (activeTab === 'modules') {
      return model.modulesHub.items
        .filter((m) => match(m.name, `${m.path} ${m.companyName ?? ''}`))
        .map((m, i) => ({
          id: `mod:${i}:${m.baseAddress}`,
          primary: `${m.name}${m.companyName ? ` · ${m.companyName}` : ''}`,
          secondary: `${formatBaseAddress(m.baseAddress)} · ${formatBytes(m.sizeBytes)} · ${maskSensitive(m.path, 'path')}`
        }));
    }
    if (activeTab === 'network') {
      return model.networkHub.items
        .filter((n) =>
          match(
            `${n.protocol} ${n.localAddr}:${n.localPort}`,
            `${n.remoteAddr ?? ''} ${n.state ?? ''}`
          )
        )
        .map((n, i) => ({
          id: `net:${i}`,
          primary: `${n.protocol.toUpperCase()}  ${n.localAddr}:${n.localPort}${n.remoteAddr ? ` → ${n.remoteAddr}:${n.remotePort}` : ''}`,
          secondary: n.state ?? 'UDP (connectionless — no remote state)'
        }));
    }
    if (activeTab === 'services') {
      return model.servicesHub.items
        .filter((s) => match(s.serviceName, `${s.displayName} ${s.state}`))
        .map((s) => ({
          id: `svc:${s.serviceName}`,
          primary: s.displayName || s.serviceName,
          secondary: `${s.serviceName} · ${s.state}${s.startType ? ` · ${s.startType}` : ''}`
        }));
    }
    if (activeTab === 'children') {
      const all = [...model.children, ...model.overflowChildren];
      return all
        .filter((c) => match(c.label, c.subtitle))
        .map((c) => ({
          id: c.id,
          primary: c.label,
          secondary: c.exitedAtMs ? `${c.subtitle} · Exited at ${formatTime(c.exitedAtMs)}` : c.subtitle,
          key: c.key,
          recenterLabel: c.label
        }));
    }
    return [];
  });

  let totalH = $derived(activeRows.length * ROW_H);
  let startIdx = $derived(Math.max(0, Math.floor(scrollTop / ROW_H) - 4));
  let endIdx = $derived(Math.min(activeRows.length, startIdx + Math.ceil(viewportHeight / ROW_H) + 8));
  let hubMeta = $derived(
    activeTab === 'modules'
      ? model.modulesHub
      : activeTab === 'network'
        ? model.networkHub
        : activeTab === 'services'
          ? model.servicesHub
          : null
  );
  let slice = $derived(
    activeRows.slice(startIdx, endIdx).map((item, offset) => ({
      item,
      idx: startIdx + offset
    }))
  );

  const tabs: { id: SidePanelTab; label: string; count?: number }[] = $derived([
    { id: 'selected', label: 'Details' },
    { id: 'children', label: 'Children', count: model.totalChildrenCount },
    { id: 'modules', label: 'Modules', count: model.modulesHub.count },
    { id: 'network', label: 'Network', count: model.networkHub.count },
    { id: 'services', label: 'Services', count: model.servicesHub.count }
  ]);
</script>

<aside class="sidepanel" aria-label="Process graph inspector">
  <div class="sidepanel-header">
    <strong style="font-size:var(--text-sm);">Inspector</strong>
    <button type="button" class="icon-btn" aria-label="Collapse inspector panel" onclick={onClose}>
      <Icon name="close" size={14} />
    </button>
  </div>

  <div class="sidepanel-tabs" role="tablist" aria-label="Inspector sections">
    {#each tabs as tab}
      <button
        type="button"
        role="tab"
        aria-selected={activeTab === tab.id}
        class={['side-tab', activeTab === tab.id && 'active']}
        onclick={() => onTabChange(tab.id)}
      >
        <span>{tab.label}</span>
        {#if tab.count !== undefined}
          <span class="num side-tab-count">{tab.count}</span>
        {/if}
      </button>
    {/each}
  </div>

  <div class="sidepanel-body">
    {#if activeTab === 'selected'}
      {#if selectedNode}
        <div class="detail-section">
          <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:8px;">
            <div style="min-width:0;">
              <h3 style="margin:0;font-size:var(--text-md);word-break:break-word;">
                {selectedNode.label}
              </h3>
              <div class="footnote num">{selectedNode.subtitle}</div>
            </div>
            {#if selectedNode.key && selectedNode.kind === 'process' && selectedNode.id !== model.focus.id}
              <button
                type="button"
                class="btn btn-sm btn-primary"
                onclick={() => onRecenter(selectedNode.key!, selectedNode.label)}
              >
                Focus
              </button>
            {/if}
          </div>

          <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;margin-top:6px;">
            <span
              class="state-chip {selectedNode.exitedAtMs
                ? 'exited'
                : selectedNode.state === 'reportedByWindows'
                  ? 'reported'
                  : selectedNode.state === 'inferred'
                    ? 'inferred'
                    : 'unavailable'}"
            >
              <Icon
                name={selectedNode.exitedAtMs
                  ? 'clock'
                  : selectedNode.state === 'reportedByWindows'
                    ? 'check'
                    : selectedNode.state === 'inferred'
                      ? 'help'
                      : 'lock'}
                size={11}
              />
              <span>
                {selectedNode.exitedAtMs
                  ? `Exited at ${formatTime(selectedNode.exitedAtMs)} — last seen`
                  : stateLabel(selectedNode.state, selectedNode.inference)}
              </span>
            </span>

            <button
              type="button"
              class="link-btn"
              style="font-size:var(--text-xs);"
              onclick={(e) =>
                onOpenWhy(
                  {
                    title: selectedNode.label,
                    subtitle: selectedNode.subtitle,
                    state: selectedNode.state,
                    inference: selectedNode.inference,
                    evidence: selectedNode.evidence,
                    exitedAtMs: selectedNode.exitedAtMs
                  },
                  e.currentTarget as HTMLElement
                )}
            >
              Why is this here?
            </button>
          </div>

          <p style="margin:8px 0 0;font-size:var(--text-sm);color:var(--color-ink-2);line-height:var(--leading-normal);">
            {selectedNode.evidence.note}
          </p>
        </div>

        <div class="detail-section">
          <h4 class="section-heading">Observation evidence</h4>
          <dl class="kv-list">
            <dt>Source</dt>
            <dd class="mono" style="font-size:var(--text-xs);">{selectedNode.evidence.source}</dd>
            <dt>Observed</dt>
            <dd class="num">{formatTime(selectedNode.evidence.observedAtMs)}</dd>
          </dl>
          <div class="why-limit">
            <strong>Limit:</strong> {selectedNode.evidence.limit}
          </div>
        </div>

        <!-- Full readable Launch facts for the focus process -->
        <div class="detail-section">
          <div class="section-heading">
            <span>Launch facts ({model.focus.label})</span>
            {#if !effectiveSignature && model.focus.key}
              <button
                type="button"
                class="btn btn-sm"
                disabled={signatureLoading || model.focus.access !== 'accessible'}
                onclick={() => onVerifySignature(model.focus.key!)}
              >
                <span>{signatureLoading ? 'Checking…' : 'Verify sig'}</span>
              </button>
            {/if}
          </div>

          <dl class="kv-list">
            <dt>User</dt>
            <dd>
              {#if model.launchFacts.user.status === 'available'}
                {maskSensitive(model.launchFacts.user.value, 'user')}
              {:else}
                <span class="cell-muted">{unavailableText(model.launchFacts.user.value)}</span>
              {/if}
            </dd>
            <dt>Elevation</dt>
            <dd>
              {#if model.launchFacts.elevation.status === 'available'}
                {elevationLabel(model.launchFacts.elevation.value)}
              {:else}
                <span class="cell-muted">{unavailableText(model.launchFacts.elevation.value)}</span>
              {/if}
            </dd>
            <dt>Path</dt>
            <dd>
              {#if model.launchFacts.imagePath.status === 'available'}
                <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:6px;">
                  <span class="mono" style="font-size:var(--text-xs);">
                    {maskSensitive(model.launchFacts.imagePath.value, 'path')}
                  </span>
                  {#if !hideSensitive}
                    <button
                      type="button"
                      class="icon-btn"
                      style="width:20px;height:20px;flex:0 0 20px;"
                      title="Copy executable path"
                      aria-label="Copy executable path"
                      onclick={() =>
                        copyValue(
                          'Path',
                          model.launchFacts.imagePath.status === 'available'
                            ? model.launchFacts.imagePath.value
                            : ''
                        )}
                    >
                      <Icon name={copiedField === 'Path' ? 'check' : 'copy'} size={11} />
                    </button>
                  {/if}
                </div>
              {:else}
                <span class="cell-muted">{unavailableText(model.launchFacts.imagePath.value)}</span>
              {/if}
            </dd>
            <dt>Signature</dt>
            <dd>
              {#if signatureError}
                <span style="color:var(--color-danger);font-size:var(--text-xs);">{signatureError}</span>
              {:else if effectiveSignature}
                <span class="state-chip {effectiveSignature.status === 'embeddedVerified' ? 'reported' : effectiveSignature.status === 'invalid' ? 'danger' : 'unavailable'}">
                  <Icon name={effectiveSignature.status === 'embeddedVerified' ? 'check' : 'lock'} size={10} />
                  <span>
                    {signatureStatusLabel(effectiveSignature.status)}
                    {#if effectiveSignature.signer.status === 'available'} — {effectiveSignature.signer.value}{/if}
                  </span>
                </span>
              {:else}
                <span class="cell-muted">Not checked yet (offline cache-only)</span>
              {/if}
            </dd>
          </dl>

          {#if model.launchFacts.commandLine.status === 'available'}
            <div style="margin-top:6px;">
              <div class="section-heading" style="margin-bottom:4px;">
                <span>Command line</span>
                {#if !hideSensitive}
                  <button
                    type="button"
                    class="btn btn-ghost btn-sm"
                    onclick={() =>
                      copyValue(
                        'Command line',
                        model.launchFacts.commandLine.status === 'available'
                          ? model.launchFacts.commandLine.value
                          : ''
                      )}
                  >
                    <Icon name={copiedField === 'Command line' ? 'check' : 'copy'} size={11} />
                    <span>{copiedField === 'Command line' ? 'Copied' : 'Copy'}</span>
                  </button>
                {/if}
              </div>
              <div class="code-block">{maskSensitive(model.launchFacts.commandLine.value, 'command')}</div>
            </div>
          {/if}
        </div>

        <div class="detail-section" style="border-bottom:0;">
          <h4 class="section-heading">Global limits</h4>
          <ul style="margin:0;padding-left:16px;display:flex;flex-direction:column;gap:4px;">
            {#each model.limits as lim}
              <li class="footnote">{lim}</li>
            {/each}
          </ul>
        </div>
      {:else}
        <div class="state-card">
          <p>Select any card on the graph to inspect its facts and evidence.</p>
        </div>
      {/if}
    {:else}
      <div style="padding:10px 12px;border-bottom:1px solid var(--color-rule);display:flex;flex-direction:column;gap:8px;">
        <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
          <span class="footnote num">
            {#if hubMeta}
              Checked {formatTime(hubMeta.checkedAtMs)}
            {:else}
              {model.totalChildrenCount} children observed
            {/if}
          </span>
          {#if hubMeta}
            <button
              type="button"
              class="link-btn"
              style="font-size:var(--text-xs);"
              onclick={(e) =>
                onOpenWhy(
                  {
                    title: `${hubMeta.label} (${hubMeta.count})`,
                    subtitle: `Checked ${formatTime(hubMeta.checkedAtMs)}`,
                    state: hubMeta.state === 'notVisible' ? 'unavailable' : hubMeta.edgeState,
                    inference: null,
                    evidence: hubMeta.evidence
                  },
                  e.currentTarget as HTMLElement
                )}
            >
              Why?
            </button>
          {/if}
        </div>

        {#if hubMeta && hubMeta.kind === 'services' && hubMeta.count > 1}
          <div class="footnote" style="color:var(--color-inferred);">
            {hubMeta.count} services share this process.
          </div>
        {/if}

        <div class="search-wrap">
          <span class="search-icon"><Icon name="search" size={13} /></span>
          <input
            type="text"
            class="input"
            style="height:28px;"
            placeholder="Filter {activeTab}…"
            aria-label="Filter {activeTab}"
            value={filterText}
            oninput={(e) => (filterText = (e.currentTarget as HTMLInputElement).value)}
          />
          {#if filterText}
            <button
              type="button"
              class="search-clear"
              aria-label="Clear filter"
              onclick={() => (filterText = '')}
            >
              <Icon name="close" size={12} />
            </button>
          {/if}
        </div>
      </div>

      {#if hubMeta && hubMeta.state === 'notVisible'}
        <div class="state-card">
          <Icon name="lock" size={22} />
          <h3>{hubMeta.unavailableReason ? unavailableText(hubMeta.unavailableReason) : 'Not visible'}</h3>
          <p>{hubMeta.evidence.note}</p>
        </div>
      {:else if activeRows.length === 0}
        <div class="state-card">
          <p>
            {#if filterText}
              No items match “{filterText}”.
            {:else if hubMeta}
              None observed (checked {formatTime(hubMeta.checkedAtMs)}).
            {:else}
              No child processes observed since {formatTime(model.monitoringStartedAtMs)}.
            {/if}
          </p>
        </div>
      {:else}
        <div
          bind:this={listEl}
          class="mini-table-scroll"
          onscroll={(e) => {
            scrollTop = (e.currentTarget as HTMLDivElement).scrollTop;
          }}
        >
          <div class="table-spacer" style="height:{totalH}px;">
            {#each slice as entry (entry.item.id)}
              <div
                class="mini-row"
                style="transform:translateY({entry.idx * ROW_H}px);flex-direction:row;align-items:center;justify-content:space-between;gap:8px;"
              >
                <div style="min-width:0;display:flex;flex-direction:column;">
                  <span class="mini-row-primary" title={entry.item.primary}>{entry.item.primary}</span>
                  <span class="mini-row-secondary" title={entry.item.secondary}>{entry.item.secondary}</span>
                </div>
                {#if entry.item.key && entry.item.recenterLabel}
                  <button
                    type="button"
                    class="btn btn-sm"
                    onclick={() => onRecenter(entry.item.key!, entry.item.recenterLabel!)}
                  >
                    Focus
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {/if}
  </div>
</aside>
