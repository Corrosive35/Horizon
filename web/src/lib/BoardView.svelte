<script lang="ts">
  import { tick } from 'svelte';
  import {
    api,
    type Board,
    type CatalogApp,
    type DashboardData,
    type GroupRef,
    type LiveData,
    type Section,
    type Tile,
    type TileSize,
  } from './api';
  import AccessBadge from './AccessBadge.svelte';
  import { statusText } from './format';
  import ItemRow from './ItemRow.svelte';
  import TileIcon from './TileIcon.svelte';
  import TileStats from './TileStats.svelte';
  import TileToggle from './TileToggle.svelte';
  import VisibilityDialog from './VisibilityDialog.svelte';
  import { t } from './i18n';

  let {
    board,
    editing,
    tileSize,
    groups,
    live,
    admin,
    apps,
    onchange,
    onerror,
    onaddtile,
    onedittile,
    onpanel,
    onlive,
    onnotice,
  }: {
    board: Board;
    editing: boolean;
    tileSize: TileSize;
    groups: GroupRef[];
    live: LiveData | null;
    admin: boolean;
    apps: CatalogApp[];
    onchange: (d: DashboardData) => void;
    onerror: (e: unknown) => void;
    onaddtile: (sectionId: number) => void;
    onedittile: (tile: Tile, sectionId: number) => void;
    onpanel: (tile: Tile) => void;
    onlive: () => void;
    onnotice: (message: string) => void;
  } = $props();

  // Les commandes (interrupteurs, éléments épinglés, panneau) ne concernent que les administrateurs.
  function hasPanel(tile: Tile): boolean {
    return admin && !!tile.integration && !!apps.find((a) => a.id === tile.app_id)?.lists.length;
  }

  function hasControls(tile: Tile): boolean {
    const t = live?.tiles[tile.id];
    return admin && (!!t?.toggles?.length || !!t?.favorites?.length || hasPanel(tile));
  }

  // Copie locale réordonnée pendant un glisser ; remplacée dès que le serveur renvoie le tableau.
  let layout = $derived(board.sections);
  let dragging = $state<number | null>(null);
  let visibilityFor = $state<Section | null>(null);
  let dropped = false;

  const iconSize = $derived(tileSize === 'small' ? 28 : tileSize === 'large' ? 52 : 40);

  function position(sections: Section[], tileId: number) {
    for (const s of sections) {
      const index = s.tiles.findIndex((x) => x.id === tileId);
      if (index >= 0) return { sectionId: s.id, index };
    }
    return null;
  }

  function moved(sections: Section[], tileId: number, toSection: number, toIndex: number): Section[] {
    let tile: Tile | undefined;
    const without = sections.map((s) => {
      const found = s.tiles.find((x) => x.id === tileId);
      if (!found) return s;
      tile = found;
      return { ...s, tiles: s.tiles.filter((x) => x.id !== tileId) };
    });
    if (!tile) return sections;
    const moving = tile;
    return without.map((s) =>
      s.id === toSection ? { ...s, tiles: [...s.tiles.slice(0, toIndex), moving, ...s.tiles.slice(toIndex)] } : s,
    );
  }

  async function persist(sections: Section[] = layout) {
    try {
      onchange(await api.setLayout(board.id, sections.map((s) => ({ id: s.id, tiles: s.tiles.map((x) => x.id) }))));
    } catch (e) {
      layout = board.sections;
      onerror(e);
    }
  }

  function dragStart(event: DragEvent, tile: Tile) {
    dragging = tile.id;
    dropped = false;
    event.dataTransfer?.setData('text/plain', String(tile.id));
    if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move';
  }

  function dragOverTile(event: DragEvent, section: Section, target: Tile) {
    if (dragging === null) return;
    event.preventDefault();
    event.stopPropagation();
    if (target.id === dragging) return;
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const after = event.clientX > rect.left + rect.width / 2;
    const index = section.tiles.filter((x) => x.id !== dragging).findIndex((x) => x.id === target.id) + (after ? 1 : 0);
    const current = position(layout, dragging);
    if (current?.sectionId === section.id && current.index === index) return;
    layout = moved(layout, dragging, section.id, index);
  }

  function dragOverSection(event: DragEvent, section: Section) {
    if (dragging === null) return;
    event.preventDefault();
    if (position(layout, dragging)?.sectionId === section.id) return;
    layout = moved(layout, dragging, section.id, section.tiles.length);
  }

  function drop(event: DragEvent) {
    if (dragging === null) return;
    event.preventDefault();
    dropped = true;
    void persist();
  }

  function dragEnd() {
    if (!dropped) layout = board.sections;
    dragging = null;
  }

  async function focusHandle(tileId: number) {
    await tick();
    document.querySelector<HTMLElement>(`[data-handle="${tileId}"]`)?.focus();
  }

  async function keyMove(event: KeyboardEvent, tile: Tile) {
    const pos = position(layout, tile.id);
    if (!pos) return;
    const si = layout.findIndex((s) => s.id === pos.sectionId);
    const here = layout[si]!;
    let target: { sectionId: number; index: number } | null = null;
    if (event.key === 'ArrowLeft' && pos.index > 0) target = { sectionId: here.id, index: pos.index - 1 };
    else if (event.key === 'ArrowRight' && pos.index < here.tiles.length - 1)
      target = { sectionId: here.id, index: pos.index + 1 };
    else if (event.key === 'ArrowUp' && si > 0) {
      const prev = layout[si - 1]!;
      target = { sectionId: prev.id, index: Math.min(pos.index, prev.tiles.length) };
    } else if (event.key === 'ArrowDown' && si < layout.length - 1) {
      const next = layout[si + 1]!;
      target = { sectionId: next.id, index: Math.min(pos.index, next.tiles.length) };
    } else if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    if (!target) return;
    layout = moved(layout, tile.id, target.sectionId, target.index);
    await focusHandle(tile.id);
    await persist();
    await focusHandle(tile.id);
  }

  async function moveSection(index: number, delta: number) {
    const next = [...layout];
    const [section] = next.splice(index, 1);
    next.splice(index + delta, 0, section!);
    layout = next;
    await persist(next);
  }

  async function run(action: () => Promise<DashboardData>) {
    try {
      onchange(await action());
    } catch (e) {
      onerror(e);
    }
  }

  function renameSection(section: Section, name: string) {
    if (name.trim() !== section.name) void run(() => api.renameSection(section.id, name));
  }

  function deleteSection(section: Section) {
    if (confirm(t.confirmDeleteSection(section.name || t.untitledSection, section.tiles.length)))
      void run(() => api.deleteSection(section.id));
  }
</script>

{#if editing}
  <p class="hint">{t.dragHint}</p>
{/if}

{#each layout as section, si (section.id)}
  <section class="section" aria-label={section.name || undefined}>
    {#if editing}
      <div class="section-head">
        <input
          class="input section-name"
          value={section.name}
          placeholder={t.untitledSection}
          aria-label={t.sectionName}
          maxlength="60"
          onchange={(e) => renameSection(section, e.currentTarget.value)}
        />
        <button class="icon-btn" type="button" aria-label={t.moveUp} disabled={si === 0} onclick={() => moveSection(si, -1)}>
          <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
            ><path d="M12 19V5M6 11l6-6 6 6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg
          >
        </button>
        <button
          class="icon-btn"
          type="button"
          aria-label={t.moveDown}
          disabled={si === layout.length - 1}
          onclick={() => moveSection(si, 1)}
        >
          <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
            ><path d="M12 5v14M6 13l6 6 6-6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg
          >
        </button>
        <AccessBadge access={section.access} />
        <button
          class="icon-btn"
          type="button"
          aria-label={t.sectionVisibility}
          title={t.sectionVisibility}
          onclick={() => (visibilityFor = section)}
        >
          <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
            ><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z" fill="none" stroke="currentColor" stroke-width="2" /><circle
              cx="12"
              cy="12"
              r="3"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
            /></svg
          >
        </button>
        <button class="icon-btn danger" type="button" aria-label={t.deleteSection} onclick={() => deleteSection(section)}>
          <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
            ><path
              d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            /></svg
          >
        </button>
      </div>
    {:else if section.name}
      <h2 class="section-title">{section.name}</h2>
    {/if}

    <!-- Glisser-déposer à la souris ; l'équivalent clavier est sur la poignée de chaque tuile. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="tiles {tileSize}" ondragover={(e) => dragOverSection(e, section)} ondrop={drop}>
      {#each section.tiles as tile (tile.id)}
        {#if editing}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="tile editing"
            class:dragging={dragging === tile.id}
            draggable="true"
            ondragstart={(e) => dragStart(e, tile)}
            ondragover={(e) => dragOverTile(e, section, tile)}
            ondragend={dragEnd}
          >
            <button class="tile-main" type="button" aria-label={t.editTile(tile.name)} onclick={() => onedittile(tile, section.id)}>
              {@render statusDot(tile)}
              <TileIcon icon={tile.icon} name={tile.name} size={iconSize} />
              <span class="text"><span class="name">{tile.name}</span></span>
              <AccessBadge access={tile.access} />
            </button>
            <button
              class="handle"
              type="button"
              data-handle={tile.id}
              aria-label={t.moveTile(tile.name)}
              onkeydown={(e) => keyMove(e, tile)}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"
                ><path
                  d="M9 5h.01M9 12h.01M9 19h.01M15 5h.01M15 12h.01M15 19h.01"
                  stroke="currentColor"
                  stroke-width="3"
                  stroke-linecap="round"
                /></svg
              >
            </button>
          </div>
        {:else if hasControls(tile)}
          {@const lt = live?.tiles[tile.id]}
          <div class="tile with-controls">
            {@render statusDot(tile)}
            <a
              class="tile-link"
              href={tile.url}
              target={tile.new_tab ? '_blank' : undefined}
              rel="noopener noreferrer"
              title={tile.description || tile.url}
            >
              {@render tileBody(tile)}
            </a>
            <div class="controls">
              {#each lt?.toggles ?? [] as toggle (toggle.action)}
                <TileToggle tile={tile.id} {toggle} ondone={onlive} {onnotice} />
              {/each}
              {#if lt?.favorites?.length}
                <div class="favorites">
                  {#each lt.favorites as favorite (favorite.list + favorite.item.id)}
                    <ItemRow tile={tile.id} item={favorite.item} compact ondone={onlive} {onnotice} />
                  {/each}
                </div>
              {/if}
              {#if hasPanel(tile)}
                <button class="see-all" type="button" onclick={() => onpanel(tile)}>{t.seeAll}</button>
              {/if}
            </div>
          </div>
        {:else}
          <a
            class="tile"
            href={tile.url}
            target={tile.new_tab ? '_blank' : undefined}
            rel="noopener noreferrer"
            title={tile.description || tile.url}
          >
            {@render statusDot(tile)}
            {@render tileBody(tile)}
          </a>
        {/if}
      {/each}
      {#if editing}
        <button class="tile add" type="button" onclick={() => onaddtile(section.id)}>
          <span class="plus" aria-hidden="true">+</span>
          <span class="name">{t.addTile}</span>
        </button>
      {/if}
    </div>
  </section>
{/each}

{#snippet tileBody(tile: Tile)}
  <TileIcon icon={tile.icon} name={tile.name} size={iconSize} />
  <span class="text">
    <span class="name">{tile.name}</span>
    {#if live?.tiles[tile.id]?.widgets?.length}
      <TileStats live={live.tiles[tile.id]} {admin} />
    {:else if tile.description && tileSize !== 'small'}<span class="desc">{tile.description}</span>{/if}
  </span>
{/snippet}

{#snippet statusDot(tile: Tile)}
  {@const status = live?.tiles[tile.id]?.status}
  {#if status}
    <span class="dot {status.state}" title={statusText(status)}><span class="sr-only">{statusText(status)}</span></span>
  {/if}
{/snippet}

{#if visibilityFor}
  {@const target = visibilityFor}
  <VisibilityDialog
    title={t.sectionVisibility}
    access={target.access}
    {groups}
    onsave={async (access) => {
      onchange(await api.setVisibility('section', target.id, access));
      visibilityFor = null;
    }}
    onclose={() => (visibilityFor = null)}
  />
{/if}

{#if editing}
  <button class="btn btn-ghost add-section" type="button" onclick={() => run(() => api.createSection(board.id, ''))}>
    + {t.addSection}
  </button>
{/if}

<style>
  .hint {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .section {
    display: grid;
    gap: 12px;
  }
  .section-title {
    font-size: 0.95rem;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .section-head {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .section-name {
    max-width: 320px;
    padding: 6px 10px;
  }
  .tiles {
    display: grid;
    gap: 12px;
    grid-template-columns: repeat(auto-fill, minmax(var(--tile-min), 1fr));
    --tile-min: 210px;
    min-height: 20px;
  }
  .tiles.small {
    --tile-min: 160px;
    gap: 8px;
  }
  .tiles.large {
    --tile-min: 260px;
  }
  .tile {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--surface) 88%, transparent);
    color: inherit;
    text-decoration: none;
    transition:
      transform 0.12s,
      border-color 0.12s,
      background 0.12s;
  }
  .small .tile {
    padding: 8px 10px;
    gap: 10px;
  }
  .large .tile {
    padding: 18px;
  }
  .tile.with-controls {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }
  .tile-link {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    color: inherit;
    text-decoration: none;
  }
  .small .tile-link {
    gap: 10px;
  }
  .tile.with-controls:has(.tile-link:hover),
  .tile.with-controls:has(.tile-link:focus-visible) {
    border-color: color-mix(in srgb, var(--accent) 60%, transparent);
    background: var(--surface);
  }
  .controls {
    display: grid;
    gap: 8px;
    padding-top: 10px;
    border-top: 1px solid var(--border);
  }
  .favorites {
    display: grid;
    gap: 2px;
  }
  .see-all {
    justify-self: start;
    border: 0;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    font-size: 0.82rem;
    font-weight: 600;
    cursor: pointer;
  }
  a.tile:hover,
  a.tile:focus-visible {
    border-color: color-mix(in srgb, var(--accent) 60%, transparent);
    background: var(--surface);
    transform: translateY(-1px);
  }
  .text {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
  }
  .name,
  .desc {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: 600;
  }
  .desc {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .dot {
    position: absolute;
    top: 9px;
    right: 9px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: 0 0 0 2px var(--surface);
  }
  .dot.down {
    background: var(--danger);
  }
  .dot.maintenance {
    background: var(--warn);
  }
  .tile.editing .dot {
    right: 40px;
  }
  .tile.editing {
    padding: 0;
    cursor: grab;
    border-style: dashed;
  }
  .tile.dragging {
    opacity: 0.45;
  }
  .tile-main {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 12px 0 12px 14px;
    border: 0;
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .tile-main :global(.badge) {
    margin: 0 8px 0 auto;
  }
  .small .tile-main {
    padding: 8px 0 8px 10px;
  }
  .handle {
    align-self: stretch;
    display: grid;
    place-items: center;
    width: 32px;
    border: 0;
    border-left: 1px dashed var(--border);
    background: none;
    color: var(--muted);
    cursor: grab;
  }
  .handle:focus-visible {
    color: var(--accent);
  }
  .tile.add {
    justify-content: center;
    border-style: dashed;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .tile.add:hover {
    color: var(--text);
    border-color: var(--accent);
  }
  .plus {
    font-size: 1.3rem;
    line-height: 1;
  }
  .add-section {
    justify-self: start;
  }
</style>
