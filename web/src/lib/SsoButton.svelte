<script lang="ts">
  import { api } from './api';
  import { errorText } from './i18n';

  /** `invite` : la personne accepte ainsi son invitation, sans choisir de mot de passe. */
  let { label, invite, primary = false }: { label: string; invite?: string; primary?: boolean } = $props();

  let error = $state('');
  let busy = $state(false);

  async function go() {
    error = '';
    busy = true;
    try {
      location.assign((await api.ssoStart(invite)).url);
    } catch (e) {
      error = errorText(e);
      busy = false;
    }
  }
</script>

<button class="btn {primary ? 'btn-primary' : 'btn-ghost'}" type="button" disabled={busy} onclick={go}>{label}</button>
{#if error}<p class="alert" role="alert">{error}</p>{/if}
