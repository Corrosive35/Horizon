<script lang="ts">
  import { api, type Session } from '../lib/api';
  import AuthCard from '../lib/AuthCard.svelte';
  import PasswordInput from '../lib/PasswordInput.svelte';
  import { errorText, t } from '../lib/i18n';

  let { onDone }: { onDone: (session: Session) => void } = $props();

  let username = $state('');
  let displayName = $state('');
  let password = $state('');
  let confirm = $state('');
  let error = $state('');
  let busy = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = '';
    if (password !== confirm) {
      error = t.passwordMismatch;
      return;
    }
    busy = true;
    try {
      onDone(await api.setup({ username, display_name: displayName || undefined, password }));
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<AuthCard title={t.setupTitle} lead={t.setupLead}>
  <form onsubmit={submit} novalidate>
    <div class="field">
      <label for="username">{t.username}</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input id="username" class="input" bind:value={username} autocomplete="username" autocapitalize="none" spellcheck="false" required autofocus />
    </div>
    <div class="field">
      <label for="display-name">{t.displayName} <span class="optional">({t.optional})</span></label>
      <input id="display-name" class="input" bind:value={displayName} autocomplete="name" aria-describedby="display-name-hint" />
      <span class="hint" id="display-name-hint">{t.displayNameHint}</span>
    </div>
    <div class="field">
      <label for="password">{t.password}</label>
      <PasswordInput id="password" bind:value={password} autocomplete="new-password" describedby="password-hint" />
      <span class="hint" id="password-hint">{t.passwordHint}</span>
    </div>
    <div class="field">
      <label for="confirm">{t.passwordConfirm}</label>
      <PasswordInput id="confirm" bind:value={confirm} autocomplete="new-password" />
    </div>
    {#if error}
      <p class="alert" role="alert">{error}</p>
    {/if}
    <button class="btn btn-primary" type="submit" disabled={busy}>{t.setupSubmit}</button>
  </form>
</AuthCard>

<style>
  form {
    display: grid;
    gap: 16px;
  }
  .btn {
    margin-top: 4px;
  }
</style>
