<script lang="ts">
  import { api, type Board, type Prefs, type Session, type User } from './api';
  import Dialog from './Dialog.svelte';
  import { ENGINES } from './engines';
  import PasswordInput from './PasswordInput.svelte';
  import PlacePicker from './PlacePicker.svelte';
  import SecuritySection from './SecuritySection.svelte';
  import { LANGUAGES } from './languages';
  import { errorText, t } from './i18n';

  let {
    user,
    sso,
    boards,
    onsaved,
    onclose,
  }: {
    user: User;
    /** Nom du fournisseur OpenID, s'il y en a un. */
    sso: string | null;
    boards: Board[];
    onsaved: (session: Session) => void;
    onclose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let name = $state(user.display_name);
  // svelte-ignore state_referenced_locally
  let prefs = $state<Prefs>({ ...user.prefs });
  let message = $state('');
  let error = $state('');
  let current = $state('');
  let next = $state('');
  let confirmNext = $state('');
  let passwordMessage = $state('');
  let passwordError = $state('');

  async function save(event: SubmitEvent) {
    event.preventDefault();
    message = error = '';
    try {
      onsaved(await api.updateMe({ display_name: name, prefs: { ...prefs } }));
      message = t.saved;
    } catch (e) {
      error = errorText(e);
    }
  }

  async function changePassword(event: SubmitEvent) {
    event.preventDefault();
    passwordMessage = passwordError = '';
    if (next !== confirmNext) {
      passwordError = t.passwordMismatch;
      return;
    }
    try {
      await api.changePassword(current, next);
      current = next = confirmNext = '';
      passwordMessage = t.passwordChanged;
    } catch (e) {
      passwordError = errorText(e);
    }
  }
</script>

<Dialog title={t.myAccount} {onclose}>
  <form class="stack" onsubmit={save}>
    <div class="field">
      <label for="me-name">{t.displayName}</label>
      <input id="me-name" class="input" bind:value={name} maxlength="80" />
    </div>
    <div class="field">
      <label for="me-theme">{t.theme}</label>
      <select id="me-theme" class="input" bind:value={prefs.theme}>
        <option value="auto">{t.themeAuto}</option>
        <option value="light">{t.themeLight}</option>
        <option value="dark">{t.themeDark}</option>
      </select>
    </div>
    <div class="field">
      <label for="me-language">{t.language}</label>
      <select id="me-language" class="input" bind:value={prefs.language}>
        <option value="auto">{t.languageAuto}</option>
        {#each Object.entries(LANGUAGES) as [id, name] (id)}<option value={id} lang={id}>{name}</option>{/each}
      </select>
    </div>
    {#if boards.length > 1}
      <div class="field">
        <label for="me-home">{t.homeBoard}</label>
        <select id="me-home" class="input" bind:value={prefs.home_board}>
          <option value={null}>{t.firstBoard}</option>
          {#each boards as b (b.id)}<option value={b.id}>{b.name}</option>{/each}
        </select>
      </div>
    {/if}
    <PlacePicker bind:place={prefs.weather} />
    <div class="field">
      <label for="me-temperature">{t.temperatureUnit}</label>
      <select id="me-temperature" class="input" bind:value={prefs.temperature}>
        <option value="auto">{t.temperatureAuto}</option>
        <option value="celsius">{t.celsius}</option>
        <option value="fahrenheit">{t.fahrenheit}</option>
      </select>
    </div>
    <div class="field">
      <label for="me-search">{t.searchEngine}</label>
      <select id="me-search" class="input" bind:value={prefs.search} aria-describedby="me-search-hint">
        <option value={null}>{t.searchEngineNone}</option>
        {#each Object.entries(ENGINES) as [id, engine] (id)}<option value={id}>{engine.name}</option>{/each}
      </select>
      <span class="hint" id="me-search-hint">{t.searchEngineHint}</span>
    </div>
    {#if error}<p class="alert" role="alert">{error}</p>{/if}
    {#if message}<p class="ok" role="status">{message}</p>{/if}
    <button class="btn btn-primary" type="submit">{t.save}</button>
  </form>

  {#if user.has_password}
    <form class="stack password" onsubmit={changePassword}>
      <h3>{t.changePassword}</h3>
      <div class="field">
        <label for="me-current">{t.currentPassword}</label>
        <PasswordInput id="me-current" bind:value={current} autocomplete="current-password" />
      </div>
      <div class="field">
        <label for="me-new">{t.newPassword}</label>
        <PasswordInput id="me-new" bind:value={next} autocomplete="new-password" describedby="me-new-hint" />
        <span class="hint" id="me-new-hint">{t.passwordHint}</span>
      </div>
      <div class="field">
        <label for="me-confirm">{t.passwordConfirm}</label>
        <PasswordInput id="me-confirm" bind:value={confirmNext} autocomplete="new-password" />
      </div>
      {#if passwordError}<p class="alert" role="alert">{passwordError}</p>{/if}
      {#if passwordMessage}<p class="ok" role="status">{passwordMessage}</p>{/if}
      <button class="btn btn-ghost" type="submit" disabled={!current || !next}>{t.changePassword}</button>
    </form>

    <SecuritySection {sso} />
  {:else}
    <p class="hint password">{t.ssoOnly(sso ?? t.ssoTag)}</p>
  {/if}
</Dialog>

<style>
  .stack {
    display: grid;
    gap: 14px;
  }
  .stack .btn {
    justify-self: start;
  }
  .password {
    margin-top: 22px;
    padding-top: 18px;
    border-top: 1px solid var(--border);
  }
  h3 {
    font-size: 1rem;
  }
  .hint {
    font-size: 0.82rem;
    color: var(--muted);
  }
  .ok {
    color: #4ade80;
    font-size: 0.9rem;
  }
</style>
