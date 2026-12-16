<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type Session, type User } from '../lib/api';
  import Logo from '../lib/Logo.svelte';
  import { greeting, locale, t } from '../lib/i18n';

  let { session, onLogout }: { session: Session; onLogout: () => void } = $props();
  const user: User = $derived(session.user!);

  let now = $state(new Date());
  let menuOpen = $state(false);
  let menu: HTMLElement | undefined = $state();

  onMount(() => {
    const timer = setInterval(() => (now = new Date()), 1000);
    return () => clearInterval(timer);
  });

  const time = $derived(now.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' }));
  const date = $derived(now.toLocaleDateString(locale, { weekday: 'long', day: 'numeric', month: 'long' }));
  const initials = $derived(
    user.display_name
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((part) => part[0]!.toUpperCase())
      .join(''),
  );

  async function logout() {
    try {
      await api.logout();
    } finally {
      onLogout();
    }
  }

  function onWindowClick(event: MouseEvent) {
    if (menuOpen && menu && !menu.contains(event.target as Node)) menuOpen = false;
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') menuOpen = false;
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onKeydown} />

<div class="shell">
  <header class="topbar">
    <div class="brand">
      <Logo size={30} />
      <span>Horizon</span>
    </div>
    <div class="account" bind:this={menu}>
      <button
        class="avatar-btn"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        aria-label={t.account}
        onclick={() => (menuOpen = !menuOpen)}
      >
        <span class="avatar" aria-hidden="true">{initials}</span>
        <span class="name">{user.display_name}</span>
      </button>
      {#if menuOpen}
        <div class="menu card" role="menu">
          <div class="menu-head">
            <strong>{user.display_name}</strong>
            <span>@{user.username}{user.is_admin ? ` · ${t.admin}` : ''}</span>
          </div>
          <button class="menu-item" role="menuitem" onclick={logout}>{t.logout}</button>
        </div>
      {/if}
    </div>
  </header>

  <main>
    <section class="hero">
      <p class="time">{time}</p>
      <p class="date">{date}</p>
      <h1>{greeting(now)}, {user.display_name}</h1>
    </section>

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
      <p>{t.emptyLead}</p>
    </section>
  </main>

  <footer>Horizon {session.version}</footer>
</div>

<style>
  .shell {
    min-height: 100vh;
    display: grid;
    grid-template-rows: auto 1fr auto;
    max-width: 1200px;
    margin: 0 auto;
    padding: 0 16px;
  }
  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 700;
  }
  .account {
    position: relative;
  }
  .avatar-btn {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 12px 4px 4px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface);
    cursor: pointer;
  }
  .avatar-btn:hover {
    background: var(--surface-2);
  }
  .avatar {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 0.8rem;
    font-weight: 700;
  }
  .name {
    font-weight: 600;
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
    gap: 32px;
    padding: 40px 0;
  }
  .hero {
    text-align: center;
  }
  .time {
    font-size: clamp(3rem, 10vw, 5rem);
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
    margin-top: 20px;
    font-size: clamp(1.3rem, 3.5vw, 1.8rem);
    font-weight: 600;
  }
  .empty {
    max-width: 520px;
    width: 100%;
    margin: 0 auto;
    padding: 36px 24px;
    text-align: center;
    display: grid;
    justify-items: center;
    gap: 8px;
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
    margin-bottom: 6px;
  }
  .empty h2 {
    font-size: 1.15rem;
  }
  .empty p {
    color: var(--muted);
  }
  footer {
    text-align: center;
    color: var(--muted);
    font-size: 0.8rem;
    padding: 16px 0 24px;
  }
  @media (max-width: 480px) {
    .name {
      display: none;
    }
    .avatar-btn {
      padding: 4px;
    }
  }
</style>
