<script lang="ts">
  import type { WidgetLive } from './api';
  import { formatAgo, formatWhen, newest, parseDate, upcoming, type DatedRow } from './rows';
  import { formatPercent } from './format';
  import { t } from './i18n';

  let { tile, widget, app, full }: { tile: number; widget: WidgetLive; app: string | null; full: boolean } = $props();

  // En hauteur automatique, une longue liste ferait une tuile démesurée ; agrandie, la tuile montre tout et défile.
  const SHOWN = 5;

  type Kind = 'sessions' | 'downloads' | 'articles' | 'plain' | 'dates';

  const kind = $derived.by((): Kind => {
    if (app === 'rss') return 'articles';
    if (app === 'agenda') return 'dates';
    if (widget.id === 'sessions' || widget.id === 'downloads') return widget.id;
    return widget.id === 'upcoming' || widget.id === 'tasks' ? 'dates' : 'plain';
  });
  const dated = $derived.by((): DatedRow[] => {
    const rows = widget.rows ?? [];
    if (kind === 'articles') return newest(rows);
    // Une tâche en retard reste à faire : seuls les événements passés disparaissent.
    if (kind === 'dates' && widget.id !== 'tasks') return upcoming(rows);
    return rows.map((row) => ({ row, date: parseDate(row.at, row.tz) }));
  });
  const shown = $derived(full ? dated : dated.slice(0, SHOWN));
  const empty = $derived(
    kind === 'sessions'
      ? t.nothingPlaying
      : kind === 'downloads'
        ? t.nothingDownloading
        : kind === 'articles'
          ? t.nothingToRead
          : kind === 'dates'
            ? t.nothingUpcoming
            : t.nothingNew,
  );

  function when({ row, date }: DatedRow): string {
    if (!date) return '';
    if (kind === 'articles' || kind === 'plain') return formatAgo(date);
    return formatWhen(date, row.all_day);
  }
</script>

{#if !widget.error}
  <span class="rows" role="list">
    {#each shown as item, i (i)}
      {@const row = item.row}
      {@const late = widget.id === 'tasks' && !!item.date && item.date.getTime() < Date.now()}
      <svelte:element
        this={row.url ? 'a' : 'span'}
        class="row"
        role={row.url ? undefined : 'listitem'}
        href={row.url}
        target={row.url ? '_blank' : undefined}
        rel={row.url ? 'noopener noreferrer' : undefined}
        title={row.title}
      >
        {#if row.poster}
          <img src="api/tiles/{tile}/poster/{row.poster}" alt="" width="28" height="42" loading="lazy" />
        {/if}
        <span class="text">
          <span class="title" class:high={row.kind === 'high'}>{row.title}</span>
          {#if row.detail || row.kind === 'paused' || (row.kind && t.releaseKinds[row.kind])}
            <span class="detail">
              {[row.detail, row.kind === 'paused' ? t.paused : row.kind ? t.releaseKinds[row.kind] : ''].filter(Boolean).join(' · ')}
            </span>
          {/if}
          {#if row.progress !== undefined}
            <span class="bar" role="img" aria-label={formatPercent(row.progress)}>
              <span style:width="{Math.min(100, row.progress)}%"></span>
            </span>
          {/if}
        </span>
        {#if kind === 'downloads' && row.progress !== undefined}
          <span class="when">{formatPercent(row.progress)}</span>
        {:else if when(item)}
          <span class="when" class:late>{when(item)}</span>
        {/if}
      </svelte:element>
    {:else}
      <span class="empty">{empty}</span>
    {/each}
  </span>
{/if}

<style>
  .rows {
    display: grid;
    align-content: start;
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
    min-height: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    color: inherit;
    text-decoration: none;
    font-size: 0.85rem;
  }
  a.row:hover .title,
  a.row:focus-visible .title {
    color: var(--accent);
  }
  img {
    flex: none;
    border-radius: 4px;
    object-fit: cover;
    background: var(--surface-2);
  }
  .text {
    flex: 1;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1px;
    min-width: 0;
  }
  .title,
  .detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: 500;
  }
  .title.high {
    color: var(--danger);
  }
  .detail,
  .when,
  .empty {
    color: var(--muted);
    font-size: 0.78rem;
  }
  .when {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .when.late {
    color: var(--danger);
  }
  .bar {
    height: 4px;
    margin-top: 3px;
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
</style>
