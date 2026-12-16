<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type Session } from './lib/api';
  import AuthCard from './lib/AuthCard.svelte';
  import { t } from './lib/i18n';
  import Dashboard from './views/Dashboard.svelte';
  import Login from './views/Login.svelte';
  import Setup from './views/Setup.svelte';

  let session = $state<Session | null>(null);
  let failed = $state(false);

  async function load() {
    failed = false;
    try {
      session = await api.session();
    } catch {
      failed = true;
    }
  }

  onMount(load);

  const signedOut = () => {
    if (session) session = { ...session, user: null };
  };
</script>

{#if failed}
  <AuthCard title="Horizon" lead={t.unreachable}>
    <button class="btn btn-primary" onclick={load}>{t.retry}</button>
  </AuthCard>
{:else if !session}
  <p class="sr-only" role="status">{t.loading}</p>
{:else if session.needs_setup}
  <Setup onDone={(s) => (session = s)} />
{:else if !session.user}
  <Login onDone={(s) => (session = s)} />
{:else}
  <Dashboard {session} onLogout={signedOut} />
{/if}
