<script lang="ts">
  import {
    formatTime,
    stateLabel,
    unavailableText,
    type ProcessKey,
    type RoadmapModel,
    type WhyTarget
  } from '../lib/types';
  import type { LayoutFilters } from '../lib/roadmap/layout';
  import Icon from './Icon.svelte';

  interface Props {
    model: RoadmapModel;
    filters: LayoutFilters;
    onRecenter: (key: ProcessKey, label: string) => void;
    onSelectNode: (id: string) => void;
    onOpenWhy: (target: WhyTarget, el?: HTMLElement | null) => void;
    onExtendAncestors: () => void;
    onRestoreFilter: (key: keyof LayoutFilters) => void;
    onOpenHubTab: (tab: 'children' | 'modules' | 'network' | 'services') => void;
  }

  let {
    model,
    filters,
    onRecenter,
    onSelectNode,
    onOpenWhy,
    onExtendAncestors,
    onRestoreFilter,
    onOpenHubTab
  }: Props = $props();

  function chipClass(state: RoadmapModel['focus']['state'], exitedAtMs: number | null): string {
    if (exitedAtMs) return 'exited';
    if (state === 'reportedByWindows') return 'reported';
    if (state === 'inferred') return 'inferred';
    return 'unavailable';
  }
</script>

<div class="list-view" role="region" aria-label="Accessible process graph outline">
  <!-- Focus -->
  <section class="region-card" aria-labelledby="lv-focus">
    <div class="region-card-header">
      <h3 id="lv-focus" class="region-card-title">
        <Icon name="center" size={14} />
        <span>Focus process</span>
      </h3>
      <span class="state-chip {chipClass(model.focus.state, model.focus.exitedAtMs)}">
        <Icon name={model.focus.exitedAtMs ? 'clock' : 'check'} size={11} />
        <span>
          {model.focus.exitedAtMs
            ? `Exited at ${formatTime(model.focus.exitedAtMs)} — last seen`
            : 'Focus'}
        </span>
      </span>
    </div>
    <ul class="region-list">
      <li class="region-list-item">
        <div class="region-item-main">
          <strong>{model.focus.label}</strong>
          <span class="footnote num">{model.focus.subtitle}</span>
        </div>
        <div class="region-item-actions">
          <button
            type="button"
            class="btn btn-sm"
            onclick={(e) =>
              onOpenWhy(
                {
                  title: model.focus.label,
                  subtitle: model.focus.subtitle,
                  state: model.focus.state,
                  inference: model.focus.inference,
                  evidence: model.focus.evidence,
                  exitedAtMs: model.focus.exitedAtMs
                },
                e.currentTarget as HTMLElement
              )}
          >
            Why?
          </button>
        </div>
      </li>
    </ul>
  </section>

  <!-- Origin / Ancestors -->
  <section class="region-card" aria-labelledby="lv-origin">
    <div class="region-card-header">
      <h3 id="lv-origin" class="region-card-title">
        <Icon name="arrow-up" size={14} />
        <span>Origin (ancestors)</span>
        <span class="pill num" style="height:18px;">{model.ancestors.length}</span>
      </h3>
      {#if model.canExtendAncestors}
        <button type="button" class="btn btn-sm" onclick={onExtendAncestors}>
          Show more ancestors
        </button>
      {/if}
    </div>
    {#if model.ancestors.length === 0}
      <div style="padding:12px 14px;" class="footnote">
        No reported parent process (root process).
      </div>
    {:else}
      <ul class="region-list">
        {#each model.ancestors as anc (anc.id)}
          <li class="region-list-item">
            <div class="region-item-main">
              <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
                <strong>{anc.label}</strong>
                <span class="state-chip {chipClass(anc.state, anc.exitedAtMs)}">
                  <Icon
                    name={anc.exitedAtMs ? 'clock' : anc.state === 'reportedByWindows' ? 'check' : 'help'}
                    size={11}
                  />
                  <span>{stateLabel(anc.state, anc.inference)}</span>
                </span>
              </div>
              <span class="footnote num">{anc.subtitle}</span>
            </div>
            <div class="region-item-actions">
              {#if anc.key && anc.kind === 'process'}
                <button type="button" class="btn btn-sm" onclick={() => onRecenter(anc.key!, anc.label)}>
                  Focus
                </button>
              {/if}
              <button
                type="button"
                class="btn btn-sm"
                onclick={(e) =>
                  onOpenWhy(
                    {
                      title: anc.label,
                      subtitle: anc.subtitle,
                      state: anc.state,
                      inference: anc.inference,
                      evidence: anc.evidence,
                      exitedAtMs: anc.exitedAtMs
                    },
                    e.currentTarget as HTMLElement
                  )}
              >
                Why?
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <!-- Children -->
  <section class="region-card" aria-labelledby="lv-children">
    <div class="region-card-header">
      <h3 id="lv-children" class="region-card-title">
        <Icon name="map" size={14} />
        <span>Children</span>
        <span class="pill num" style="height:18px;">{model.totalChildrenCount}</span>
      </h3>
      {#if !filters.children}
        <button type="button" class="btn btn-sm" onclick={() => onRestoreFilter('children')}>
          Hidden by filter — show
        </button>
      {:else if model.overflowChildren.length > 0}
        <button type="button" class="btn btn-sm" onclick={() => onOpenHubTab('children')}>
          Reveal all {model.totalChildrenCount}
        </button>
      {/if}
    </div>
    {#if !filters.children}
      <div style="padding:12px 14px;" class="footnote">Hidden by filter.</div>
    {:else if model.totalChildrenCount === 0}
      <div style="padding:12px 14px;" class="footnote">
        None observed since <span class="num">{formatTime(model.monitoringStartedAtMs)}</span> (monitoring started).
      </div>
    {:else}
      <ul class="region-list">
        {#each model.children as child (child.id)}
          <li class="region-list-item">
            <div class="region-item-main">
              <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
                <strong>{child.label}</strong>
                <span class="state-chip {chipClass(child.state, child.exitedAtMs)}">
                  <Icon name={child.exitedAtMs ? 'clock' : 'check'} size={11} />
                  <span>
                    {child.exitedAtMs
                      ? `Exited at ${formatTime(child.exitedAtMs)}`
                      : 'Reported child'}
                  </span>
                </span>
              </div>
              <span class="footnote num">{child.subtitle}</span>
            </div>
            <div class="region-item-actions">
              {#if child.key}
                <button type="button" class="btn btn-sm" onclick={() => onRecenter(child.key!, child.label)}>
                  Focus
                </button>
              {/if}
              <button
                type="button"
                class="btn btn-sm"
                onclick={(e) =>
                  onOpenWhy(
                    {
                      title: child.label,
                      subtitle: child.subtitle,
                      state: child.state,
                      inference: child.inference,
                      evidence: child.evidence,
                      exitedAtMs: child.exitedAtMs
                    },
                    e.currentTarget as HTMLElement
                  )}
              >
                Why?
              </button>
            </div>
          </li>
        {/each}
      </ul>
      {#if model.overflowChildren.length > 0}
        <div style="padding:8px 14px;border-top:1px solid var(--color-rule);" class="footnote">
          +{model.overflowChildren.length} more children available in the Inspector panel.
        </div>
      {/if}
    {/if}
  </section>

  <!-- Hubs -->
  {#each [
    { hub: model.modulesHub, key: 'modules' as const, icon: 'layers' as const },
    { hub: model.networkHub, key: 'network' as const, icon: 'globe' as const },
    { hub: model.servicesHub, key: 'services' as const, icon: 'server' as const }
  ] as { hub, key, icon } (hub.id)}
    <section class="region-card" aria-labelledby="lv-{hub.kind}">
      <div class="region-card-header">
        <h3 id="lv-{hub.kind}" class="region-card-title">
          <Icon name={icon} size={14} />
          <span>{hub.label}</span>
          <span class="pill num" style="height:18px;">{hub.count}</span>
        </h3>
        <div class="region-item-actions">
          {#if !filters[key]}
            <button type="button" class="btn btn-sm" onclick={() => onRestoreFilter(key)}>
              Hidden by filter — show
            </button>
          {:else}
            <span class="footnote num">Checked {formatTime(hub.checkedAtMs)}</span>
            <button
              type="button"
              class="btn btn-sm"
              onclick={() => {
                onSelectNode(hub.id);
                onOpenHubTab(key);
              }}
            >
              Inspect list
            </button>
            <button
              type="button"
              class="btn btn-sm"
              onclick={(e) =>
                onOpenWhy(
                  {
                    title: `${hub.label} (${hub.count})`,
                    subtitle: `Checked ${formatTime(hub.checkedAtMs)}`,
                    state: hub.state === 'notVisible' ? 'unavailable' : hub.edgeState,
                    inference: null,
                    evidence: hub.evidence
                  },
                  e.currentTarget as HTMLElement
                )}
            >
              Why?
            </button>
          {/if}
        </div>
      </div>
      <div style="padding:10px 14px;" class="footnote">
        {#if !filters[key]}
          Hidden by filter.
        {:else if hub.state === 'notVisible'}
          {hub.unavailableReason ? unavailableText(hub.unavailableReason) : 'Not visible'}
        {:else if hub.state === 'noneObserved'}
          None observed (checked <span class="num">{formatTime(hub.checkedAtMs)}</span>).
        {:else}
          Observed <span class="num">{hub.count}</span> item{hub.count === 1 ? '' : 's'} at <span class="num">{formatTime(hub.checkedAtMs)}</span>.
        {/if}
      </div>
    </section>
  {/each}

  <!-- Limits -->
  <section class="region-card" aria-labelledby="lv-limits">
    <div class="region-card-header">
      <h3 id="lv-limits" class="region-card-title">
        <Icon name="info" size={14} />
        <span>Observation limits</span>
      </h3>
    </div>
    <ul class="region-list">
      {#each model.limits as line}
        <li class="region-list-item footnote">{line}</li>
      {/each}
    </ul>
  </section>
</div>
