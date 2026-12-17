<script lang="ts">
  import { api, type Session } from '../lib/api';
  import AuthCard from '../lib/AuthCard.svelte';
  import PasskeyLogin from '../lib/PasskeyLogin.svelte';
  import PasswordInput from '../lib/PasswordInput.svelte';
  import SecondFactor from '../lib/SecondFactor.svelte';
  import { errorText, t } from '../lib/i18n';

  let { onDone, onCancel }: { onDone: (session: Session) => void; onCancel?: () => void } = $props();

  let username = $state('');
  let password = $state('');
  let error = $state('');
  let busy = $state(false);
  let secondFactor = $state<string | null>(null);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = '';
    busy = true;
    try {
      const result = await api.login({ username, password });
      if ('second_factor' in result) {
        secondFactor = result.second_factor.token;
        password = '';
      } else onDone(result);
    } catch (e) {
      error = errorText(e);
      password = '';
    } finally {
      busy = false;
    }
  }
</script>

{#if secondFactor}
  <SecondFactor token={secondFactor} {onDone} onCancel={() => (secondFactor = null)} />
{:else}
  <AuthCard title={t.loginTitle} lead={t.loginLead}>
    <form onsubmit={submit} novalidate>
      <div class="field">
        <label for="username">{t.username}</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input id="username" class="input" bind:value={username} autocomplete="username" autocapitalize="none" spellcheck="false" required autofocus />
      </div>
      <div class="field">
        <label for="password">{t.password}</label>
        <PasswordInput id="password" bind:value={password} autocomplete="current-password" />
      </div>
      {#if error}
        <p class="alert" role="alert">{error}</p>
      {/if}
      <button class="btn btn-primary" type="submit" disabled={busy}>{t.loginSubmit}</button>
      <PasskeyLogin {onDone} />
      {#if onCancel}
        <button class="btn btn-ghost" type="button" onclick={onCancel}>{t.back}</button>
      {/if}
    </form>
  </AuthCard>
{/if}

<style>
  form {
    display: grid;
    gap: 16px;
  }
  .btn {
    margin-top: 4px;
  }
</style>
