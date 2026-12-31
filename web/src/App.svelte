<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type Session } from './lib/api';
  import AuthCard from './lib/AuthCard.svelte';
  import { brand } from './lib/brand.svelte';
  import { confirmation } from './lib/confirm.svelte';
  import ConfirmDialog from './lib/ConfirmDialog.svelte';
  import { t } from './lib/i18n';
  import { applyPrefs } from './lib/prefs';
  import Dashboard from './views/Dashboard.svelte';
  import Login from './views/Login.svelte';
  import SetPassword from './views/SetPassword.svelte';
  import Setup from './views/Setup.svelte';

  let session = $state<Session | null>(null);
  let failed = $state(false);
  let wantLogin = $state(false);
  let inviteToken = $state(readInvite());
  // Résultat d'un passage chez le fournisseur OpenID : « linked », ou le code de l'erreur.
  const sso = /^#sso=([a-z_]+)$/.exec(location.hash)?.[1];
  const ssoText = sso === 'linked' ? t.ssoLinkedNow : sso ? (t.errors[sso] ?? t.errors.sso_failed!) : '';
  if (sso) history.replaceState(null, '', location.pathname + location.search);

  function readInvite(): string | null {
    return /^#invite=([0-9a-f]{64})$/.exec(location.hash)?.[1] ?? null;
  }

  function clearInvite() {
    history.replaceState(null, '', location.pathname + location.search);
    inviteToken = null;
  }

  function signedIn(next: Session) {
    if (next.user && applyPrefs(next.user.prefs)) {
      location.reload();
      return;
    }
    brand.set(next.brand);
    session = next;
    wantLogin = false;
  }

  async function load() {
    failed = false;
    try {
      signedIn(await api.session());
      // Un visiteur qui a voulu se connecter revient à la page de connexion, où l'échec est expliqué.
      if (sso && !session?.user) wantLogin = true;
    } catch {
      failed = true;
    }
  }

  onMount(load);
</script>

{#if failed}
  <AuthCard title={brand.name} lead={t.unreachable}>
    <button class="btn btn-primary" onclick={load}>{t.retry}</button>
  </AuthCard>
{:else if inviteToken}
  <SetPassword
    token={inviteToken}
    sso={session?.sso ?? null}
    onDone={(s) => {
      clearInvite();
      signedIn(s);
    }}
    onCancel={clearInvite}
  />
{:else if !session}
  <p class="sr-only" role="status">{t.loading}</p>
{:else if session.needs_setup}
  <Setup onDone={signedIn} />
{:else if session.user || (session.guest_access && !wantLogin)}
  {#key session.user?.id ?? 'guest'}
    <Dashboard
      {session}
      welcome={ssoText}
      onLogout={() => {
        session = null;
        void load();
      }}
      onLogin={() => (wantLogin = true)}
      onSession={signedIn}
    />
  {/key}
{:else}
  <Login sso={session.sso} problem={ssoText} onDone={signedIn} onCancel={session.guest_access ? () => (wantLogin = false) : undefined} />
{/if}

{#if confirmation.question}
  {#key confirmation.question}
    <ConfirmDialog question={confirmation.question} />
  {/key}
{/if}
