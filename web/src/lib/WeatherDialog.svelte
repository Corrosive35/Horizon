<script lang="ts">
  import { api, type Place, type Session, type User } from './api';
  import Dialog from './Dialog.svelte';
  import PlacePicker from './PlacePicker.svelte';
  import { errorText, t } from './i18n';

  let { user, onsaved, onclose }: { user: User; onsaved: (session: Session) => void; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let place = $state<Place | null>(user.prefs.weather);
  let error = $state('');
  let busy = $state(false);

  async function save() {
    error = '';
    busy = true;
    try {
      onsaved(await api.updateMe({ display_name: user.display_name, prefs: { ...user.prefs, weather: place } }));
      onclose();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title={t.weather} {onclose}>
  <PlacePicker bind:place />
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
  {#snippet footer()}
    <span class="spacer"></span>
    <button class="btn btn-primary" type="button" disabled={busy} onclick={save}>{t.save}</button>
  {/snippet}
</Dialog>

<style>
  .spacer {
    flex: 1;
  }
</style>
