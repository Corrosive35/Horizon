<script lang="ts">
  import type { Tile, TileLive } from './api';
  import { problemText } from './format';
  import { daysUntil, formatDay, formatWhen, parseDate } from './rows';
  import TileRows from './TileRows.svelte';
  import TileStats from './TileStats.svelte';
  import { t } from './i18n';

  let { tile, live, admin, full }: { tile: Tile; live: TileLive | undefined; admin: boolean; full: boolean } = $props();

  const widget = $derived(live?.widgets?.[0]);
  const rows = $derived(widget?.rows ?? []);
  const days = $derived.by(() => {
    const date = tile.app_id === 'countdown' ? parseDate(rows[0]?.at) : null;
    return date && daysUntil(date);
  });

  // Les adresses web d'une note deviennent des liens ; tout le reste est affiché tel quel, jamais interprété.
  const parts = $derived((widget?.text ?? '').split(/(https?:\/\/[^\s<>"']+)/));

  const COLORS: Record<string, string> = { blue: '#2f6bff', white: '#f4f4f0', red: '#d92d20' };
</script>

{#snippet tempo(label: string, color: string)}
  <span class="tempo">
    <span class="swatch" style:background={COLORS[color] ?? 'transparent'} aria-hidden="true"></span>
    <span><small>{label}</small> {t.tempoColors[color] ?? color}</span>
  </span>
{/snippet}

{#if !widget}
  <span class="muted">{t.loading}</span>
{:else if widget.error}
  <span class="problem">{admin ? problemText(widget.error.error, widget.error.http) : t.dataUnavailable}</span>
{:else if tile.app_id === 'note'}
  <p class="note">
    {#each parts as part, i (i)}{#if i % 2}<a href={part} target="_blank" rel="noopener noreferrer">{part}</a
        >{:else}{part}{/if}{/each}
  </p>
{:else if tile.app_id === 'countdown'}
  {#if days !== null && days > 0}
    <p class="countdown"><strong>{days}</strong> {t.countdown(days)}</p>
  {:else if days === 0}
    <p class="countdown"><strong>{t.countdownToday}</strong></p>
  {:else if days !== null}
    <p class="muted">{t.countdownPast(-days)}</p>
  {/if}
{:else if tile.app_id === 'day-info'}
  <ul>
    {#each rows as row (row.kind)}
      {@const start = parseDate(row.at)}
      {@const end = parseDate(row.until)}
      <li>
        {#if row.kind === 'tempo'}
          <span class="colors">
            {@render tempo(t.tempoToday, row.title)}
            {@render tempo(t.tempoTomorrow, row.detail ?? 'unknown')}
          </span>
        {:else if row.kind === 'school' && start && end && daysUntil(start) <= 0}
          {t.holidaysNow(row.title, formatDay(end))}
        {:else if row.kind === 'school' && start}
          {t.holidaysNext(row.title, formatDay(start))}
        {:else if start}
          {row.title} <span class="muted">· {daysUntil(start) < 7 ? formatWhen(start, true) : formatDay(start)}</span>
        {/if}
      </li>
    {/each}
  </ul>
{:else if tile.app_id === 'json-api'}
  <TileStats {live} {admin} />
{:else}
  <TileRows tile={tile.id} {widget} app={tile.app_id} {full} />
{/if}

<style>
  p,
  ul {
    margin: 0;
  }
  .note {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 0.9rem;
    line-height: 1.45;
  }
  .note a {
    color: var(--accent);
  }
  .countdown {
    font-size: 0.95rem;
    color: var(--muted);
  }
  .countdown strong {
    color: var(--text);
    font-size: 1.5rem;
    font-variant-numeric: tabular-nums;
  }
  ul {
    display: grid;
    gap: 6px;
    padding: 0;
    list-style: none;
    font-size: 0.88rem;
  }
  .colors {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
  }
  .tempo {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
  .tempo small {
    color: var(--muted);
  }
  .swatch {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 1px solid var(--muted);
  }
  .muted {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .problem {
    color: var(--danger);
    font-size: 0.82rem;
  }
</style>
