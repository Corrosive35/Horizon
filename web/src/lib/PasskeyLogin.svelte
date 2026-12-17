<script lang="ts">
  import { api, type Session } from './api';
  import { t } from './i18n';
  import { getPasskey, passkeyBlock, passkeyError } from './webauthn';

  let { label = t.passkeyLogin, onDone }: { label?: string; onDone: (session: Session) => void } = $props();

  const available = passkeyBlock() === null;
  let error = $state('');
  let busy = $state(false);

  async function signIn() {
    error = '';
    busy = true;
    try {
      const assertion = await getPasskey(await api.passkeyLoginOptions());
      onDone(await api.passkeyLogin(assertion));
    } catch (e) {
      error = passkeyError(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if available}
  <button class="btn btn-ghost passkey" type="button" disabled={busy} onclick={signIn}>
    <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
      ><circle cx="9" cy="8" r="4" fill="none" stroke="currentColor" stroke-width="2" /><path
        d="M2 21v-1a6 6 0 0 1 9.5-4.9M17 12a3 3 0 1 1 0 6 3 3 0 0 1 0-6zm2.1 5.1L22 20l-1.5 1.5M20 19l-1 1"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      /></svg
    >
    {label}
  </button>
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
{/if}

<style>
  .passkey {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
</style>
