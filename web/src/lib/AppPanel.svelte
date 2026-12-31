<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    api,
    type ActionResult,
    type CatalogApp,
    type Item,
    type ListData,
    type LogLine,
    type Tile,
    type TileStatus,
  } from './api';
  import { actionError, STATE_ORDER } from './actions';
  import { statusText } from './format';
  import ItemRow from './ItemRow.svelte';
  import TileIcon from './TileIcon.svelte';
  import { dismissable } from './dismiss';
  import { localized, region, t } from './i18n';

  let {
    tile,
    app,
    status,
    onclose,
    ondone,
  }: {
    tile: Tile;
    app: CatalogApp;
    status?: TileStatus;
    onclose: () => void;
    ondone: (favoritesChanged: boolean) => void;
  } = $props();

  let dialog: HTMLDialogElement | undefined = $state();
  // svelte-ignore state_referenced_locally
  let listId = $state(app.lists[0]?.id ?? '');
  let data = $state<ListData | null>(null);
  let error = $state('');
  let query = $state('');
  // svelte-ignore state_referenced_locally
  let favorites = $state<string[]>(tile.integration?.favorites ?? []);
  let loading = $state(false);
  let logs = $state<{ item: Item; lines: LogLine[] | null } | null>(null);
  let logBox: HTMLElement | undefined = $state();
  const hasLogs = $derived(app.id === 'unraid' && listId === 'containers');

  const groups = $derived.by(() => {
    if (!data) return [];
    const q = query.trim().toLowerCase();
    const items = data.items.filter((i) => !q || i.name.toLowerCase().includes(q));
    const pinned = items.filter((i) => favorites.includes(`${listId}:${i.name}`));
    const rest = items.filter((i) => !pinned.includes(i));
    const result: { label: string; items: Item[] }[] = [];
    if (pinned.length) result.push({ label: t.pinnedItems, items: pinned });
    for (const state of STATE_ORDER) {
      const list = rest.filter((i) => i.state === state);
      if (list.length) result.push({ label: `${t.itemGroups[state]} · ${list.length}`, items: list });
    }
    return result;
  });

  async function load() {
    if (!listId) return;
    loading = true;
    try {
      data = await api.list(tile.id, listId);
      error = '';
    } catch (e) {
      error = actionError(e);
    } finally {
      loading = false;
    }
  }

  async function openLogs(item: Item) {
    logs = { item, lines: null };
    error = '';
    try {
      const lines = await api.itemLogs(tile.id, listId, item.id);
      if (logs?.item.id !== item.id) return;
      logs = { item, lines };
      await tick();
      logBox?.scrollTo({ top: logBox.scrollHeight });
    } catch (e) {
      logs = null;
      error = actionError(e);
    }
  }

  function logTime(at: string): string {
    const date = new Date(at);
    return Number.isNaN(date.getTime()) ? '' : date.toLocaleTimeString(region);
  }

  function select(id: string) {
    logs = null;
    listId = id;
    data = null;
    query = '';
    void load();
  }

  function done(result: ActionResult) {
    if (result.list) data = result.list;
    ondone(false);
  }

  async function togglePin(item: Item) {
    const key = `${listId}:${item.name}`;
    const next = favorites.includes(key) ? favorites.filter((f) => f !== key) : [...favorites, key];
    try {
      favorites = (await api.setFavorites(tile.id, next)).favorites;
      ondone(true);
    } catch (e) {
      error = actionError(e);
    }
  }

  function close() {
    dialog?.close();
    onclose();
  }

  onMount(() => {
    dialog?.showModal();
    void load();
    const timer = setInterval(() => {
      if (!loading && !logs && !document.hidden) void load();
    }, 10_000);
    return () => clearInterval(timer);
  });
</script>

<dialog
  bind:this={dialog}
  class="panel"
  use:dismissable={close}
  aria-labelledby="panel-title"
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
>
  <header>
    <TileIcon icon={tile.icon} name={tile.name} size={32} />
    <div class="title">
      <h2 id="panel-title">{tile.name}</h2>
      {#if status}<small>{statusText(status)}</small>{/if}
    </div>
    <a class="btn btn-ghost small" href={tile.url} target="_blank" rel="noopener noreferrer">{t.openApp} ↗</a>
    <button class="icon-btn" type="button" aria-label={t.close} onclick={close}>
      <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
        ><path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg
      >
    </button>
  </header>

  {#if app.lists.length > 1}
    <div class="tabs" role="tablist">
      {#each app.lists as list (list.id)}
        <button
          type="button"
          role="tab"
          aria-selected={list.id === listId}
          class:on={list.id === listId}
          onclick={() => select(list.id)}
          >{localized(list.name)}{#if list.id === listId && data}<span class="count">{data.items.length}</span>{/if}</button
        >
      {/each}
    </div>
  {/if}

  {#if logs}
    <div class="log-head">
      <button class="btn btn-ghost small" type="button" onclick={() => (logs = null)}>← {t.back}</button>
      <strong>{logs.item.name}</strong>
      <button class="btn btn-ghost small" type="button" disabled={!logs.lines} onclick={() => logs && openLogs(logs.item)}
        >{t.refresh}</button
      >
    </div>
    <div class="body logs" bind:this={logBox}>
      {#if !logs.lines}
        <p class="muted">{t.loading}</p>
      {:else if !logs.lines.length}
        <p class="muted">{t.logsEmpty}</p>
      {:else}
        <pre>{#each logs.lines as line, i (i)}<span class="muted">{logTime(line.at)}</span> {line.text}{'\n'}{/each}</pre>
      {/if}
    </div>
    <p class="muted note">{t.logsHint}</p>
  {:else}
    {#if data && data.items.length > 8}
      <input class="input search" type="search" bind:value={query} placeholder={t.panelSearch} aria-label={t.panelSearch} />
    {/if}

    <div class="body">
      {#if error}<p class="alert" role="alert">{error}</p>{/if}
      {#if !data && !error}
        <p class="muted">{t.loading}</p>
      {:else if data && !data.items.length}
        <p class="muted">{t.panelEmpty}</p>
      {/if}
      {#each groups as group (group.label)}
        <h3>{group.label}</h3>
        <div class="rows">
          {#each group.items as item (item.id)}
            <ItemRow
              tile={tile.id}
              {item}
              pinned={favorites.includes(`${listId}:${item.name}`)}
              onpin={() => togglePin(item)}
              onlogs={hasLogs ? () => openLogs(item) : undefined}
              ondone={done}
              onnotice={(message) => (error = message)}
            />
          {/each}
        </div>
      {/each}
    </div>
  {/if}
</dialog>

<style>
  .panel {
    margin: 0 0 0 auto;
    width: min(480px, 100vw);
    max-width: 100vw;
    height: 100%;
    max-height: 100%;
    padding: 0;
    border: 0;
    border-left: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow);
  }
  .panel[open] {
    display: flex;
    flex-direction: column;
  }
  .panel::backdrop {
    background: rgba(5, 8, 20, 0.45);
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border);
  }
  .title {
    flex: 1;
    min-width: 0;
    display: grid;
  }
  h2 {
    font-size: 1.05rem;
  }
  .title small {
    color: var(--muted);
    font-size: 0.8rem;
  }
  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 10px 16px 0;
  }
  .tabs button {
    padding: 5px 12px;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 0.85rem;
    font-weight: 600;
    cursor: pointer;
  }
  .tabs button.on {
    background: var(--accent-soft);
    color: var(--text);
  }
  .count {
    margin-left: 4px;
    font-weight: 400;
    color: var(--muted);
  }
  .search {
    margin: 10px 16px 0;
    width: auto;
  }
  .body {
    flex: 1;
    overflow-y: auto;
    padding-bottom: 16px;
  }
  .log-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
  }
  .log-head strong {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  pre {
    margin: 0;
    padding: 12px 16px;
    font-size: 0.75rem;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .note {
    padding: 10px 16px;
    border-top: 1px solid var(--border);
    font-size: 0.8rem;
  }
  .body > p {
    padding: 14px 16px 0;
  }
  .muted {
    color: var(--muted);
  }
  h3 {
    padding: 14px 16px 4px;
    font-size: 0.72rem;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .rows > :global(.row + .row) {
    border-top: 1px solid var(--border);
  }
  @media (max-width: 640px) {
    .panel {
      width: 100vw;
      border-left: 0;
    }
  }
</style>
