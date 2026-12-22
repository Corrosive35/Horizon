<script lang="ts">
  import { tick } from 'svelte';
  import {
    api,
    type ActionDef,
    type Board,
    type CatalogApp,
    type DashboardData,
    type GroupRef,
    type LiveData,
    type Section,
    type Tile,
    type TileSize,
    type WidgetLive,
  } from './api';
  import AccessBadge from './AccessBadge.svelte';
  import { arrange, firstFree, type Arrangement, type Cell, type GridItem } from './grid';
  import { statusText } from './format';
  import ItemRow from './ItemRow.svelte';
  import TileIcon from './TileIcon.svelte';
  import TileRows from './TileRows.svelte';
  import TileStats from './TileStats.svelte';
  import TileCommand from './TileCommand.svelte';
  import TileToggle from './TileToggle.svelte';
  import VisibilityDialog from './VisibilityDialog.svelte';
  import WidgetTile from './WidgetTile.svelte';
  import { ask } from './confirm.svelte';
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

  function commandsOf(tile: Tile): ActionDef[] {
    const enabled = tile.integration?.actions ?? [];
    if (!admin || !enabled.length) return [];
    const app = apps.find((a) => a.id === tile.app_id);
    return app?.actions.filter((a) => a.kind === 'command' && enabled.includes(a.id)) ?? [];
  }

  function hasControls(tile: Tile): boolean {
    const t = live?.tiles[tile.id];
    return (
      admin && (!!t?.toggles?.length || !!t?.favorites?.length || hasPanel(tile) || commandsOf(tile).length > 0)
    );
  }

  // Listes d'une application (lectures en cours, sorties…), affichées sous ses chiffres. Un widget au repos se tait.
  function listsOf(tile: Tile): WidgetLive[] {
    if (!tile.url) return [];
    return live?.tiles[tile.id]?.widgets?.filter((w) => w.rows?.length) ?? [];
  }

  // Copie locale de la disposition, remplacée dès que le serveur renvoie le tableau.
  let layout = $derived(board.sections);
  let visibilityFor = $state<Section | null>(null);

  const iconSize = $derived(tileSize === 'small' ? 28 : tileSize === 'large' ? 52 : 40);

  // Une rangée a la hauteur d'une tuile simple : une grande tuile occupe plusieurs rangées sans étirer ses voisines.
  // Au-delà de `max`, une tuile cesse de s'élargir : sur un grand écran, le tableau se centre au lieu de l'étirer.
  const GRIDS: Record<TileSize, { min: number; max: number; row: number; gap: number }> = {
    small: { min: 160, max: 280, row: 46, gap: 8 },
    medium: { min: 210, max: 365, row: 66, gap: 12 },
    large: { min: 260, max: 455, row: 90, gap: 12 },
  };
  const SPAN_MAX = 6;
  // Une case accueille quatre icônes : la grille affichée compte quatre colonnes par colonne du tableau.
  const SUB = 4;
  const grid = $derived(GRIDS[tileSize]);
  let areaWidth = $state(0);
  const COLUMNS_MAX = 24;
  const fit = (min: number) =>
    Math.min(COLUMNS_MAX, Math.max(1, Math.floor((areaWidth + grid.gap) / (min + grid.gap))));
  const screenCols = $derived(fit(grid.min));
  // Colonnes de la disposition : enregistrées avec le tableau, sinon celles qu'occupent déjà les tuiles placées. Sur un
  // écran plus large, elles s'élargissent pour remplir la page. Sur un écran un peu plus étroit (portable), les tuiles
  // rétrécissent jusqu'aux trois quarts de leur largeur minimale pour garder la disposition ; plus étroit encore, celles
  // de l'écran. Jamais en mode Modifier : on y modifie la vraie disposition, pas celle d'un écran de passage.
  let columns = $derived(board.columns ?? null);
  const used = $derived(
    Math.max(0, ...layout.flatMap((s) => s.tiles).map((t) => (t.x === null ? 0 : t.x + t.width))),
  );
  const wanted = $derived(columns ?? (used || screenCols));
  const cols = $derived(editing || wanted <= fit(grid.min * 0.75) ? wanted : screenCols);
  const boardWidth = $derived(cols * grid.max + (cols - 1) * grid.gap);
  const gridWidth = $derived(Math.min(areaWidth, boardWidth));
  const iconBox = $derived(Math.min(grid.row, (gridWidth + grid.gap) / (cols * SUB) - grid.gap));
  const iconOnlySize = $derived(Math.max(16, Math.min(iconSize, Math.round(iconBox * 0.62))));

  // Positions en quarts de colonne.
  type Pin = { id: number; x: number; y: number };

  // Hauteur mesurée des tuiles en taille automatique, gardée en mode Modifier où leur contenu est réduit.
  let autoRows = $state<Record<number, number>>({});
  let preview = $state<(Pin & { width: number; height: number | null; icon: boolean }) | null>(null);
  let drag = $state<(Pin & { section: number }) | null>(null);
  let frozen = $state<Record<number, number>>({});
  let resizing: { x: number; y: number; width: number; height: number; auto: boolean; colStep: number } | null = null;
  let press: { tile: Tile; section: number; x: number; y: number; dx: number; dy: number } | null = null;

  const clampSpan = (value: number, max: number) => Math.min(max, Math.max(1, value));

  function size(tile: Tile) {
    const s = preview?.id === tile.id ? preview : tile;
    return { width: Math.min(s.width, cols), height: s.height ?? autoRows[tile.id] ?? 1 };
  }

  const isIcon = (tile: Tile) => (preview?.id === tile.id ? preview.icon : tile.icon_slot !== null);

  // Une tuile s'aligne sur les colonnes du tableau, une icône sur leurs quarts.
  function itemOf(tile: Tile): GridItem {
    const icon = isIcon(tile);
    const x = tile.x === null ? null : tile.x * SUB + (icon ? (tile.icon_slot ?? 0) : 0);
    if (icon) return { id: tile.id, x, y: tile.y, w: 1, h: 1, step: 1 };
    const s = size(tile);
    return { id: tile.id, x, y: tile.y, w: s.width * SUB, h: s.height, step: SUB };
  }

  // Pendant un glisser, la tuile passe dans la section survolée.
  const view = $derived.by(() => {
    const d = drag;
    const tile = d && layout.flatMap((s) => s.tiles).find((x) => x.id === d.id);
    if (!d || !tile) return layout;
    return layout.map((s) => {
      const tiles = s.tiles.filter((x) => x.id !== d.id);
      if (s.id === d.section) tiles.push(tile);
      return { ...s, tiles };
    });
  });

  // Les rangées restent alignées : un lecteur à qui des tuiles sont cachées garde la disposition, et le mode Modifier
  // montre la même chose. Les tuiles ne se tassent que là où l'on glisse ou redimensionne.
  function arrangeSection(section: Section, pin?: Pin): Arrangement {
    return arrange(section.tiles.map(itemOf), cols * SUB, pin, !pin);
  }

  function pinFor(section: Section): Pin | undefined {
    if (drag?.section === section.id) return drag;
    if (preview && section.tiles.some((x) => x.id === preview?.id)) return preview;
  }

  const arranged = $derived(new Map(view.map((s) => [s.id, arrangeSection(s, pinFor(s))])));

  function cellOf(section: Section, tile: Tile): Cell {
    return arranged.get(section.id)?.cells.get(tile.id) ?? { x: 0, y: 0, w: SUB, h: 1 };
  }

  // Écrit dans les tuiles des sections touchées les cases calculées, dans l'ordre de lecture.
  function settle(sections: Section[], touched: number[], pins: Record<number, Pin> = {}): Section[] {
    return sections.map((s) => {
      if (!touched.includes(s.id)) return s;
      const { cells } = arrangeSection(s, pins[s.id]);
      const tiles = s.tiles.map((tile) => {
        const c = cells.get(tile.id) ?? { x: 0, y: 0 };
        const sz = preview?.id === tile.id ? preview : tile;
        const icon = isIcon(tile);
        return {
          ...tile,
          x: Math.floor(c.x / SUB),
          y: c.y,
          width: icon ? 1 : sz.width,
          height: icon ? null : sz.height,
          icon_slot: icon ? c.x % SUB : null,
        };
      });
      return { ...s, tiles: tiles.sort((a, b) => a.y - b.y || a.x - b.x || (a.icon_slot ?? 0) - (b.icon_slot ?? 0)) };
    });
  }

  async function save(sections: Section[]) {
    layout = sections;
    try {
      const payload = sections.map((s) => ({
        id: s.id,
        tiles: s.tiles.map(({ id, x, y, width, height, icon_slot }) => ({ id, x, y, width, height, icon_slot })),
      }));
      // Le réglage du tableau, pas les colonnes de cet écran : un portable ne doit pas changer l'affichage du PC fixe.
      onchange(await api.setLayout(board.id, payload, columns ?? cols));
    } catch (e) {
      layout = board.sections;
      columns = board.columns ?? null;
      onerror(e);
    }
  }

  function fitRows(id: number) {
    return (node: HTMLElement) => {
      const observer = new ResizeObserver(() => {
        // Bordures, plus 4 px de rembourrage minimum en haut et en bas.
        const need = node.offsetHeight + 10;
        const rows = Math.max(1, Math.ceil((need + grid.gap) / (grid.row + grid.gap) - 0.001));
        if (autoRows[id] !== rows) autoRows[id] = rows;
      });
      observer.observe(node);
      return () => observer.disconnect();
    };
  }

  function resizeStart(event: PointerEvent, tile: Tile, section: Section) {
    if (event.button !== 0 || drag) return;
    event.preventDefault();
    event.stopPropagation();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    const current = size(tile);
    const cell = cellOf(section, tile);
    const icon = tile.icon_slot !== null;
    // Une icône compte pour une largeur 0 : l'agrandir d'une colonne la ramène à 1 × 1.
    resizing = {
      x: event.clientX,
      y: event.clientY,
      width: icon ? 0 : current.width,
      height: icon ? 1 : current.height,
      auto: tile.height === null,
      colStep: (gridWidth - grid.gap * (cols - 1)) / cols + grid.gap,
    };
    preview = { id: tile.id, x: cell.x, y: cell.y, width: tile.width, height: tile.height, icon };
  }

  function resizeMove(event: PointerEvent) {
    const r = resizing;
    if (!r || !preview) return;
    const width = Math.min(cols, SPAN_MAX, Math.max(0, r.width + Math.round((event.clientX - r.x) / r.colStep)));
    if (width === 0) {
      if (!preview.icon) preview = { ...preview, width: 1, height: null, icon: true };
      return;
    }
    const rows = clampSpan(r.height + Math.round((event.clientY - r.y) / (grid.row + grid.gap)), SPAN_MAX);
    const height = r.auto && rows === r.height ? null : rows;
    if (preview.icon || preview.width !== width || preview.height !== height)
      preview = { ...preview, width, height, icon: false };
  }

  const resized = (tile: Tile, p: NonNullable<typeof preview>) =>
    p.width !== tile.width || p.height !== tile.height || p.icon !== (tile.icon_slot !== null);

  function resizeEnd(tile: Tile, section: Section, keep: boolean) {
    if (!resizing) return;
    resizing = null;
    const p = preview;
    if (keep && p && resized(tile, p)) commitSize(section, p);
    else preview = null;
  }

  function commitSize(section: Section, p: NonNullable<typeof preview>) {
    preview = p;
    const next = settle(view, [section.id], { [section.id]: p });
    preview = null;
    void save(next);
  }

  function resetSize(tile: Tile, section: Section) {
    const cell = cellOf(section, tile);
    const p = { id: tile.id, x: cell.x, y: cell.y, width: 1, height: null, icon: false };
    if (resized(tile, p)) commitSize(section, p);
  }

  function resizeKey(event: KeyboardEvent, tile: Tile, section: Section) {
    const current = size(tile);
    const icon = tile.icon_slot !== null;
    let width = icon ? 0 : current.width;
    let height = tile.height;
    if (event.key === 'ArrowRight') width += 1;
    else if (event.key === 'ArrowLeft') width -= 1;
    else if (event.key === 'ArrowDown') height = current.height + 1;
    else if (event.key === 'ArrowUp') height = current.height - 1;
    else if (event.key === 'Home') [width, height] = [1, null];
    else return;
    event.preventDefault();
    width = Math.min(cols, SPAN_MAX, Math.max(0, width));
    const toIcon = width === 0;
    if (toIcon) [width, height] = [1, null];
    else if (height !== null) height = clampSpan(height, SPAN_MAX);
    const cell = cellOf(section, tile);
    const p = { id: tile.id, x: cell.x, y: cell.y, width, height, icon: toIcon };
    if (resized(tile, p)) commitSize(section, p);
  }

  // Souris : toute la tuile se déplace. Au doigt, seule la poignée : le reste de la tuile laisse défiler la page.
  function pressStart(event: PointerEvent, tile: Tile, section: Section) {
    if (event.button !== 0 || press || preview) return;
    if (event.pointerType !== 'mouse' && !(event.target as Element).closest('.handle')) return;
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    press = { tile, section: section.id, x: event.clientX, y: event.clientY, dx: event.clientX - rect.left, dy: event.clientY - rect.top };
    window.addEventListener('pointermove', pressMove);
    window.addEventListener('pointerup', pressEnd);
    window.addEventListener('pointercancel', pressCancel);
    window.addEventListener('keydown', pressKey);
  }

  function pressMove(event: PointerEvent) {
    const p = press;
    if (!p) return;
    if (!drag) {
      if (Math.hypot(event.clientX - p.x, event.clientY - p.y) < 6) return;
      // Les sections gardent leur hauteur pendant le glisser : le contenu ne remonte pas sous le pointeur.
      frozen = Object.fromEntries(
        [...document.querySelectorAll<HTMLElement>('[data-section]')].map((el) => [el.dataset.section, el.offsetHeight]),
      );
      const section = layout.find((s) => s.id === p.section);
      const cell = section ? cellOf(section, p.tile) : { x: 0, y: 0 };
      drag = { id: p.tile.id, section: p.section, x: cell.x, y: cell.y };
    }
    const target = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-section]');
    if (!target) return;
    const rect = target.getBoundingClientRect();
    const icon = p.tile.icon_slot !== null;
    const step = icon ? 1 : SUB;
    const w = icon ? 1 : Math.min(p.tile.width, cols) * SUB;
    const colStep = ((rect.width + grid.gap) / (cols * SUB)) * step;
    const x = Math.min(cols * SUB - w, Math.max(0, Math.round((event.clientX - p.dx - rect.left) / colStep) * step));
    const y = Math.max(0, Math.round((event.clientY - p.dy - rect.top) / (grid.row + grid.gap)));
    const section = Number(target.dataset.section);
    // Une tuile partagée reste dans sa section ; un utilisateur range les siennes dans ses propres sections.
    if (section !== p.section && !(editableSection(p.section) && editableSection(section))) return;
    if (drag.section !== section || drag.x !== x || drag.y !== y) drag = { id: drag.id, section, x, y };
  }

  const swallow = (event: Event) => {
    event.stopPropagation();
    event.preventDefault();
  };

  function pressEnd() {
    const p = press;
    const d = drag;
    stopPress();
    if (!p || !d) return;
    // Le relâchement ne doit pas ouvrir la fenêtre de la tuile.
    window.addEventListener('click', swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener('click', swallow, { capture: true }), 0);
    const next = settle(view, [...new Set([p.section, d.section])], { [d.section]: d });
    drag = null;
    frozen = {};
    void save(next);
  }

  function pressCancel() {
    stopPress();
    drag = null;
    frozen = {};
  }

  function pressKey(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !drag) return;
    event.preventDefault();
    pressCancel();
  }

  function stopPress() {
    press = null;
    window.removeEventListener('pointermove', pressMove);
    window.removeEventListener('pointerup', pressEnd);
    window.removeEventListener('pointercancel', pressCancel);
    window.removeEventListener('keydown', pressKey);
  }

  $effect(() => stopPress);

  async function focusHandle(tileId: number) {
    await tick();
    document.querySelector<HTMLElement>(`[data-handle="${tileId}"]`)?.focus();
  }

  // Flèches : échange avec la tuile collée de ce côté, sinon une case plus loin ; depuis le haut ou le bas de la
  // section, passage à la section voisine. Une icône n'échange sa place de côté qu'avec une autre icône : elle avance
  // d'un quart de case.
  async function keyMove(event: KeyboardEvent, tile: Tile, section: Section) {
    const steps: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const step = steps[event.key];
    if (!step) return;
    event.preventDefault();
    const [dx, dy] = step;
    const icon = tile.icon_slot !== null;
    const me = cellOf(section, tile);
    const pos = new Map(section.tiles.map((x) => [x.id, { ...cellOf(section, x) }]));
    const rows = (c: Cell) => c.y < me.y + me.h && me.y < c.y + c.h;
    const columns = (c: Cell) => c.x < me.x + me.w && me.x < c.x + c.w;
    const touching = (c: Cell) =>
      dx < 0
        ? c.x + c.w === me.x && rows(c)
        : dx > 0
          ? c.x === me.x + me.w && rows(c)
          : dy < 0
            ? c.y + c.h === me.y && columns(c)
            : c.y === me.y + me.h && columns(c);
    const neighbour = [...pos]
      .filter(
        ([id, c]) =>
          id !== tile.id &&
          touching(c) &&
          (dx === 0 || (section.tiles.find((x) => x.id === id)?.icon_slot !== null) === icon),
      )
      .sort(([, a], [, b]) => a.y - b.y || a.x - b.x)[0]?.[1];
    const mine = pos.get(tile.id)!;
    let next: Section[] | null = null;
    if (neighbour) {
      if (dx < 0) [mine.x, neighbour.x] = [neighbour.x, neighbour.x + me.w];
      else if (dx > 0) [neighbour.x, mine.x] = [me.x, me.x + neighbour.w];
      else if (dy < 0) [mine.y, neighbour.y] = [neighbour.y, neighbour.y + me.h];
      else [neighbour.y, mine.y] = [me.y, me.y + neighbour.h];
    } else if (dx !== 0) {
      mine.x = Math.min(cols * SUB - me.w, Math.max(0, me.x + dx * (icon ? 1 : SUB)));
      if (mine.x === me.x) return;
    }
    if (neighbour || dx !== 0) {
      const moved = view.map((s) =>
        s.id === section.id
          ? {
              ...s,
              tiles: s.tiles.map((x) => {
                const c = pos.get(x.id)!;
                return { ...x, x: Math.floor(c.x / SUB), y: c.y, icon_slot: x.icon_slot === null ? null : c.x % SUB };
              }),
            }
          : s,
      );
      next = settle(moved, [section.id], neighbour ? {} : { [section.id]: { id: tile.id, x: mine.x, y: mine.y } });
    } else {
      const si = view.findIndex((s) => s.id === section.id);
      const target = view[si + dy];
      if (!target || !(section.editable && target.editable)) return;
      const bottom = Math.max(0, ...[...(arranged.get(target.id)?.cells.values() ?? [])].map((c) => c.y + c.h));
      const moved = view.map((s) =>
        s.id === section.id
          ? { ...s, tiles: s.tiles.filter((x) => x.id !== tile.id) }
          : s.id === target.id
            ? { ...s, tiles: [...s.tiles, tile] }
            : s,
      );
      next = settle(moved, [section.id, target.id], { [target.id]: { id: tile.id, x: me.x, y: dy < 0 ? bottom : 0 } });
    }
    const saving = save(next);
    await focusHandle(tile.id);
    await saving;
    await focusHandle(tile.id);
  }

  const editableSection = (id: number) => !!layout.find((s) => s.id === id)?.editable;

  async function moveSection(index: number, delta: number) {
    const next = [...layout];
    const [section] = next.splice(index, 1);
    next.splice(index + delta, 0, section!);
    await save(next);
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

  function setColumns(count: number) {
    columns = count;
    void save(settle(layout, layout.map((s) => s.id)));
  }

  async function deleteSection(section: Section) {
    if (await ask(t.confirmDeleteSection(section.name || t.untitledSection, section.tiles.length)))
      void run(() => api.deleteSection(section.id));
  }
</script>

<div class="board-area" bind:clientWidth={areaWidth}>
  <div class="board" style:max-width="{boardWidth}px">
    {#if editing}
      <div class="layout-bar">
        <p class="hint">{t.dragHint}{admin ? '' : ` ${t.memberEditHint}`}</p>
        <div class="columns" role="group" aria-label={t.columns}>
          <span>{t.columns}</span>
          <button
            class="btn btn-ghost"
            type="button"
            aria-label={t.fewerColumns}
            title={t.fewerColumns}
            disabled={cols <= 1}
            onclick={() => setColumns(cols - 1)}>−</button
          >
          <output aria-live="polite">{cols}</output>
          <button
            class="btn btn-ghost"
            type="button"
            aria-label={t.moreColumns}
            title={t.moreColumns}
            disabled={cols >= screenCols}
            onclick={() => setColumns(cols + 1)}>+</button
          >
        </div>
      </div>
    {/if}

    {#each view as section, si (section.id)}
      {@const placement = arranged.get(section.id)}
      <section class="section" aria-label={section.name || undefined}>
        {#if editing}
          <div class="section-head">
            {#if section.editable}
              <input
                class="input section-name"
                value={section.name}
                placeholder={t.untitledSection}
                aria-label={t.sectionName}
                maxlength="60"
                onchange={(e) => renameSection(section, e.currentTarget.value)}
              />
            {:else}
              <h2 class="section-title shared">{section.name || t.untitledSection}</h2>
            {/if}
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
            {#if admin}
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
            {/if}
            {#if section.editable}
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
            {/if}
          </div>
          {#if !section.editable}
            <p class="hint">{t.sharedSection}</p>
          {/if}
          {#if placement?.reflowed}
            <p class="hint">{t.layoutReflowed}</p>
          {/if}
        {:else if section.name}
          <h2 class="section-title">{section.name}</h2>
        {/if}

        <!-- Glisser au pointeur ; l'équivalent clavier est sur la poignée de chaque tuile. -->
        <div
          class="tiles {tileSize}"
          data-section={section.id}
          style:--cols={cols * SUB}
          style:--row="{grid.row}px"
          style:--gap="{grid.gap}px"
          style:min-height={frozen[section.id] ? `${frozen[section.id]}px` : null}
        >
          {#each section.tiles as tile (tile.id)}
            {@const c = placement?.cells.get(tile.id) ?? { x: 0, y: 0, w: 1, h: 1 }}
            {#if editing}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="tile editing"
                class:icon={isIcon(tile)}
                class:dragging={drag?.id === tile.id}
                class:resizing={preview?.id === tile.id}
                style:grid-column="{c.x + 1} / span {c.w}"
                style:grid-row="{c.y + 1} / span {c.h}"
                onpointerdown={(e) => pressStart(e, tile, section)}
                ondragstart={(e) => e.preventDefault()}
              >
                {#if section.editable}
                  <button
                    class="tile-main"
                    type="button"
                    aria-label={t.editTile(tile.name)}
                    title={isIcon(tile) ? tile.name : undefined}
                    onclick={() => onedittile(tile, section.id)}
                  >
                    {@render editingBody(tile)}
                  </button>
                {:else}
                  <span class="tile-main" title={isIcon(tile) ? tile.name : undefined}>{@render editingBody(tile)}</span>
                {/if}
                <button
                  class="handle"
                  type="button"
                  data-handle={tile.id}
                  aria-label={t.moveTile(tile.name)}
                  onkeydown={(e) => keyMove(e, tile, section)}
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
                <button
                  class="resize"
                  type="button"
                  aria-label={t.resizeTile(tile.name)}
                  title={t.resizeHint}
                  onpointerdown={(e) => resizeStart(e, tile, section)}
                  onpointermove={resizeMove}
                  onpointerup={() => resizeEnd(tile, section, true)}
                  onpointercancel={() => resizeEnd(tile, section, false)}
                  ondblclick={() => resetSize(tile, section)}
                  onkeydown={(e) => resizeKey(e, tile, section)}
                >
                  <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"
                    ><path d="M14 5 5 14M14 10l-4 4" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg
                  >
                </button>
                {#if preview?.id === tile.id}
                  <span class="size-label">{preview.icon ? t.iconOnly : `${c.w / SUB} × ${preview.height ?? t.auto}`}</span>
                {/if}
              </div>
            {:else if isIcon(tile)}
              <svelte:element
                this={tile.url ? 'a' : 'div'}
                class="tile icon"
                style:grid-column="{c.x + 1} / span {c.w}"
                style:grid-row="{c.y + 1} / span {c.h}"
                href={tile.url || undefined}
                target={tile.url && tile.new_tab ? '_blank' : undefined}
                rel={tile.url ? 'noopener noreferrer' : undefined}
                role={tile.url ? undefined : 'img'}
                title={tile.name}
                aria-label={tile.name}
              >
                {@render statusDot(tile)}
                <TileIcon icon={tile.icon} name={tile.name} size={iconOnlySize} />
              </svelte:element>
            {:else if !tile.url}
              <div
                class="tile listed"
                class:fixed={tile.height !== null}
                style:grid-column="{c.x + 1} / span {c.w}"
                style:grid-row="{c.y + 1} / span {c.h}"
              >
                <div class="body" {@attach tile.height === null && fitRows(tile.id)}>
                  <div class="head">
                    <TileIcon icon={tile.icon} name={tile.name} size={24} />
                    <span class="name" title={tile.description || undefined}>{tile.name}</span>
                  </div>
                  <div class="content">
                    <WidgetTile {tile} live={live?.tiles[tile.id]} {admin} full={tile.height !== null} />
                  </div>
                </div>
              </div>
            {:else if hasControls(tile)}
              {@const lt = live?.tiles[tile.id]}
              <div
                class="tile with-controls"
                class:fixed={tile.height !== null}
                style:grid-column="{c.x + 1} / span {c.w}"
                style:grid-row="{c.y + 1} / span {c.h}"
              >
                {@render statusDot(tile)}
                <div class="body" {@attach tile.height === null && fitRows(tile.id)}>
                  <a
                    class="tile-link"
                    href={tile.url}
                    target={tile.new_tab ? '_blank' : undefined}
                    rel="noopener noreferrer"
                    title={tile.description || tile.url}
                  >
                    {@render tileBody(tile, false)}
                  </a>
                  {@render tileLists(tile)}
                  <div class="controls">
                    {#each lt?.toggles ?? [] as toggle (toggle.action)}
                      <TileToggle tile={tile.id} {toggle} ondone={onlive} {onnotice} />
                    {/each}
                    {#if commandsOf(tile).length}
                      <div class="commands">
                        {#each commandsOf(tile) as command (command.id)}
                          <TileCommand tile={tile.id} {command} ondone={onlive} {onnotice} />
                        {/each}
                      </div>
                    {/if}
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
              </div>
            {:else}
              {@const tall = c.h > 1 && !live?.tiles[tile.id]?.widgets?.length}
              <a
                class="tile"
                class:fixed={tile.height !== null}
                class:listed={listsOf(tile).length > 0}
                class:tall
                style:grid-column="{c.x + 1} / span {c.w}"
                style:grid-row="{c.y + 1} / span {c.h}"
                href={tile.url}
                target={tile.new_tab ? '_blank' : undefined}
                rel="noopener noreferrer"
                title={tile.description || tile.url}
              >
                {@render statusDot(tile)}
                {#if listsOf(tile).length}
                  <span class="body" {@attach tile.height === null && fitRows(tile.id)}>
                    <span class="tile-link">{@render tileBody(tile, false)}</span>
                    {@render tileLists(tile)}
                  </span>
                {:else}
                  <span class="body" {@attach tile.height === null && fitRows(tile.id)}>{@render tileBody(tile, tall)}</span>
                {/if}
              </a>
            {/if}
          {/each}
          {#if editing && section.editable}
            {@const slot = firstFree(placement?.cells.values() ?? [], cols * SUB, SUB, 1, SUB)}
            <button
              class="tile add"
              type="button"
              style:grid-column="{slot.x + 1} / span {SUB}"
              style:grid-row="{slot.y + 1} / span 1"
              onclick={() => onaddtile(section.id)}
            >
              <span class="plus" aria-hidden="true">+</span>
              <span class="name">{t.addTile}</span>
            </button>
          {/if}
        </div>
      </section>
    {/each}

    {#snippet editingBody(tile: Tile)}
      {@render statusDot(tile)}
      {#if isIcon(tile)}
        <TileIcon icon={tile.icon} name={tile.name} size={iconOnlySize} />
      {:else}
        <TileIcon icon={tile.icon} name={tile.name} size={iconSize} />
        <span class="text"><span class="name">{tile.name}</span></span>
        <AccessBadge access={tile.access} />
      {/if}
    {/snippet}

    {#snippet tileBody(tile: Tile, tall: boolean)}
      <TileIcon icon={tile.icon} name={tile.name} size={tall ? Math.round(iconSize * 1.5) : iconSize} />
      <span class="text">
        <span class="name">{tile.name}</span>
        {#if live?.tiles[tile.id]?.widgets?.length}
          <TileStats live={live.tiles[tile.id]} {admin} />
        {:else if tile.description && tileSize !== 'small'}<span class="desc">{tile.description}</span>{/if}
      </span>
    {/snippet}

    {#snippet tileLists(tile: Tile)}
      {#each listsOf(tile) as widget (widget.id)}
        <span class="content">
          <TileRows tile={tile.id} {widget} app={tile.app_id} full={tile.height !== null} />
        </span>
      {/each}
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
  </div>
</div>

<style>
  .board {
    display: grid;
    gap: 28px;
    margin-inline: auto;
  }
  .hint {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .layout-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 24px;
  }
  .layout-bar .hint {
    flex: 1 1 320px;
    margin: 0;
  }
  .columns {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 0.85rem;
    color: var(--muted);
  }
  .columns output {
    min-width: 2ch;
    text-align: center;
    color: var(--text);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .columns .btn {
    padding: 2px 10px;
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
  .section-title.shared {
    flex: 1;
    min-width: 0;
    margin: 0;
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
    gap: var(--gap);
    grid-template-columns: repeat(var(--cols), minmax(0, 1fr));
    grid-auto-rows: var(--row);
    min-height: 20px;
  }
  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: center;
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
  }
  .large .tile {
    padding: 18px;
  }
  .tile.fixed {
    overflow: hidden;
  }
  .body {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .small .body {
    gap: 10px;
  }
  .tile.with-controls.fixed {
    justify-content: flex-start;
  }
  .with-controls .body {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }
  .fixed .body {
    flex-shrink: 1;
    min-height: 0;
  }
  .listed .body {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }
  .tile.listed.fixed {
    justify-content: flex-start;
  }
  .listed .head {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
  }
  .content {
    display: block;
    min-width: 0;
  }
  .fixed .content {
    min-height: 0;
    overflow: auto;
  }
  .tall .body {
    flex-direction: column;
    text-align: center;
  }
  .tall .text {
    max-width: 100%;
  }
  .tall .desc {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    white-space: normal;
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
    align-content: start;
    gap: 8px;
    padding-top: 10px;
    border-top: 1px solid var(--border);
  }
  .fixed .controls {
    min-height: 0;
    overflow: auto;
  }
  .favorites {
    display: grid;
    gap: 2px;
  }
  .commands {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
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
    flex-direction: row;
    padding: 0;
    cursor: grab;
    border-style: dashed;
    user-select: none;
  }
  .tile.editing.resizing {
    border-style: solid;
    border-color: var(--accent);
  }
  .resize {
    position: absolute;
    right: 0;
    bottom: 0;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    cursor: nwse-resize;
    touch-action: none;
  }
  .resize:hover,
  .resize:focus-visible,
  .resizing .resize {
    color: var(--accent);
  }
  .size-label {
    position: absolute;
    left: 8px;
    bottom: 6px;
    padding: 1px 8px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-text);
    font-size: 0.75rem;
    font-weight: 600;
    pointer-events: none;
  }
  .tile.dragging {
    z-index: 1;
    border-style: solid;
    border-color: var(--accent);
    background: var(--surface);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.25);
    cursor: grabbing;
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
  .tile.icon {
    justify-self: center;
    align-self: center;
    align-items: center;
    width: min(100%, var(--row));
    aspect-ratio: 1;
    padding: 0;
  }
  .tile.icon .dot {
    top: 4px;
    right: 4px;
  }
  .tile.editing.icon .tile-main {
    justify-content: center;
    padding: 0;
  }
  .tile.editing.icon .handle {
    position: absolute;
    top: 0;
    left: 0;
    width: 18px;
    height: 18px;
    border: 0;
  }
  .tile.editing.icon .size-label {
    left: 50%;
    bottom: -10px;
    transform: translateX(-50%);
    white-space: nowrap;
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
    touch-action: none;
  }
  .handle:focus-visible {
    color: var(--accent);
  }
  .tile.add {
    flex-direction: row;
    align-items: center;
    gap: 12px;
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
