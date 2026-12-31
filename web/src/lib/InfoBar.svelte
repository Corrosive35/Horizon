<script lang="ts">
  import type { LiveData, Usage } from './api';
  import { formatBytes, formatPercent } from './format';
  import { t } from './i18n';
  import { formatDegrees } from './units.svelte';
  import WeatherIcon from './WeatherIcon.svelte';

  let {
    live,
    place,
    onweather,
    onforecast,
  }: { live: LiveData; place?: string; onweather?: () => void; onforecast: () => void } = $props();

  const share = (u: Usage) => (u.total > 0 ? (u.used / u.total) * 100 : 0);

  const meters = $derived.by(() => {
    const r = live.resources;
    if (!r) return [];
    const list: { label: string; value: number; detail: string }[] = [];
    if (r.cpu !== undefined) list.push({ label: t.cpu, value: r.cpu, detail: formatPercent(r.cpu) });
    for (const [label, usage] of [
      [t.memory, r.memory],
      [t.disk, r.disk],
    ] as const) {
      if (usage) list.push({ label, value: share(usage), detail: `${formatBytes(usage.used)} / ${formatBytes(usage.total)}` });
    }
    return list;
  });
  const uptime = $derived(
    live.resources?.uptime_s !== undefined ? t.uptime(Math.floor(live.resources.uptime_s / 86400)) : undefined,
  );
</script>

{#snippet weather(w: NonNullable<LiveData['weather']>)}
  <WeatherIcon code={w.code} day={w.is_day} />
  <span class="temp">{formatDegrees(w.temperature)}</span>
  <span class="meta"><strong>{w.place}</strong><small>{t.weatherRange(formatDegrees(w.min), formatDegrees(w.max))}</small></span>
{/snippet}

{#if live.weather || meters.length || onweather}
  <div class="info">
    {#if live.weather && onweather}
      <button class="chip editable" type="button" title={t.weatherChange} onclick={onweather}>
        {@render weather(live.weather)}
      </button>
    {:else if live.weather}
      <button class="chip" type="button" title={t.weatherDetails} onclick={onforecast}>{@render weather(live.weather)}</button>
    {:else if onweather}
      <button class="chip add" type="button" title={place ? t.weatherChange : undefined} onclick={onweather}
        >{place ?? `+ ${t.weatherAdd}`}</button
      >
    {/if}
    {#each meters as m (m.label)}
      <div class="chip meter" title={uptime ? `${m.detail} · ${uptime}` : m.detail}>
        <span class="meta"><small>{m.label}</small><strong>{formatPercent(m.value)}</strong></span>
        <span class="bar" class:high={m.value >= 90} aria-hidden="true"><span style:width="{Math.min(m.value, 100)}%"></span></span>
      </div>
    {/each}
  </div>
{/if}

<style>
  .info {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 10px;
    margin-top: 18px;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: color-mix(in srgb, var(--surface) 80%, transparent);
  }
  button.chip {
    font: inherit;
    color: inherit;
    cursor: pointer;
  }
  .chip.editable,
  .chip.add {
    border-style: dashed;
    border-color: var(--accent);
  }
  .chip.add {
    color: var(--accent);
    font-weight: 600;
  }
  button.chip:hover,
  button.chip:focus-visible {
    background: var(--accent-soft);
  }
  .temp {
    font-size: 1.25rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .meta {
    display: grid;
    text-align: left;
    line-height: 1.2;
  }
  .meta small {
    color: var(--muted);
    font-size: 0.75rem;
  }
  .meta strong {
    font-variant-numeric: tabular-nums;
  }
  .meter {
    min-width: 132px;
  }
  .bar {
    flex: 1;
    min-width: 48px;
    height: 6px;
    border-radius: 999px;
    background: var(--surface-2);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
  }
  .bar.high span {
    background: var(--danger);
  }
</style>
