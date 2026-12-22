<script lang="ts">
  import {
    elevationLabel,
    formatBytes,
    formatCpu,
    formatDateTime,
    formatTime,
    signatureStatusLabel,
    stateLabel,
    unavailableText,
    type ProcessKey,
    type ProcessRecord,
    type QuickDetail,
    type SignatureInfo,
    type WhyTarget
  } from '../lib/types';
  import Icon from './Icon.svelte';

  interface Props {
    record: ProcessRecord | null;
    detail: QuickDetail | null;
    detailLoading: boolean;
    detailError: string | null;
    signature: SignatureInfo | null;
    signatureLoading: boolean;
    signatureError: string | null;
    exitedAtMs: number | null;
    hideSensitive: boolean;
    maskSensitive: (value: string, kind: 'path' | 'command' | 'user') => string;
    onOpenRoadmap: (proc: ProcessRecord) => void;
    onToggleHideSensitive: () => void;
    onVerifySignature: () => void;
    onSelectParent: (key: ProcessKey) => void;
    onOpenWhy: (target: WhyTarget, el?: HTMLElement | null) => void;
    onRetryDetail: () => void;
    onAnnounce: (msg: string) => void;
  }

  let {
    record,
    detail,
    detailLoading,
    detailError,
    signature,
    signatureLoading,
    signatureError,
    exitedAtMs,
    hideSensitive,
    maskSensitive,
    onOpenRoadmap,
    onToggleHideSensitive,
    onVerifySignature,
    onSelectParent,
    onOpenWhy,
    onRetryDetail,
    onAnnounce
  }: Props = $props();

  let parentLink = $derived(detail?.parentLink ?? null);
  let shownImagePath = $derived(
    detail?.imagePath.status === 'available'
      ? maskSensitive(detail.imagePath.value, 'path')
      : ''
  );
  let fileMeta = $derived(
    detail?.fileMetadata.status === 'available' ? detail.fileMetadata.value : null
  );

  let copiedField = $state<string | null>(null);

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
</script>

<aside class="detail-pane" aria-label="Selected process details">
  {#if !record}
    <div class="state-card" style="flex:1;">
      <Icon name="map" size={26} />
      <h3>Select a process</h3>
      <p>Choose any row in the list to inspect quick facts, parent evidence, and open its Relationship Roadmap.</p>
    </div>
  {:else}
    {#if exitedAtMs !== null}
      <div class="banner banner-historical" role="status">
        <span>
          <strong>{record.name}</strong> exited at <span class="num">{formatTime(exitedAtMs)}</span>. Showing last observed values.
        </span>
      </div>
    {/if}

    <div class="detail-header">
      <div class="detail-title-row">
        <div style="min-width:0;">
          <h2 class="detail-name">{record.name}</h2>
          <div class="detail-subtitle num">
            <span>PID {record.key.pid}</span>
            <span>·</span>
            <span>Started {formatDateTime(record.key.creationTimeMs)}</span>
          </div>
        </div>
        <button
          type="button"
          class={['icon-btn', hideSensitive && 'active']}
          aria-pressed={hideSensitive}
          title={hideSensitive ? 'Show sensitive values' : 'Hide sensitive values'}
          aria-label={hideSensitive ? 'Show sensitive values' : 'Hide sensitive values'}
          onclick={onToggleHideSensitive}
        >
          <Icon name={hideSensitive ? 'eye-off' : 'eye'} size={15} />
        </button>
      </div>

      <div class="detail-actions">
        <button
          type="button"
          class="btn btn-primary"
          onclick={() => onOpenRoadmap(record)}
        >
          <Icon name="map" size={14} />
          <span>Open Roadmap</span>
          <Icon name="arrow-right" size={13} />
        </button>
      </div>
    </div>

    <div class="detail-section">
      <div class="metric-grid">
        <div class="metric-card">
          <div class="metric-label">CPU</div>
          <div class="metric-value num">
            {record.cpuPercent.status === 'available' ? formatCpu(record.cpuPercent.value) : '—'}
          </div>
        </div>
        <div class="metric-card">
          <div class="metric-label">Private WS</div>
          <div class="metric-value num">
            {record.privateWorkingSetBytes.status === 'available'
              ? formatBytes(record.privateWorkingSetBytes.value)
              : '—'}
          </div>
        </div>
        <div class="metric-card">
          <div class="metric-label">Commit</div>
          <div class="metric-value num">
            {detail?.commitBytes.status === 'available'
              ? formatBytes(detail.commitBytes.value)
              : '—'}
          </div>
        </div>
      </div>
    </div>

    {#if detailLoading && !detail}
      <div class="detail-section">
        <div class="skeleton-bar" style="width:60%;"></div>
        <div class="skeleton-bar" style="width:90%;"></div>
        <div class="skeleton-bar" style="width:75%;"></div>
      </div>
    {:else if detailError && !detail}
      <div class="detail-section">
        <p class="footnote" style="color:var(--color-danger);">{detailError}</p>
        <button type="button" class="btn btn-sm" onclick={onRetryDetail}>Try again</button>
      </div>
    {:else if detail}
      <div class="detail-section">
        <h3 class="section-heading">Identity &amp; origin</h3>
        <dl class="kv-list">
          <dt>Parent</dt>
          <dd>
            {#if parentLink}
              <div style="display:flex;flex-direction:column;gap:4px;">
                <div>
                  {#if parentLink.parentKey && parentLink.parentName}
                    <button
                      type="button"
                      class="link-btn"
                      onclick={() => onSelectParent(parentLink.parentKey!)}
                    >
                      {parentLink.parentName} <span class="num">({parentLink.reportedPpid})</span>
                    </button>
                  {:else}
                    <span class="num">PID {parentLink.reportedPpid}</span>
                  {/if}
                </div>
                <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                  <span class="state-chip {parentLink.state === 'reportedByWindows' ? 'reported' : parentLink.state === 'inferred' ? 'inferred' : 'unavailable'}">
                    <Icon name={parentLink.state === 'reportedByWindows' ? 'check' : 'help'} size={11} />
                    <span>{stateLabel(parentLink.state, parentLink.inference)}</span>
                  </span>
                  <button
                    type="button"
                    class="link-btn"
                    style="font-size:var(--text-xs);"
                    onclick={(e) =>
                      onOpenWhy(
                        {
                          title: `Parent link for ${record.name}`,
                          subtitle: `Reported PPID ${parentLink.reportedPpid}`,
                          state: parentLink.state,
                          inference: parentLink.inference,
                          evidence: parentLink.evidence
                        },
                        e.currentTarget as HTMLElement
                      )}
                  >
                    Why?
                  </button>
                </div>
              </div>
            {:else}
              <span class="cell-muted">None (root process)</span>
            {/if}
          </dd>

          <dt>User</dt>
          <dd>
            {#if detail.user.status === 'available'}
              {maskSensitive(detail.user.value, 'user')}
            {:else}
              <span class="cell-muted">{unavailableText(detail.user.value)}</span>
            {/if}
          </dd>

          <dt>Elevation</dt>
          <dd>
            {#if detail.elevation.status === 'available'}
              {elevationLabel(detail.elevation.value)}
            {:else}
              <span class="cell-muted">{unavailableText(detail.elevation.value)}</span>
            {/if}
          </dd>

          <dt>Session</dt>
          <dd class="num">
            {#if detail.sessionId.status === 'available'}
              {detail.sessionId.value}
            {:else}
              <span class="cell-muted">—</span>
            {/if}
          </dd>

          <dt>Image path</dt>
          <dd>
            {#if detail.imagePath.status === 'available'}
              <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:6px;">
                <span class="mono" style="font-size:var(--text-xs);">{shownImagePath}</span>
                {#if !hideSensitive}
                  <button
                    type="button"
                    class="icon-btn"
                    style="width:22px;height:22px;flex:0 0 22px;"
                    title="Copy image path"
                    aria-label="Copy image path"
                    onclick={() => copyValue('Image path', detail.imagePath.status === 'available' ? detail.imagePath.value : '')}
                  >
                    <Icon name={copiedField === 'Image path' ? 'check' : 'copy'} size={12} />
                  </button>
                {/if}
              </div>
            {:else}
              <span class="cell-muted">{unavailableText(detail.imagePath.value)}</span>
            {/if}
          </dd>
        </dl>
      </div>

      <div class="detail-section">
        <div class="section-heading">
          <span>Command line</span>
          {#if detail.commandLine.status === 'available' && !hideSensitive}
            <button
              type="button"
              class="btn btn-ghost btn-sm"
              onclick={() =>
                copyValue(
                  'Command line',
                  detail.commandLine.status === 'available' ? detail.commandLine.value : ''
                )}
            >
              <Icon name={copiedField === 'Command line' ? 'check' : 'copy'} size={12} />
              <span>{copiedField === 'Command line' ? 'Copied' : 'Copy'}</span>
            </button>
          {/if}
        </div>
        {#if detail.commandLine.status === 'available'}
          <div class="code-block">{maskSensitive(detail.commandLine.value, 'command')}</div>
          <p class="footnote">Best effort from process memory; a process can alter its own command line string.</p>
        {:else}
          <div class="footnote">{unavailableText(detail.commandLine.value)}</div>
        {/if}
      </div>

      <div class="detail-section">
        <div class="section-heading">
          <span>Signature (offline)</span>
          {#if !signature}
            <button
              type="button"
              class="btn btn-sm"
              disabled={signatureLoading || record.access !== 'accessible'}
              onclick={onVerifySignature}
            >
              <span>{signatureLoading ? 'Checking…' : 'Verify'}</span>
            </button>
          {/if}
        </div>

        {#if signatureError}
          <p class="footnote" style="color:var(--color-danger);">{signatureError}</p>
          <button type="button" class="btn btn-sm" onclick={onVerifySignature}>Try again</button>
        {:else if signature}
          <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
            <span
              class="state-chip {signature.status === 'embeddedVerified'
                ? 'reported'
                : signature.status === 'invalid'
                  ? 'danger'
                  : 'unavailable'}"
            >
              <Icon name={signature.status === 'embeddedVerified' ? 'check' : 'lock'} size={11} />
              <span>
                {signatureStatusLabel(signature.status)}
                {#if signature.signer.status === 'available'}— {signature.signer.value}{/if}
              </span>
            </span>
          </div>
          <p class="footnote">{signature.note}</p>
        {:else}
          <p class="footnote">
            Checks embedded Authenticode signatures offline using cached certificates only.
          </p>
        {/if}

        <div style="margin-top:6px;">
          <div class="section-heading" style="margin-bottom:4px;">
            <span>File metadata (unverified)</span>
          </div>
          {#if fileMeta}
            <dl class="kv-list">
              <dt>Company</dt>
              <dd>{fileMeta.companyName ?? '—'}</dd>
              <dt>Product</dt>
              <dd>{fileMeta.productName ?? '—'}</dd>
              <dt>Version</dt>
              <dd class="num">{fileMeta.fileVersion ?? '—'}</dd>
            </dl>
          {:else if detail.fileMetadata.status === 'unavailable'}
            <p class="footnote">{unavailableText(detail.fileMetadata.value)}</p>
          {/if}
        </div>
      </div>

      <div class="detail-section" style="border-bottom:0;">
        <p class="footnote">
          Modules, network endpoints, and hosted services are loaded on demand in the <strong>Roadmap</strong> view to keep live monitoring lightweight.
        </p>
      </div>
    {/if}
  {/if}
</aside>
