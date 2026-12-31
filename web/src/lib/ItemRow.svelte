<script lang="ts">
  import { api, type ActionResult, type Item, type ItemOp } from './api';
  import { actionError } from './actions';
  import { t } from './i18n';
  import { formatTemperature } from './units.svelte';

  let {
    tile,
    item,
    compact = false,
    pinned,
    onpin,
    onlogs,
    ondone,
    onnotice,
  }: {
    tile: number;
    item: Item;
    compact?: boolean;
    pinned?: boolean;
    onpin?: () => void;
    onlogs?: () => void;
    ondone: (result: ActionResult) => void;
    onnotice: (message: string) => void;
  } = $props();

  let confirming = $state<ItemOp | null>(null);
  let busy = $state(false);
  // Sur la tuile, seule l'action utile dans l'état actuel ; les autres sont dans le panneau.
  const ops = $derived(compact ? (item.ops ?? []).slice(0, 1) : (item.ops ?? []));

  async function run(op: ItemOp) {
    if (op.confirm && confirming !== op) {
      confirming = op;
      return;
    }
    confirming = null;
    busy = true;
    try {
      ondone(await api.runAction(tile, op.action, { op: op.op, target: item.id }));
    } catch (e) {
      onnotice(actionError(e));
    } finally {
      busy = false;
    }
  }
</script>

<div class="row" class:compact class:confirm={confirming}>
  {#if confirming}
    {@const op = confirming}
    <span class="name">{t.confirmOp(t.ops[op.op] ?? op.op, item.name)}</span>
    <button class="mini danger" type="button" disabled={busy} onclick={() => run(op)}>{t.ops[op.op] ?? op.op}</button>
    <button class="mini" type="button" onclick={() => (confirming = null)}>{t.cancel}</button>
  {:else}
    <span class="dot {item.state}" aria-hidden="true"></span>
    <span class="name">
      {item.name}<span class="sr-only"> ({t.itemGroups[item.state]})</span>
      {#if compact && item.uptime_s != null}
        {@const span = t.runningFor(item.uptime_s)}
        <small title={t.runningForTitle(span)}>{t.upFor(span)}</small>
      {:else if item.temp_c != null && (compact || !item.detail)}
        <small title={t.temperature}>{formatTemperature(item.temp_c)}</small>
      {:else if item.detail && !compact}<small>{item.detail}</small>{/if}
      {#if item.update}<small class="update">{t.updateAvailable}</small>{/if}
    </span>
    {#if pinned !== undefined}
      <button
        class="star"
        class:on={pinned}
        type="button"
        aria-pressed={pinned}
        aria-label={pinned ? t.unpin : t.pin}
        title={pinned ? t.unpin : t.pin}
        onclick={onpin}>{pinned ? '★' : '☆'}</button
      >
    {/if}
    {#if onlogs}
      <button class="mini" type="button" aria-label={t.logsOf(item.name)} onclick={onlogs}>{t.logs}</button>
    {/if}
    {#each ops as op (op.action + op.op)}
      <button class="mini" class:solid={op.op === 'start'} type="button" disabled={busy} onclick={() => run(op)}
        >{t.ops[op.op] ?? op.op}</button
      >
    {/each}
  {/if}
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 8px 16px;
    font-size: 0.88rem;
  }
  .row.compact {
    padding: 2px 0;
    font-size: 0.85rem;
  }
  .row.confirm {
    background: var(--danger-soft);
    border-radius: 8px;
  }
  .row.compact.confirm {
    padding: 4px 6px;
  }
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--muted);
    opacity: 0.6;
  }
  .dot.running,
  .dot.ok {
    background: var(--ok);
    opacity: 1;
  }
  .dot.paused,
  .dot.busy {
    background: var(--warn);
    opacity: 1;
  }
  .dot.error {
    background: var(--danger);
    opacity: 1;
  }
  .name {
    flex: 1;
    min-width: 0;
    display: grid;
    overflow-wrap: anywhere;
  }
  .compact .name {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    column-gap: 8px;
  }
  .name small {
    color: var(--muted);
    font-size: 0.8rem;
  }
  .name small.update {
    color: var(--warn);
    font-weight: 600;
  }
  .mini {
    flex: none;
    padding: 3px 9px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface-2);
    color: var(--text);
    font: inherit;
    font-size: 0.78rem;
    cursor: pointer;
  }
  .mini:hover,
  .mini:focus-visible {
    border-color: var(--accent);
  }
  .mini:disabled {
    opacity: 0.6;
    cursor: progress;
  }
  .mini.solid {
    background: var(--accent);
    border-color: transparent;
    color: var(--accent-text);
  }
  .mini.danger {
    color: var(--danger);
    border-color: var(--danger);
  }
  .star {
    flex: none;
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 1rem;
    cursor: pointer;
    padding: 0 2px;
  }
  .star.on {
    color: var(--accent);
  }
</style>
