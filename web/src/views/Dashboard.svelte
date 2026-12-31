<script lang="ts">
  import { onMount } from 'svelte';
  import {
    ApiError,
    api,
    type CatalogData,
    type DashboardData,
    type LiveData,
    type Session,
    type Tile,
    type TileInput,
  } from '../lib/api';
  import AccessBadge from '../lib/AccessBadge.svelte';
  import AccountDialog from '../lib/AccountDialog.svelte';
  import AppPanel from '../lib/AppPanel.svelte';
  import { applyAppearance, clearWallpaper } from '../lib/appearance';
  import AppearanceDialog from '../lib/AppearanceDialog.svelte';
  import BackupDialog from '../lib/BackupDialog.svelte';
  import BoardView from '../lib/BoardView.svelte';
  import { brand } from '../lib/brand.svelte';
  import ForecastDialog from '../lib/ForecastDialog.svelte';
  import InfoBar from '../lib/InfoBar.svelte';
  import Logo from '../lib/Logo.svelte';
  import SearchPalette from '../lib/SearchPalette.svelte';
  import SsoDialog from '../lib/SsoDialog.svelte';
  import TileDialog from '../lib/TileDialog.svelte';
  import UsersDialog from '../lib/UsersDialog.svelte';
  import WeatherDialog from '../lib/WeatherDialog.svelte';
  import VisibilityDialog from '../lib/VisibilityDialog.svelte';
  import { ask } from '../lib/confirm.svelte';
  import { errorText, greeting, region, t } from '../lib/i18n';

  let {
    session,
    welcome = '',
    onLogout,
    onLogin,
    onSession,
  }: {
    session: Session;
    /** Message à montrer à l'ouverture. */
    welcome?: string;
    onLogout: () => void;
    onLogin: () => void;
    onSession: (s: Session) => void;
  } = $props();
  // Visiteur sans compte quand l'accès invité est ouvert.
  const user = $derived(session.user);

  let data = $state<DashboardData | null>(null);
  let loadError = $state('');
  let notice = $state('');
  let catalog = $state<CatalogData | null>(null);
  // svelte-ignore state_referenced_locally
  let activeId = $state<number | null>(readHash() ?? session.user?.prefs.home_board ?? null);
  let editing = $state(false);
  let searchOpen = $state(false);
  let appearanceOpen = $state(false);
  let accountOpen = $state(false);
  let weatherOpen = $state(false);
  let forecastOpen = $state(false);
  let usersOpen = $state(false);
  let ssoOpen = $state(false);
  let backupOpen = $state(false);
  let boardVisibilityOpen = $state(false);
  // sectionId 0 : le tableau est vide, une section sans titre sera créée à l'enregistrement.
  let tileDialog = $state<{ sectionId: number; tile?: Tile } | null>(null);
  let now = $state(new Date());
  let menuOpen = $state(false);
  let menu: HTMLElement | undefined = $state();
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  let live = $state<LiveData | null>(null);
  let panelTile = $state<Tile | null>(null);
  let liveTimer: ReturnType<typeof setTimeout> | undefined;

  const board = $derived(data?.boards.find((b) => b.id === activeId) ?? data?.boards[0]);
  const hasTiles = $derived(board?.sections.some((s) => s.tiles.length > 0) ?? false);
  const groups = $derived(data?.groups ?? []);
  const unraidTiles = $derived(
    (data?.boards ?? [])
      .flatMap((b) => b.sections.flatMap((s) => s.tiles))
      .filter((x) => x.app_id === 'unraid' && x.integration && !x.integration.missing_secret),
  );
  const sectionChoices = $derived(
    (data?.boards ?? []).flatMap((b) =>
      b.sections.filter((s) => s.editable).map((s) => ({
        id: s.id,
        label: [data!.boards.length > 1 ? b.name : '', s.name || t.untitledSection].filter(Boolean).join(' › '),
      })),
    ),
  );
  const dialogOpen = $derived(
    searchOpen ||
      appearanceOpen ||
      accountOpen ||
      weatherOpen ||
      forecastOpen ||
      usersOpen ||
      ssoOpen ||
      backupOpen ||
      boardVisibilityOpen ||
      tileDialog !== null ||
      panelTile !== null,
  );
  const time = $derived(now.toLocaleTimeString(region, { hour: '2-digit', minute: '2-digit' }));
  const date = $derived(now.toLocaleDateString(region, { weekday: 'long', day: 'numeric', month: 'long' }));
  const initials = $derived(
    (user?.display_name ?? '')
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((part) => part[0]!.toUpperCase())
      .join(''),
  );

  function readHash(): number | null {
    const match = /^#b(\d+)$/.exec(location.hash);
    return match ? Number(match[1]) : null;
  }

  function setData(d: DashboardData) {
    data = d;
    applyAppearance(d.appearance);
    brand.set({ name: d.appearance.name, logo: d.appearance.logo?.replace('upload:', '') ?? null });
    clearTimeout(liveTimer);
    liveTimer = setTimeout(refreshLive, 300);
  }

  // Le serveur ne rafraîchit statut et widgets que lorsqu'on les lui demande : un onglet caché ne demande rien.
  async function refreshLive() {
    clearTimeout(liveTimer);
    liveTimer = setTimeout(refreshLive, 30_000);
    if (document.hidden) return;
    const started = Date.now();
    try {
      live = await api.live();
      clearTimeout(liveTimer);
      liveTimer = setTimeout(refreshLive, Math.max(1000, live.next_ms - (Date.now() - started)));
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) onLogout();
    }
  }

  function fail(e: unknown) {
    if (e instanceof ApiError && e.status === 401) return onLogout();
    if (e instanceof ApiError && e.code === 'layout_outdated') void load();
    notify(errorText(e));
  }

  function notify(message: string) {
    notice = message;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 6000);
  }

  async function load() {
    try {
      setData(await api.dashboard());
      loadError = '';
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) return onLogout();
      loadError = errorText(e);
    }
  }

  onMount(() => {
    void load();
    if (welcome) notify(welcome);
    // Les administrateurs ont besoin du catalogue pour savoir quelles tuiles ont un panneau.
    if (session.user?.is_admin)
      api
        .catalog()
        .then((c) => (catalog ??= c))
        .catch(() => {});
    const timer = setInterval(() => (now = new Date()), 1000);
    const onVisible = () => {
      if (!document.hidden) void refreshLive();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      clearInterval(timer);
      clearTimeout(liveTimer);
      clearWallpaper();
      document.removeEventListener('visibilitychange', onVisible);
    };
  });

  function selectBoard(id: number) {
    activeId = id;
    history.replaceState(null, '', `#b${id}`);
  }

  async function run(action: () => Promise<DashboardData>) {
    try {
      setData(await action());
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }

  async function addBoard() {
    if (await run(() => api.createBoard(t.newBoardName))) selectBoard(data!.boards.at(-1)!.id);
  }

  function renameBoard(name: string) {
    if (board && name.trim() !== board.name) void run(() => api.renameBoard(board.id, name));
  }

  async function deleteBoard() {
    if (!board || !(await ask(t.confirmDeleteBoard(board.name)))) return;
    const id = board.id;
    if (await run(() => api.deleteBoard(id))) selectBoard(data!.boards[0]!.id);
  }

  async function openTileDialog(sectionId: number, tile?: Tile) {
    try {
      catalog ??= await api.catalog();
      tileDialog = { sectionId, tile };
    } catch (e) {
      fail(e);
    }
  }

  async function withSection(input: TileInput) {
    if (input.section_id !== 0 || !board) return;
    const d = await api.createSection(board.id, '');
    setData(d);
    input.section_id = d.boards.find((b) => b.id === board.id)!.sections.at(-1)!.id;
  }

  async function addSuggested(input: TileInput): Promise<number> {
    await withSection(input);
    setData(await api.createTile(input));
    return input.section_id;
  }

  async function saveTile(input: TileInput) {
    await withSection(input);
    const editingTile = tileDialog?.tile;
    setData(editingTile ? await api.updateTile(editingTile.id, input) : await api.createTile(input));
    tileDialog = null;
  }

  async function deleteTile() {
    const tile = tileDialog?.tile;
    if (!tile) return;
    setData(await api.deleteTile(tile.id));
    tileDialog = null;
  }

  async function logout() {
    try {
      await api.logout();
    } finally {
      onLogout();
    }
  }

  function openFromMenu(open: () => void) {
    menuOpen = false;
    open();
  }

  function onWindowClick(event: MouseEvent) {
    if (menuOpen && menu && !menu.contains(event.target as Node)) menuOpen = false;
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') menuOpen = false;
    const typing = event.target instanceof HTMLElement && event.target.closest('input, textarea, select, [contenteditable]');
    if (typing || dialogOpen) return;
    if (event.key === '/' || ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k')) {
      event.preventDefault();
      searchOpen = true;
    }
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onKeydown} onhashchange={() => (activeId = readHash() ?? activeId)} />

<div class="shell">
  <header class="topbar">
    <div class="brand">
      <Logo size={30} />
      <span>{brand.name}</span>
    </div>

    {#if data && (data.boards.length > 1 || editing)}
      <nav class="tabs" aria-label={t.boards}>
        {#each data.boards as b (b.id)}
          <a
            href="#b{b.id}"
            class="tab"
            class:active={b.id === board?.id}
            aria-current={b.id === board?.id ? 'page' : undefined}
            onclick={(e) => {
              e.preventDefault();
              selectBoard(b.id);
            }}>{b.name}</a
          >
        {/each}
        {#if editing && user?.is_admin}
          <button class="tab add" type="button" aria-label={t.addBoard} title={t.addBoard} onclick={addBoard}>+</button>
        {/if}
      </nav>
    {/if}

    <div class="actions">
      <button class="btn btn-ghost" type="button" aria-keyshortcuts="/" onclick={() => (searchOpen = true)}>
        <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
          ><circle cx="11" cy="11" r="7" fill="none" stroke="currentColor" stroke-width="2" /><path
            d="M20 20l-4-4"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
          /></svg
        >
        <span class="label">{t.search}</span>
        <kbd class="label">/</kbd>
      </button>
      {#if user}
        <button
          class="btn {editing ? 'btn-primary' : 'btn-ghost'}"
          type="button"
          aria-pressed={editing}
          onclick={() => (editing = !editing)}
        >
          <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
            ><path
              d="M4 20h4L19 9l-4-4L4 16v4zM13 7l4 4"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linejoin="round"
            /></svg
          >
          <span class="label">{editing ? t.done : t.edit}</span>
        </button>
      {/if}
      {#if user}
        <div class="account" bind:this={menu}>
          <button
            class="avatar-btn"
            type="button"
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            aria-label={t.account}
            onclick={() => (menuOpen = !menuOpen)}
          >
            <span class="avatar" aria-hidden="true">{initials}</span>
          </button>
          {#if menuOpen}
            <div class="menu card" role="menu">
              <div class="menu-head">
                <strong>{user.display_name}</strong>
                <span>@{user.username}{user.is_admin ? ` · ${t.admin}` : ''}</span>
              </div>
              <button class="menu-item" role="menuitem" type="button" onclick={() => openFromMenu(() => (accountOpen = true))}
                >{t.myAccount}</button
              >
              {#if user.is_admin}
                <button class="menu-item" role="menuitem" type="button" onclick={() => openFromMenu(() => (usersOpen = true))}
                  >{t.users}</button
                >
                <button class="menu-item" role="menuitem" type="button" onclick={() => openFromMenu(() => (ssoOpen = true))}
                  >{t.sso}</button
                >
                <button
                  class="menu-item"
                  role="menuitem"
                  type="button"
                  onclick={() => openFromMenu(() => (appearanceOpen = true))}>{t.appearance}</button
                >
                <button class="menu-item" role="menuitem" type="button" onclick={() => openFromMenu(() => (backupOpen = true))}
                  >{t.backup}</button
                >
              {/if}
              <button class="menu-item" role="menuitem" type="button" onclick={logout}>{t.logout}</button>
            </div>
          {/if}
        </div>
      {:else}
        <button class="btn btn-primary" type="button" onclick={onLogin}>{t.signIn}</button>
      {/if}
    </div>
  </header>

  <main>
    {#if data && (data.appearance.show_clock || data.appearance.show_greeting || live?.weather || live?.resources || (editing && user))}
      <section class="hero">
        {#if data.appearance.show_clock}
          <p class="time">{time}</p>
          <p class="date">{date}</p>
        {/if}
        {#if data.appearance.show_greeting}
          <h1>{greeting(now)}{user ? `, ${user.display_name}` : ''}</h1>
        {/if}
        {#if live}
          <InfoBar
            {live}
            place={user?.prefs.weather?.name}
            onweather={editing && user ? () => (weatherOpen = true) : undefined}
            onforecast={() => (forecastOpen = true)}
          />
        {/if}
      </section>
    {/if}

    {#if loadError}
      <div class="card empty">
        <p class="alert" role="alert">{loadError}</p>
        <button class="btn btn-primary" type="button" onclick={load}>{t.retry}</button>
      </div>
    {:else if data && board}
      {#if editing && user?.is_admin}
        <div class="board-bar">
          <label for="board-name">{t.boardName}</label>
          <input
            id="board-name"
            class="input"
            value={board.name}
            maxlength="40"
            onchange={(e) => renameBoard(e.currentTarget.value)}
          />
          <AccessBadge access={board.access} />
          <button class="btn btn-ghost small" type="button" onclick={() => (boardVisibilityOpen = true)}>{t.visibility}</button>
          {#if data.boards.length > 1}
            <button class="btn btn-danger small" type="button" onclick={deleteBoard}>{t.deleteBoard}</button>
          {/if}
        </div>
      {/if}

      {#if hasTiles || editing}
        <BoardView
          {board}
          {editing}
          {groups}
          {live}
          admin={!!user?.is_admin}
          apps={catalog?.apps ?? []}
          onpanel={(tile) => (panelTile = tile)}
          onlive={() => void refreshLive()}
          onnotice={notify}
          tileSize={data.appearance.tile_size}
          onchange={setData}
          onerror={fail}
          onaddtile={(sectionId) => openTileDialog(sectionId)}
          onedittile={(tile, sectionId) => openTileDialog(sectionId, tile)}
        />
      {:else}
        {@render emptyState()}
      {/if}
    {:else if data}
      {@render emptyState()}
    {/if}
  </main>

  <footer>Horizon {session.version}</footer>
</div>

{#snippet emptyState()}
  <section class="card empty">
    <div class="empty-icon" aria-hidden="true">
      <svg viewBox="0 0 24 24" width="28" height="28"
        ><path
          fill="none"
          stroke="currentColor"
          stroke-width="1.8"
          stroke-linejoin="round"
          d="M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z"
        /></svg
      >
    </div>
    <h2>{t.emptyTitle}</h2>
    <p>{user?.is_admin ? t.emptyAdminLead : user ? `${t.nothingVisible} ${t.memberEmptyLead}` : t.guestNothing}</p>
    {#if user && board}
      <button
        class="btn btn-primary"
        type="button"
        onclick={() => openTileDialog(board.sections.find((s) => s.editable)?.id ?? 0)}
        >+ {user.is_admin ? t.addApp : t.addLink}</button
      >
    {/if}
  </section>
{/snippet}

{#if searchOpen && data}
  <SearchPalette boards={data.boards} engine={user?.prefs.search ?? null} onclose={() => (searchOpen = false)} />
{/if}

{#if appearanceOpen && data}
  <AppearanceDialog
    appearance={data.appearance}
    onsave={async (a) => {
      setData(await api.setAppearance(a));
      appearanceOpen = false;
    }}
    onclose={() => (appearanceOpen = false)}
  />
{/if}

{#if backupOpen}
  <BackupDialog onimported={setData} onclose={() => (backupOpen = false)} />
{/if}

{#if accountOpen && user}
  <AccountDialog
    {user}
    sso={session.sso}
    boards={data?.boards ?? []}
    onsaved={(s) => {
      onSession(s);
      void refreshLive();
    }}
    onclose={() => (accountOpen = false)}
  />
{/if}

{#if weatherOpen && user}
  <WeatherDialog
    {user}
    onsaved={(s) => {
      onSession(s);
      void refreshLive();
    }}
    onclose={() => (weatherOpen = false)}
  />
{/if}

{#if forecastOpen && live?.weather}
  <ForecastDialog weather={live.weather} onclose={() => (forecastOpen = false)} />
{/if}

{#if ssoOpen}
  <SsoDialog
    onsaved={() => api.session().then(onSession, () => {})}
    onclose={() => (ssoOpen = false)}
  />
{/if}

{#if usersOpen && user}
  <UsersDialog
    me={user.id}
    onclose={() => {
      usersOpen = false;
      void load();
    }}
  />
{/if}

{#if boardVisibilityOpen && board}
  {@const target = board}
  <VisibilityDialog
    title={t.boardVisibility}
    access={target.access}
    {groups}
    onsave={async (access) => {
      setData(await api.setVisibility('board', target.id, access));
      boardVisibilityOpen = false;
    }}
    onclose={() => (boardVisibilityOpen = false)}
  />
{/if}

{#if tileDialog && catalog}
  <TileDialog
    admin={!!user?.is_admin}
    catalog={catalog.apps}
    sites={catalog.sites}
    {groups}
    sections={tileDialog.sectionId === 0 ? [] : sectionChoices}
    sectionId={tileDialog.sectionId}
    tile={tileDialog.tile}
    servers={user?.is_admin ? unraidTiles : []}
    onsave={saveTile}
    onadd={user?.is_admin ? addSuggested : undefined}
    ondelete={tileDialog.tile ? deleteTile : undefined}
    onclose={() => (tileDialog = null)}
  />
{/if}

{#if panelTile && catalog}
  {@const app = catalog.apps.find((a) => a.id === panelTile?.app_id)}
  {#if app}
    <AppPanel
      tile={panelTile}
      {app}
      status={live?.tiles[panelTile.id]?.status}
      onclose={() => (panelTile = null)}
      ondone={(favoritesChanged) => {
        if (favoritesChanged) void load();
        else void refreshLive();
      }}
    />
  {/if}
{/if}

{#if notice}
  <p class="toast alert" role="alert">{notice}</p>
{/if}

<style>
  .shell {
    min-height: 100vh;
    display: grid;
    grid-template-rows: auto 1fr auto;
    padding: 0 clamp(16px, 3vw, 48px);
  }
  .topbar {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 700;
    flex: none;
  }
  .tabs {
    display: flex;
    gap: 4px;
    overflow-x: auto;
    min-width: 0;
    scrollbar-width: none;
  }
  .tab {
    flex: none;
    padding: 6px 12px;
    border-radius: 999px;
    border: 1px solid transparent;
    background: none;
    color: var(--muted);
    font-weight: 600;
    text-decoration: none;
    cursor: pointer;
    white-space: nowrap;
  }
  .tab:hover {
    color: var(--text);
  }
  .tab.active {
    color: var(--text);
    background: var(--surface);
    border-color: var(--border);
  }
  .tab.add {
    border: 1px dashed var(--border);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
    flex: none;
  }
  kbd {
    font: inherit;
    font-size: 0.75rem;
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--muted);
  }
  .account {
    position: relative;
  }
  .avatar-btn {
    padding: 3px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface);
    cursor: pointer;
  }
  .avatar {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 0.8rem;
    font-weight: 700;
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 8px);
    min-width: 220px;
    padding: 6px;
    z-index: 10;
  }
  .menu-head {
    display: grid;
    padding: 8px 10px 10px;
    border-bottom: 1px solid var(--border);
    margin-bottom: 6px;
  }
  .menu-head span {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .menu-item {
    width: 100%;
    text-align: left;
    padding: 8px 10px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    cursor: pointer;
  }
  .menu-item:hover,
  .menu-item:focus-visible {
    background: var(--surface-2);
  }
  main {
    display: grid;
    align-content: start;
    gap: 28px;
    padding: 24px 0 40px;
  }
  .hero {
    text-align: center;
    padding: 12px 0 4px;
  }
  .time {
    font-size: clamp(3rem, 10vw, 4.6rem);
    font-weight: 300;
    letter-spacing: -0.03em;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }
  .date {
    color: var(--muted);
    margin-top: 8px;
  }
  .date::first-letter {
    text-transform: uppercase;
  }
  h1 {
    margin-top: 16px;
    font-size: clamp(1.3rem, 3.5vw, 1.8rem);
    font-weight: 600;
  }
  .board-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .board-bar label {
    font-weight: 600;
  }
  .board-bar .input {
    max-width: 280px;
  }
  .empty {
    max-width: 540px;
    width: 100%;
    margin: 0 auto;
    padding: 36px 24px;
    text-align: center;
    display: grid;
    justify-items: center;
    gap: 10px;
    border-style: dashed;
    box-shadow: none;
    background: color-mix(in srgb, var(--surface) 60%, transparent);
  }
  .empty-icon {
    display: grid;
    place-items: center;
    width: 56px;
    height: 56px;
    border-radius: 16px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .empty h2 {
    font-size: 1.15rem;
  }
  .empty p {
    color: var(--muted);
  }
  .empty .btn {
    margin-top: 6px;
  }
  footer {
    text-align: center;
    color: var(--muted);
    font-size: 0.8rem;
    padding: 16px 0 24px;
  }
  .toast {
    position: fixed;
    left: 50%;
    bottom: 24px;
    transform: translateX(-50%);
    max-width: calc(100vw - 32px);
    box-shadow: var(--shadow);
    background: var(--surface);
    border: 1px solid var(--danger);
    z-index: 20;
  }
  @media (max-width: 640px) {
    .label,
    .brand span {
      display: none;
    }
    .topbar {
      gap: 10px;
    }
  }
</style>
