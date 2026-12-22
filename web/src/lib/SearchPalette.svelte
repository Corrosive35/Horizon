<script lang="ts">
  import { onMount } from 'svelte';
  import type { Board, SearchEngine } from './api';
  import TileIcon from './TileIcon.svelte';
  import { dismissable } from './dismiss';
  import { ENGINES } from './engines';
  import { normalize, t } from './i18n';

  let { boards, engine, onclose }: { boards: Board[]; engine: SearchEngine | null; onclose: () => void } = $props();

  let dialog: HTMLDialogElement;
  let query = $state('');
  let selected = $state(0);

  const all = $derived(
    boards.flatMap((b) =>
      b.sections.flatMap((s) =>
        s.tiles.filter((tile) => tile.url).map((tile) => ({ tile, board: boards.length > 1 ? b.name : '' })),
      ),
    ),
  );
  const results = $derived.by(() => {
    const q = normalize(query.trim());
    if (!q) return all;
    return all.filter(({ tile }) => [tile.name, tile.description, tile.url].some((s) => normalize(s).includes(q)));
  });

  const web = $derived(
    engine && query.trim() && !results.length
      ? { name: ENGINES[engine].name, url: ENGINES[engine].url + encodeURIComponent(query.trim()) }
      : null,
  );

  $effect(() => {
    void query;
    selected = 0;
  });

  onMount(() => dialog.showModal());

  function open(index: number) {
    const item = results[index];
    if (!item && web) {
      window.open(web.url, '_blank', 'noopener,noreferrer');
      dialog.close();
    }
    if (!item) return;
    if (item.tile.new_tab) window.open(item.tile.url, '_blank', 'noopener,noreferrer');
    else location.href = item.tile.url;
    dialog.close();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown') selected = Math.min(selected + 1, results.length - 1);
    else if (event.key === 'ArrowUp') selected = Math.max(selected - 1, 0);
    else if (event.key === 'Enter') open(selected);
    else if (event.key === 'Escape') dialog.close();
    else return;
    event.preventDefault();
    document.getElementById(`result-${selected}`)?.scrollIntoView({ block: 'nearest' });
  }
</script>

<dialog bind:this={dialog} class="card palette" {onclose} use:dismissable={() => dialog.close()} aria-label={t.search}>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    class="input"
    type="search"
    bind:value={query}
    placeholder={t.searchPlaceholder}
    aria-label={t.searchPlaceholder}
    aria-controls="search-results"
    aria-activedescendant={results.length ? `result-${selected}` : undefined}
    {onkeydown}
    autocomplete="off"
    autofocus
  />
  <ul id="search-results" role="listbox" aria-label={t.search}>
    {#each results as { tile, board }, i (tile.id)}
      <li id="result-{i}" role="option" aria-selected={i === selected}>
        <a
          href={tile.url}
          target={tile.new_tab ? '_blank' : undefined}
          rel="noopener noreferrer"
          tabindex="-1"
          class:selected={i === selected}
          onclick={() => dialog.close()}
          onmouseenter={() => (selected = i)}
        >
          <TileIcon icon={tile.icon} name={tile.name} size={28} />
          <span class="name">{tile.name}</span>
          <span class="meta">{board}</span>
        </a>
      </li>
    {:else}
      {#if web}
        <li id="result-0" role="option" aria-selected="true">
          <a class="selected" href={web.url} target="_blank" rel="noopener noreferrer" tabindex="-1" onclick={() => dialog.close()}>
            <span class="name">{t.searchWeb(query.trim(), web.name)}</span>
          </a>
        </li>
      {:else}
        <li class="empty">{t.noResults}</li>
      {/if}
    {/each}
  </ul>
  <p class="hint">{t.searchHint}</p>
</dialog>

<style>
  .palette {
    width: min(560px, calc(100vw - 32px));
    margin-top: 12vh;
    padding: 12px;
    color: var(--text);
  }
  .palette::backdrop {
    background: rgba(5, 8, 18, 0.55);
    backdrop-filter: blur(2px);
  }
  ul {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
    max-height: 50vh;
    overflow-y: auto;
  }
  a {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    color: inherit;
    text-decoration: none;
  }
  a.selected {
    background: var(--surface-2);
    outline: 1px solid var(--accent);
  }
  .name {
    flex: 1;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta,
  .hint,
  .empty {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .empty {
    padding: 12px 10px;
  }
  .hint {
    margin-top: 8px;
    padding: 0 4px;
  }
</style>
