<script lang="ts">
  import type { TileLive } from './api';
  import { formatStat, localized, problemText } from './format';
  import { t } from './i18n';

  let { live, admin }: { live: TileLive | undefined; admin: boolean } = $props();

  const stats = $derived((live?.widgets ?? []).flatMap((w) => w.stats ?? []));
  const problem = $derived(live?.widgets?.find((w) => w.error)?.error);
</script>

{#if stats.length || problem}
  <span class="stats">
    {#each stats as stat, i (i)}
      <span class="stat {stat.tone ?? ''}"><strong>{formatStat(stat)}</strong> {localized(stat.label)}</span>
    {/each}
    {#if problem}
      <span class="problem" title={problemText(problem.error, problem.http)}>
        {admin ? problemText(problem.error, problem.http) : t.dataUnavailable}
      </span>
    {/if}
  </span>
{/if}

<style>
  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 10px;
    margin-top: 4px;
    font-size: 0.8rem;
    color: var(--muted);
  }
  .stat {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .stat strong {
    color: var(--text);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .good strong {
    color: var(--ok);
  }
  .warn strong {
    color: var(--warn);
  }
  .bad strong {
    color: var(--danger);
  }
  .problem {
    color: var(--warn);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
</style>
