<script lang="ts">
  import { onMount } from 'svelte';
  import { api, inviteUrl, type GroupRef, type UserRow, type UsersData } from './api';
  import Dialog from './Dialog.svelte';
  import { ask } from './confirm.svelte';
  import { errorText, groupLabel, region, t } from './i18n';

  let { me, onclose }: { me: number; onclose: () => void } = $props();

  let data = $state<UsersData | null>(null);
  let error = $state('');
  let editing = $state<{ id: number; display_name: string; is_admin: boolean; disabled: boolean; groups: number[] } | null>(
    null,
  );
  let adding = $state(false);
  let draft = $state({ username: '', display_name: '', is_admin: false, groups: [] as number[] });
  let newGroup = $state('');
  let link = $state<{ title: string; url: string; help: string } | null>(null);
  let copied = $state(false);

  const when = (ms: number) => new Date(ms).toLocaleString(region, { dateStyle: 'medium', timeStyle: 'short' });

  async function run(action: () => Promise<UsersData>): Promise<boolean> {
    error = '';
    try {
      const next = await action();
      data = next;
      if (next.link) {
        const { user_id, kind, token, expires_ms } = next.link;
        const name = next.users.find((u) => u.id === user_id)?.display_name ?? '';
        link = {
          title: kind === 'reset' ? t.resetLinkFor(name) : t.inviteLinkFor(name),
          url: inviteUrl(token),
          help: t.linkHelp(when(expires_ms)),
        };
        copied = false;
      }
      return true;
    } catch (e) {
      error = errorText(e);
      return false;
    }
  }

  onMount(() => void run(api.users));

  function status(u: UserRow): string {
    if (u.disabled) return t.disabledBadge;
    if (!u.has_password && !u.sso) return u.link_expires_ms ? t.pendingInvite : t.expiredInvite;
    return u.last_login_ms ? t.lastSignIn(when(u.last_login_ms)) : t.neverSignedIn;
  }

  function groupNames(ids: number[], owner: number): string {
    return (data?.groups ?? [])
      .filter((g) => ids.includes(g.id) && g.owner_id !== owner && !g.admins)
      .map((g) => g.name)
      .join(', ');
  }

  function toggled(list: number[], id: number, on: boolean): number[] {
    return on ? [...list, id] : list.filter((g) => g !== id);
  }

  async function createUser(event: SubmitEvent) {
    event.preventDefault();
    if (await run(() => api.createUser(draft))) {
      adding = false;
      draft = { username: '', display_name: '', is_admin: false, groups: [] };
    }
  }

  async function saveUser() {
    if (!editing) return;
    const { id, ...body } = editing;
    if (await run(() => api.updateUser(id, body))) editing = null;
  }

  async function removeUser(u: UserRow) {
    if ((await ask(t.confirmDeleteUser(u.display_name))) && (await run(() => api.deleteUser(u.id)))) editing = null;
  }

  async function resetSecurity(u: UserRow) {
    if (await ask(t.confirmResetSecurity(u.display_name), t.reset)) void run(() => api.resetSecurity(u.id));
  }

  async function addGroup(event: SubmitEvent) {
    event.preventDefault();
    if (await run(() => api.createGroup(newGroup))) newGroup = '';
  }

  async function removeGroup(g: GroupRef) {
    if (await ask(t.confirmDeleteGroup(g.name))) void run(() => api.deleteGroup(g.id));
  }

  async function copyLink() {
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link.url);
      copied = true;
    } catch {
      // Presse-papiers refusé hors HTTPS : le lien reste sélectionné pour une copie manuelle.
      (document.getElementById('invite-link') as HTMLInputElement | null)?.select();
    }
  }
</script>

<!-- Ni le groupe personnel du compte, ni celui des administrateurs : le serveur en tient les membres. -->
{#snippet groupChecks(selected: number[], onchange: (next: number[]) => void, owner: number | null)}
  <div class="checks">
    {#each (data?.groups ?? []).filter((g) => !g.admins && (owner === null || g.owner_id !== owner)) as g (g.id)}
      <label class="check">
        <input
          type="checkbox"
          checked={selected.includes(g.id)}
          onchange={(e) => onchange(toggled(selected, g.id, e.currentTarget.checked))}
        />
        {g.name}
      </label>
    {:else}
      <span class="muted">—</span>
    {/each}
  </div>
{/snippet}

<Dialog title={t.users} {onclose} wide>
  {#if error}<p class="alert" role="alert">{error}</p>{/if}

  {#if link}
    <div class="link">
      <strong>{link.title}</strong>
      <div class="row">
        <input id="invite-link" class="input" readonly value={link.url} onfocus={(e) => e.currentTarget.select()} />
        <button class="btn btn-primary" type="button" onclick={copyLink}>{copied ? t.copied : t.copy}</button>
      </div>
      <small>{link.help}</small>
    </div>
  {/if}

  {#if data}
    <label class="check guest">
      <input
        type="checkbox"
        checked={data.guest_access}
        onchange={(e) => run(() => api.setGuestAccess(e.currentTarget.checked))}
      />
      <span><strong>{t.guestAccess}</strong><small>{t.guestAccessHint}</small></span>
    </label>

    <h3>{t.users}</h3>
    <ul class="list">
      {#each data.users as u (u.id)}
        <li>
          {#if editing?.id === u.id}
            <div class="editor">
              <div class="field">
                <label for="user-name">{t.displayName}</label>
                <input id="user-name" class="input" bind:value={editing.display_name} maxlength="80" />
              </div>
              <label class="check"><input type="checkbox" bind:checked={editing.is_admin} /> {t.administrator}</label>
              {#if u.id !== me}
                <label class="check"><input type="checkbox" bind:checked={editing.disabled} /> {t.accountDisabled}</label>
              {/if}
              <div class="field">
                <span class="label">{t.groups}</span>
                {@render groupChecks(editing.groups, (next) => editing && (editing.groups = next), editing.id)}
              </div>
              <div class="row actions">
                {#if u.id !== me}
                  <button class="btn btn-danger small" type="button" onclick={() => removeUser(u)}>{t.delete}</button>
                {/if}
                {#if !u.disabled}
                  <button class="btn btn-ghost small" type="button" onclick={() => run(() => api.userLink(u.id))}
                    >{t.newLink}</button
                  >
                {/if}
                {#if u.two_factor || u.passkeys}
                  <button class="btn btn-ghost small" type="button" onclick={() => resetSecurity(u)}>{t.resetSecurity}</button>
                {/if}
                <span class="spacer"></span>
                <button class="btn btn-ghost small" type="button" onclick={() => (editing = null)}>{t.cancel}</button>
                <button class="btn btn-primary small" type="button" onclick={saveUser}>{t.save}</button>
              </div>
            </div>
          {:else}
            <div class="row user">
              <span class="avatar" aria-hidden="true">{(u.display_name[0] ?? '?').toUpperCase()}</span>
              <span class="who">
                <span class="title">
                  <strong>{u.display_name}</strong>
                  {#if u.is_admin}<span class="tag">{t.administrator}</span>{/if}
                  {#if u.two_factor}<span class="tag">{t.twoFactorTag}</span>{/if}
                  {#if u.sso}<span class="tag">{t.ssoTag}</span>{/if}
                </span>
                <small>@{u.username}{groupNames(u.groups, u.id) ? ` · ${groupNames(u.groups, u.id)}` : ''}</small>
                <small class="status" class:warn={u.disabled || (!u.has_password && !u.sso)}>{status(u)}</small>
              </span>
              <button
                class="btn btn-ghost small"
                type="button"
                onclick={() =>
                  (editing = {
                    id: u.id,
                    display_name: u.display_name,
                    is_admin: u.is_admin,
                    disabled: u.disabled,
                    groups: [...u.groups],
                  })}>{t.edit}</button
              >
            </div>
          {/if}
        </li>
      {/each}
    </ul>

    {#if adding}
      <form class="editor" onsubmit={createUser}>
        <div class="row two">
          <div class="field">
            <label for="new-username">{t.username}</label>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              id="new-username"
              class="input"
              bind:value={draft.username}
              autocapitalize="none"
              spellcheck="false"
              required
              autofocus
            />
          </div>
          <div class="field">
            <label for="new-display">{t.displayName} <span class="optional">({t.optional})</span></label>
            <input id="new-display" class="input" bind:value={draft.display_name} />
          </div>
        </div>
        <label class="check"><input type="checkbox" bind:checked={draft.is_admin} /> {t.administrator}</label>
        <div class="field">
          <span class="label">{t.groups}</span>
          {@render groupChecks(draft.groups, (next) => (draft.groups = next), null)}
        </div>
        <div class="row actions">
          <span class="spacer"></span>
          <button class="btn btn-ghost small" type="button" onclick={() => (adding = false)}>{t.cancel}</button>
          <button class="btn btn-primary small" type="submit" disabled={!draft.username.trim()}>{t.create}</button>
        </div>
      </form>
    {:else}
      <button class="btn btn-ghost" type="button" onclick={() => (adding = true)}>+ {t.addUser}</button>
    {/if}

    <h3>{t.groups}</h3>
    <ul class="list">
      {#each data.groups as g (g.id)}
        <li class="row">
          {#if g.admins}
            <span class="group-name fixed">{groupLabel(g)}</span>
          {:else}
            <input
              class="input group-name"
              value={g.name}
              aria-label={t.groupName}
              maxlength="40"
              onchange={(e) => run(() => api.renameGroup(g.id, e.currentTarget.value))}
            />
          {/if}
          <small class="muted"
            >{g.admins ? `${t.adminGroupNote} · ` : g.owner_id === null ? '' : `${t.personalGroup} · `}{t.members(
              g.members,
            )}</small
          >
          <span class="spacer"></span>
          {#if g.owner_id === null && !g.admins}
            <button class="icon-btn danger" type="button" aria-label="{t.delete} {g.name}" onclick={() => removeGroup(g)}>
              <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
                ><path
                  d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                /></svg
              >
            </button>
          {/if}
        </li>
      {/each}
    </ul>
    <form class="row" onsubmit={addGroup}>
      <input class="input group-name" bind:value={newGroup} placeholder={t.newGroup} aria-label={t.newGroup} maxlength="40" />
      <button class="btn btn-ghost" type="submit" disabled={!newGroup.trim()}>{t.create}</button>
    </form>
  {/if}
</Dialog>

<style>
  h3 {
    font-size: 0.95rem;
    margin: 20px 0 8px;
  }
  .list {
    list-style: none;
    margin: 0 0 10px;
    padding: 0;
    display: grid;
    gap: 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .row.two {
    align-items: flex-start;
  }
  .row.two .field {
    flex: 1;
  }
  .user {
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .avatar {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 700;
  }
  .who {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .who small,
  .status,
  .muted,
  .link small,
  .guest small {
    color: var(--muted);
  }
  .who strong,
  .who small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .who .status.warn {
    color: var(--danger);
  }
  .title {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    min-width: 0;
  }
  .tag {
    font-size: 0.75rem;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent);
    white-space: nowrap;
  }
  .editor {
    display: grid;
    gap: 12px;
    padding: 12px;
    border: 1px solid var(--accent);
    border-radius: var(--radius-sm);
  }
  .label {
    font-weight: 600;
    font-size: 0.9rem;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 14px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .guest {
    align-items: flex-start;
    padding: 12px;
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }
  .guest span {
    display: grid;
  }
  .link {
    display: grid;
    gap: 8px;
    padding: 12px;
    margin-bottom: 14px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--accent);
    background: var(--accent-soft);
  }
  .actions {
    flex-wrap: wrap;
  }
  .spacer {
    flex: 1;
  }
  .group-name {
    max-width: 260px;
    padding: 6px 10px;
  }
  @media (max-width: 560px) {
    .status {
      display: none;
    }
    .row.two {
      flex-direction: column;
      align-items: stretch;
    }
  }
</style>
