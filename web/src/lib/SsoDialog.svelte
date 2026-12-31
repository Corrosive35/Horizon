<script lang="ts">
  import { onMount } from 'svelte';
  import { api, ssoCallbackUrl, type SsoSettings } from './api';
  import Dialog from './Dialog.svelte';
  import PasswordInput from './PasswordInput.svelte';
  import { errorText, t } from './i18n';

  let { onsaved, onclose }: { onsaved: () => void; onclose: () => void } = $props();

  const callback = ssoCallbackUrl();
  let form = $state<SsoSettings | null>(null);
  let hasSecret = $state(false);
  let secret = $state('');
  let forget = $state(false);
  let error = $state('');
  let message = $state('');
  let busy = $state(false);
  let copied = $state(false);

  onMount(async () => {
    try {
      show(await api.sso());
    } catch (e) {
      error = errorText(e);
    }
  });

  function show({ has_secret, ...settings }: SsoSettings & { has_secret: boolean }) {
    form = settings;
    hasSecret = has_secret;
    secret = '';
    forget = false;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!form) return;
    error = message = '';
    busy = true;
    try {
      show(await api.saveSso({ ...form, client_secret: secret || (forget ? '' : undefined) }));
      message = t.saved;
      onsaved();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(callback);
      copied = true;
    } catch {
      // Presse-papiers refusé hors HTTPS : l'adresse reste sélectionnée pour une copie manuelle.
      (document.getElementById('sso-callback') as HTMLInputElement | null)?.select();
    }
  }
</script>

<Dialog title={t.sso} {onclose}>
  {#if form}
    <form class="stack" onsubmit={save}>
      <p class="hint">{t.ssoLead}</p>
      <label class="check"><input type="checkbox" bind:checked={form.enabled} /> <strong>{t.ssoEnable}</strong></label>

      <div class="field">
        <label for="sso-callback">{t.ssoRedirect}</label>
        <div class="row">
          <input id="sso-callback" class="input" readonly value={callback} onfocus={(e) => e.currentTarget.select()} aria-describedby="sso-callback-hint" />
          <button class="btn btn-ghost" type="button" onclick={copy}>{copied ? t.copied : t.copy}</button>
        </div>
        <span class="hint" id="sso-callback-hint">{t.ssoRedirectHint}</span>
      </div>
      <div class="field">
        <label for="sso-name">{t.ssoName}</label>
        <input id="sso-name" class="input" bind:value={form.name} maxlength="40" placeholder="Pocket ID" required={form.enabled} />
      </div>
      <div class="field">
        <label for="sso-issuer">{t.ssoIssuer}</label>
        <input
          id="sso-issuer"
          class="input"
          type="url"
          bind:value={form.issuer}
          placeholder="https://id.example.com"
          spellcheck="false"
          autocapitalize="none"
          required={form.enabled}
          aria-describedby="sso-issuer-hint"
        />
        <span class="hint" id="sso-issuer-hint">{t.ssoIssuerHint}</span>
      </div>
      <div class="field">
        <label for="sso-client">{t.ssoClientId}</label>
        <input
          id="sso-client"
          class="input"
          bind:value={form.client_id}
          autocomplete="off"
          spellcheck="false"
          autocapitalize="none"
          required={form.enabled}
        />
      </div>
      <div class="field">
        <label for="sso-secret">{t.ssoClientSecret}</label>
        <PasswordInput
          id="sso-secret"
          bind:value={secret}
          autocomplete="new-password"
          required={false}
          placeholder={hasSecret ? t.keptSecret : undefined}
          describedby="sso-secret-hint"
        />
        <span class="hint" id="sso-secret-hint">{t.ssoSecretHint}</span>
        {#if hasSecret && !secret}
          <label class="check hint"><input type="checkbox" bind:checked={forget} /> {t.forgetSecret}</label>
        {/if}
      </div>

      <label class="check">
        <input type="checkbox" bind:checked={form.create_accounts} />
        <span><strong>{t.ssoCreate}</strong><small>{t.ssoCreateHint}</small></span>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={form.sync_groups} />
        <span><strong>{t.ssoSyncGroups}</strong><small>{t.ssoSyncGroupsHint}</small></span>
      </label>
      <div class="field">
        <label for="sso-admins">{t.ssoAdminGroup} <span class="optional">({t.optional})</span></label>
        <input
          id="sso-admins"
          class="input"
          bind:value={form.admin_group}
          autocomplete="off"
          spellcheck="false"
          autocapitalize="none"
          aria-describedby="sso-admins-hint"
        />
        <span class="hint" id="sso-admins-hint">{t.ssoAdminGroupHint}</span>
      </div>

      {#if error}<p class="alert" role="alert">{error}</p>{/if}
      {#if message}<p class="ok" role="status">{message}</p>{/if}
      <button class="btn btn-primary" type="submit" disabled={busy}>{t.save}</button>
    </form>
  {:else if error}
    <p class="alert" role="alert">{error}</p>
  {:else}
    <p class="hint">{t.loading}</p>
  {/if}
</Dialog>

<style>
  .stack {
    display: grid;
    gap: 14px;
  }
  .stack > .btn {
    justify-self: start;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    cursor: pointer;
  }
  .check input {
    margin-top: 4px;
  }
  .check small {
    display: block;
  }
  .hint,
  small {
    font-size: 0.82rem;
    color: var(--muted);
  }
  .ok {
    color: var(--ok);
    font-size: 0.9rem;
  }
</style>
