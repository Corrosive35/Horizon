<script lang="ts">
  import { api, ApiError, type Session } from './api';
  import AuthCard from './AuthCard.svelte';
  import PasskeyLogin from './PasskeyLogin.svelte';
  import { errorText, t } from './i18n';

  let { token, onDone, onCancel }: { token: string; onDone: (session: Session) => void; onCancel: () => void } =
    $props();

  let code = $state('');
  let error = $state('');
  let busy = $state(false);
  let expired = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = '';
    busy = true;
    try {
      onDone(await api.loginCode(token, code));
    } catch (e) {
      error = errorText(e);
      expired = e instanceof ApiError && e.code === 'second_factor_expired';
      code = '';
    } finally {
      busy = false;
    }
  }
</script>

<AuthCard title={t.secondFactorTitle} lead={t.secondFactorLead}>
  <form onsubmit={submit} novalidate>
    <div class="field">
      <label for="otp">{t.verificationCode}</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        id="otp"
        class="input code"
        bind:value={code}
        autocomplete="one-time-code"
        autocapitalize="none"
        spellcheck="false"
        maxlength="20"
        aria-describedby="otp-hint"
        required
        autofocus
      />
      <span class="hint" id="otp-hint">{t.verificationHint}</span>
    </div>
    {#if error}<p class="alert" role="alert">{error}</p>{/if}
    {#if expired}
      <button class="btn btn-primary" type="button" onclick={onCancel}>{t.back}</button>
    {:else}
      <button class="btn btn-primary" type="submit" disabled={busy || !code.trim()}>{t.verify}</button>
      <PasskeyLogin label={t.usePasskey} {onDone} />
      <button class="btn btn-ghost" type="button" onclick={onCancel}>{t.back}</button>
    {/if}
  </form>
</AuthCard>

<style>
  form {
    display: grid;
    gap: 16px;
  }
  .code {
    font-size: 1.2rem;
    letter-spacing: 0.15em;
    font-variant-numeric: tabular-nums;
  }
  .hint {
    font-size: 0.82rem;
    color: var(--muted);
  }
</style>
