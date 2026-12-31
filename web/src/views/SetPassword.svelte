<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type InviteInfo, type Session } from '../lib/api';
  import AuthCard from '../lib/AuthCard.svelte';
  import { brand } from '../lib/brand.svelte';
  import PasswordInput from '../lib/PasswordInput.svelte';
  import SecondFactor from '../lib/SecondFactor.svelte';
  import SsoButton from '../lib/SsoButton.svelte';
  import { errorText, t } from '../lib/i18n';

  let {
    token,
    sso,
    onDone,
    onCancel,
  }: { token: string; sso: string | null; onDone: (session: Session) => void; onCancel: () => void } = $props();

  let info = $state<InviteInfo | null>(null);
  let invalid = $state('');
  let password = $state('');
  let confirmPassword = $state('');
  let error = $state('');
  let busy = $state(false);
  let secondFactor = $state<string | null>(null);

  onMount(async () => {
    try {
      info = await api.invite(token);
    } catch (e) {
      invalid = errorText(e);
    }
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = '';
    if (password !== confirmPassword) {
      error = t.passwordMismatch;
      return;
    }
    busy = true;
    try {
      const result = await api.acceptInvite(token, password);
      if ('second_factor' in result) secondFactor = result.second_factor.token;
      else onDone(result);
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if secondFactor}
  <SecondFactor token={secondFactor} {onDone} {onCancel} />
{:else if invalid}
  <AuthCard title={brand.name} lead={invalid}>
    <button class="btn btn-primary" type="button" onclick={onCancel}>{t.goHome}</button>
  </AuthCard>
{:else if info}
  <AuthCard
    title={info.kind === 'reset' ? t.resetTitle : t.inviteTitle(info.display_name)}
    lead={info.kind === 'reset' ? t.resetLead : t.inviteLead}
  >
    <form onsubmit={submit} novalidate>
      <div class="field">
        <label for="invite-username">{t.username}</label>
        <input id="invite-username" class="input" value={info.username} autocomplete="username" readonly />
      </div>
      <div class="field">
        <label for="invite-password">{t.password}</label>
        <PasswordInput id="invite-password" bind:value={password} autocomplete="new-password" describedby="invite-hint" />
        <span class="hint" id="invite-hint">{t.passwordHint}</span>
      </div>
      <div class="field">
        <label for="invite-confirm">{t.passwordConfirm}</label>
        <PasswordInput id="invite-confirm" bind:value={confirmPassword} autocomplete="new-password" />
      </div>
      {#if error}<p class="alert" role="alert">{error}</p>{/if}
      <button class="btn btn-primary" type="submit" disabled={busy}>{t.setPassword}</button>
      {#if sso && info.kind === 'invite'}
        <span class="or">{t.ssoOr}</span>
        <SsoButton label={t.ssoAccept(sso)} invite={token} />
      {/if}
    </form>
  </AuthCard>
{:else}
  <p class="sr-only" role="status">{t.loading}</p>
{/if}

<style>
  form {
    display: grid;
    gap: 16px;
  }
  .hint {
    font-size: 0.82rem;
    color: var(--muted);
  }
  .or {
    color: var(--muted);
    font-size: 0.85rem;
    text-align: center;
  }
</style>
