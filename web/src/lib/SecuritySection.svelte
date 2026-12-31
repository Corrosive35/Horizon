<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type SecurityData, type TotpSetup } from './api';
  import PasswordInput from './PasswordInput.svelte';
  import { ask } from './confirm.svelte';
  import { errorText, region, t } from './i18n';
  import { createPasskey, passkeyBlock, passkeyError } from './webauthn';

  /** Nom du fournisseur OpenID, s'il y en a un. */
  let { sso }: { sso: string | null } = $props();

  const block = passkeyBlock();
  const when = (ms: number) => new Date(ms).toLocaleDateString(region, { dateStyle: 'medium' });
  const device = ['iPhone', 'iPad', 'Android', 'Mac', 'Windows', 'Linux'].find((n) => navigator.userAgent.includes(n));

  let security = $state<SecurityData | null>(null);
  let password = $state('');
  let error = $state('');
  let busy = $state(false);
  let passkeyName = $state(device ?? t.passkeyDefaultName);
  let setup = $state<TotpSetup | null>(null);
  let code = $state('');
  let codes = $state<string[] | null>(null);
  let copied = $state(false);

  onMount(async () => {
    try {
      security = await api.security();
    } catch (e) {
      error = errorText(e);
    }
  });

  async function act(action: () => Promise<void>) {
    error = '';
    busy = true;
    try {
      await action();
    } catch (e) {
      error = passkeyError(e);
    } finally {
      busy = false;
    }
  }

  const addPasskey = () =>
    act(async () => {
      const credential = await createPasskey(await api.passkeyOptions(password));
      security = await api.addPasskey({ name: passkeyName.trim(), ...credential });
      passkeyName = device ?? t.passkeyDefaultName;
    });

  async function removePasskey(id: number, name: string) {
    if (await ask(t.confirmRemovePasskey(name))) void act(async () => void (security = await api.removePasskey(id, password)));
  }

  const linkSso = () => act(async () => location.assign((await api.ssoLink(password)).url));

  async function unlinkSso(name: string) {
    if (await ask(t.confirmSsoUnlink(name), t.ssoUnlink)) void act(async () => void (security = await api.ssoUnlink(password)));
  }

  const startTotp = () =>
    act(async () => {
      setup = await api.totpSetup(password);
      code = '';
    });

  function enableTotp(event: SubmitEvent) {
    event.preventDefault();
    void act(async () => {
      const result = await api.totpEnable(code);
      security = result.security;
      codes = result.recovery_codes;
      setup = null;
    });
  }

  async function disableTotp() {
    if (await ask(t.confirmDisableTotp, t.totpDisable)) void act(async () => void (security = await api.totpDisable(password)));
  }

  async function renewCodes() {
    if (!(await ask(t.confirmRenewCodes, t.renew))) return;
    void act(async () => {
      const result = await api.renewRecoveryCodes(password);
      security = result.security;
      codes = result.recovery_codes;
    });
  }

  async function copyCodes() {
    if (!codes) return;
    try {
      await navigator.clipboard.writeText(codes.join('\n'));
      copied = true;
    } catch {
      copied = false;
    }
  }

  function downloadCodes() {
    if (!codes) return;
    const url = URL.createObjectURL(new Blob([`Horizon\n\n${codes.join('\n')}\n`], { type: 'text/plain' }));
    const link = Object.assign(document.createElement('a'), { href: url, download: t.recoveryFile });
    link.click();
    URL.revokeObjectURL(url);
  }
</script>

<section class="stack security" aria-labelledby="security-title">
  <h3 id="security-title">{t.security}</h3>
  <div class="field">
    <label for="sec-password">{t.currentPassword}</label>
    <PasswordInput id="sec-password" bind:value={password} autocomplete="current-password" required={false} describedby="sec-hint" />
    <span class="hint" id="sec-hint">{t.securityLead}</span>
  </div>

  {#if sso && security}
    <h4>{sso}</h4>
    <p class="hint">{security.sso_linked ? t.ssoLinked(sso) : t.ssoLinkLead(sso)}</p>
    <div class="row">
      {#if security.sso_linked}
        <button class="btn btn-ghost small" type="button" disabled={!password || busy} onclick={() => unlinkSso(sso)}>{t.ssoUnlink}</button>
      {:else}
        <button class="btn btn-ghost" type="button" disabled={!password || busy} onclick={linkSso}>{t.ssoLink(sso)}</button>
      {/if}
    </div>
  {/if}

  <h4>{t.passkeys}</h4>
  <p class="hint">{t.passkeysLead}</p>
  {#if security?.passkeys.length}
    <ul class="list">
      {#each security.passkeys as p (p.id)}
        <li>
          <span class="who">
            <strong>{p.name}</strong>
            <small>{t.passkeyDates(when(p.created_ms), p.last_used_ms ? when(p.last_used_ms) : null)}</small>
          </span>
          <button class="btn btn-ghost small" type="button" disabled={!password || busy} onclick={() => removePasskey(p.id, p.name)}
            >{t.delete}</button
          >
        </li>
      {/each}
    </ul>
  {/if}
  {#if block}
    <p class="note">{t.passkeyBlocked[block]}</p>
  {:else}
    <div class="row">
      <input class="input" bind:value={passkeyName} maxlength="60" aria-label={t.passkeyName} />
      <button class="btn btn-ghost" type="button" disabled={!password || !passkeyName.trim() || busy} onclick={addPasskey}
        >{t.addPasskey}</button
      >
    </div>
  {/if}

  <h4>{t.totpTitle}</h4>
  {#if codes}
    <div class="codes-box">
      <strong>{t.recoveryTitle}</strong>
      <p class="hint">{t.recoveryLead}</p>
      <ul class="codes">
        {#each codes as c (c)}<li>{c}</li>{/each}
      </ul>
      <div class="row">
        <button class="btn btn-ghost small" type="button" onclick={copyCodes}>{copied ? t.copied : t.copy}</button>
        <button class="btn btn-ghost small" type="button" onclick={downloadCodes}>{t.download}</button>
        <span class="spacer"></span>
        <button class="btn btn-primary small" type="button" onclick={() => (codes = null)}>{t.recoveryDone}</button>
      </div>
    </div>
  {:else if setup}
    <form class="stack" onsubmit={enableTotp}>
      <p class="hint">{t.totpScan}</p>
      <div class="qr-row">
        <img class="qr" src="data:image/svg+xml;utf8,{encodeURIComponent(setup.qr_svg)}" alt={t.totpQrAlt} width="168" height="168" />
        <div class="stack">
          <span class="label">{t.totpSecret}</span>
          <code class="secret">{setup.secret.match(/.{1,4}/g)?.join(' ')}</code>
          <a href={setup.uri}>{t.totpOpenApp}</a>
        </div>
      </div>
      <div class="field">
        <label for="totp-code">{t.verificationCode}</label>
        <input id="totp-code" class="input" bind:value={code} inputmode="numeric" autocomplete="one-time-code" maxlength="7" />
      </div>
      <div class="row">
        <button class="btn btn-primary" type="submit" disabled={busy || code.replace(/\s/g, '').length !== 6}>{t.verify}</button>
        <button class="btn btn-ghost" type="button" onclick={() => (setup = null)}>{t.cancel}</button>
      </div>
    </form>
  {:else if security?.totp}
    <p class="ok">{t.totpOn}</p>
    <p class="hint">{t.recoveryLeft(security.recovery_codes)}</p>
    <div class="row">
      <button class="btn btn-ghost small" type="button" disabled={!password || busy} onclick={renewCodes}>{t.renewCodes}</button>
      <button class="btn btn-ghost small" type="button" disabled={!password || busy} onclick={disableTotp}>{t.totpDisable}</button>
    </div>
  {:else if security}
    <p class="hint">{t.totpLead}</p>
    <button class="btn btn-ghost" type="button" disabled={!password || busy} onclick={startTotp}>{t.totpEnable}</button>
  {/if}
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
</section>

<style>
  .stack {
    display: grid;
    gap: 12px;
  }
  .security {
    margin-top: 22px;
    padding-top: 18px;
    border-top: 1px solid var(--border);
  }
  h3 {
    font-size: 1rem;
  }
  h4 {
    margin: 6px 0 0;
    font-size: 0.92rem;
  }
  .stack > .btn {
    justify-self: start;
  }
  .hint,
  .note {
    font-size: 0.82rem;
    color: var(--muted);
  }
  .note {
    padding: 10px 12px;
    border: 1px dashed var(--border);
    border-radius: var(--radius);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .row .input {
    flex: 1;
    min-width: 140px;
  }
  .spacer {
    flex: 1;
  }
  .list {
    display: grid;
    gap: 6px;
    padding: 0;
    list-style: none;
  }
  .list li {
    display: flex;
    gap: 10px;
    align-items: center;
    justify-content: space-between;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .who {
    display: grid;
    min-width: 0;
  }
  .who small {
    color: var(--muted);
  }
  .qr-row {
    display: flex;
    flex-wrap: wrap;
    gap: 16px;
    align-items: center;
  }
  .qr {
    padding: 8px;
    border-radius: var(--radius);
    background: #fff;
  }
  .label {
    font-size: 0.82rem;
    color: var(--muted);
  }
  .secret,
  .codes {
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  }
  .secret {
    word-break: break-all;
  }
  .codes-box {
    display: grid;
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
  }
  .codes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
    gap: 6px 16px;
    padding: 0;
    list-style: none;
  }
  .ok {
    color: #4ade80;
    font-size: 0.9rem;
  }
</style>
