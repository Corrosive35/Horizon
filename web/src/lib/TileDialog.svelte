<script lang="ts">
  import {
    api,
    type CatalogApp,
    type CatalogField,
    type CatalogSite,
    type GroupRef,
    type LogEntry,
    type Suggestion,
    type Tile,
    type TileInput,
  } from './api';
  import { actionError, logLine } from './actions';
  import Dialog from './Dialog.svelte';
  import PasswordInput from './PasswordInput.svelte';
  import TileIcon from './TileIcon.svelte';
  import VisibilityPicker from './VisibilityPicker.svelte';
  import { ask } from './confirm.svelte';
  import { errorText, locale, normalize, t } from './i18n';

  let {
    admin,
    catalog,
    sites,
    sections,
    groups,
    sectionId,
    tile,
    servers = [],
    onsave,
    onadd,
    ondelete,
    onclose,
  }: {
    /** Un utilisateur n'ajoute que des liens et quelques widgets : ni statut, ni connexion à une API, ni favicon. */
    admin: boolean;
    catalog: CatalogApp[];
    sites: CatalogSite[];
    sections: { id: number; label: string }[];
    groups: GroupRef[];
    sectionId: number;
    tile?: Tile;
    /** Tuiles Unraid connectées, dont les conteneurs peuvent devenir des tuiles. */
    servers?: Tile[];
    onsave: (input: TileInput) => Promise<void>;
    /** Ajoute une tuile sans fermer la fenêtre ; renvoie sa section. */
    onadd?: (input: TileInput) => Promise<number>;
    ondelete?: () => Promise<void>;
    onclose: () => void;
  } = $props();

  // Une tuile ajoutée par un administrateur reste entre administrateurs tant qu'il ne la partage pas.
  // svelte-ignore state_referenced_locally
  const adminGroup = admin && !tile ? groups.find((g) => g.admins)?.id : undefined;

  // L'état du formulaire part des props à l'ouverture, puis vit sa vie.
  // svelte-ignore state_referenced_locally
  let step = $state<'pick' | 'suggest' | 'form'>(tile ? 'form' : 'pick');
  let query = $state('');
  // svelte-ignore state_referenced_locally
  let form = $state<TileInput>({
    section_id: sectionId,
    name: tile?.name ?? '',
    url: tile?.url ?? '',
    description: tile?.description ?? '',
    app_id: tile?.app_id ?? null,
    icon: tile?.icon ?? null,
    new_tab: tile?.new_tab ?? true,
    visibility: tile?.access?.visibility ?? (adminGroup ? 'groups' : 'everyone'),
    groups: tile?.access?.groups ?? (adminGroup ? [adminGroup] : []),
    status: tile?.status ?? false,
    probe_url: tile?.probe_url ?? null,
    integration: null,
  });
  // Connexion à l'API : les champs secrets restent vides, le serveur garde les valeurs enregistrées.
  // svelte-ignore state_referenced_locally
  let dataEnabled = $state(!!tile?.integration);
  // svelte-ignore state_referenced_locally
  let fields = $state<Record<string, string>>({ ...emptyFields(tile?.app_id), ...tile?.integration?.fields });
  // svelte-ignore state_referenced_locally
  let widgets = $state<string[]>(tile?.integration?.widgets ?? []);
  // svelte-ignore state_referenced_locally
  let selfSigned = $state(tile?.integration?.self_signed ?? false);
  let generated = $state<string | null>(null);
  // svelte-ignore state_referenced_locally
  let actions = $state<string[]>(tile?.integration?.actions ?? []);
  let log = $state<LogEntry[] | null>(null);
  // svelte-ignore state_referenced_locally
  let advancedOpen = $state(!!tile?.probe_url);
  let hint = $state('');
  // Clés facultatives à effacer à l'enregistrement.
  let forget = $state<string[]>([]);
  let suggestions = $state<Suggestion[] | null>(null);
  let added = $state<string[]>([]);
  let error = $state('');
  let busy = $state(false);
  let faviconStatus = $state<'' | 'loading' | 'none'>('');
  let fileInput: HTMLInputElement | undefined = $state();

  const app = $derived(catalog.find((a) => a.id === form.app_id));
  const appApi = $derived(app?.api);
  const savedIntegration = $derived(
    !!tile?.integration && !tile.integration.missing_secret && tile.app_id === form.app_id,
  );
  const https = $derived(/^https:/i.test(form.probe_url?.trim() || form.url));
  const candidateUrl = $derived(toUrl(query.trim()));
  const builtin = $derived(!!app?.builtin);
  const widgetMatches = $derived(filter(catalog.filter((a) => a.builtin && (admin || a.member))));
  const matches = $derived(filter(catalog.filter((a) => !a.builtin)));
  const siteMatches = $derived(filter(sites));

  function filter<T extends { name: string; category: string; keywords: string[]; description: CatalogApp['description'] }>(
    list: T[],
  ): T[] {
    const q = normalize(query.trim());
    if (!q) return list;
    return list.filter((a) =>
      [a.name, a.description[locale], a.category, t.categories[a.category] ?? '', ...a.keywords].some((s) => normalize(s).includes(q)),
    );
  }

  function emptyFields(appId: string | null | undefined): Record<string, string> {
    const api = catalog.find((a) => a.id === appId)?.api;
    return Object.fromEntries((api?.fields ?? []).map((f) => [f.id, f.choices?.[0]?.id ?? '']));
  }

  function toUrl(q: string): string | null {
    if (!q || /\s/.test(q)) return null;
    if (/^https?:\/\/\S+$/i.test(q)) return q;
    if (/^\d{1,3}(\.\d{1,3}){3}(:\d+)?(\/.*)?$/.test(q)) return `http://${q}`;
    if (/^[\w-]+(\.[\w-]+)+(:\d+)?(\/.*)?$/.test(q) && /\.[a-z]{2,}/i.test(q)) return `https://${q}`;
    return null;
  }

  function appUrl(a: CatalogApp): string {
    if (a.access.url) return a.access.url;
    const host = location.hostname.includes(':') ? `[${location.hostname}]` : location.hostname || 'localhost';
    const { scheme, port, path } = a.access;
    const defaultPort = (scheme === 'http' && port === 80) || (scheme === 'https' && port === 443);
    return `${scheme}://${host}${defaultPort ? '' : `:${port}`}${path}`;
  }

  function pickWidget(a: CatalogApp) {
    form.name = a.label?.[locale] ?? a.name;
    form.url = '';
    form.description = '';
    form.app_id = a.id;
    form.icon = `catalog:${a.icon}`;
    form.status = false;
    hint = '';
    widgets = a.widgets.map((w) => w.id);
    fields = emptyFields(a.id);
    dataEnabled = true;
    step = 'form';
  }

  async function openSuggestions(server: Tile) {
    step = 'suggest';
    suggestions = null;
    error = '';
    try {
      suggestions = await api.suggestions(server.id);
    } catch (e) {
      error = actionError(e);
    }
  }

  function pickSuggestion(s: Suggestion) {
    const known = catalog.find((a) => a.id === s.app_id);
    if (known) {
      pickApp(known);
      form.url = s.url;
      hint = '';
    } else {
      pickUrl(s.url, s.name);
    }
  }

  async function quickAdd(s: Suggestion) {
    if (!onadd) return;
    const known = catalog.find((a) => a.id === s.app_id);
    busy = true;
    error = '';
    try {
      const icon = known ? `catalog:${known.icon}` : (await api.favicon(s.url).catch(() => null))?.icon;
      form.section_id = await onadd({
        ...form,
        name: known?.name ?? s.name,
        url: s.url,
        description: known?.description[locale] ?? '',
        app_id: known?.id ?? null,
        icon: icon ?? null,
        status: true,
        probe_url: null,
        integration: null,
      });
      added = [...added, s.url];
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  function pickApp(a: CatalogApp) {
    form.name = a.name;
    form.url = appUrl(a);
    form.description = a.description[locale];
    form.app_id = a.id;
    form.icon = `catalog:${a.icon}`;
    form.status = admin && !a.access.url;
    hint = a.access.hint?.[locale] ?? (a.access.url ? '' : t.urlPrefilled);
    // Les titres en cours de lecture et les personnes ne s'affichent que si on le demande.
    widgets = a.widgets
      .filter((w) => w.id !== 'sessions')
      .slice(0, 2)
      .map((w) => w.id);
    dataEnabled = false;
    fields = emptyFields(a.id);
    selfSigned = a.access.self_signed;
    step = 'form';
  }

  function pickSite(s: CatalogSite) {
    form.name = s.name;
    form.url = s.url;
    form.description = s.description[locale];
    form.app_id = null;
    form.icon = s.icon ? `catalog:${s.icon}` : null;
    form.status = false;
    hint = '';
    step = 'form';
    if (!s.icon && admin) void fetchFavicon();
  }

  function pickUrl(url: string | null, name = '') {
    form.name = name;
    form.url = url ?? '';
    form.app_id = null;
    form.icon = null;
    dataEnabled = false;
    hint = '';
    form.status = admin && !!url && looksLocal(url);
    step = 'form';
    if (url && admin) void fetchFavicon();
  }

  // Par défaut, seuls les services du réseau local sont surveillés : sonder un site public n'apprend rien.
  function looksLocal(url: string): boolean {
    let host: string;
    try {
      host = new URL(url).hostname.replace(/^\[|\]$/g, '');
    } catch {
      return false;
    }
    return (
      !host.includes('.') ||
      /^(localhost|127\.|10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.|169\.254\.)/.test(host) ||
      /\.(local|lan|home|internal|home\.arpa)$/.test(host) ||
      host.includes(':')
    );
  }

  function generateToken(id: string) {
    const bytes = crypto.getRandomValues(new Uint8Array(24));
    fields[id] = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    generated = id;
  }

  function toggleWidget(id: string, checked: boolean) {
    widgets = checked ? [...widgets, id] : widgets.filter((w) => w !== id);
  }

  function toggleAction(id: string, checked: boolean) {
    actions = checked ? [...actions, id] : actions.filter((a) => a !== id);
  }

  $effect(() => {
    if (tile?.integration?.actions.length)
      api
        .actionLog(tile.id)
        .then((entries) => (log = entries))
        .catch(() => (log = null));
  });

  async function fetchFavicon() {
    if (!form.url) return;
    faviconStatus = 'loading';
    error = '';
    try {
      const found = await api.favicon(form.url);
      if (found.icon) form.icon = found.icon;
      if (!form.name) form.name = found.name ?? new URL(form.url).hostname;
      faviconStatus = found.icon ? '' : 'none';
    } catch (e) {
      error = errorText(e);
      faviconStatus = '';
    }
  }

  async function upload(event: Event) {
    const file = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    error = '';
    try {
      form.icon = (await api.uploadIcon(file)).icon;
      faviconStatus = '';
    } catch (e) {
      error = errorText(e);
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = '';
    busy = true;
    try {
      const integration =
        dataEnabled && appApi
          ? {
              fields: Object.fromEntries(appApi.fields.map((f) => [f.id, fields[f.id] ?? ''])),
              widgets: app!.widgets.map((w) => w.id).filter((id) => widgets.includes(id)),
              actions: app!.actions.map((a) => a.id).filter((id) => actions.includes(id)),
              self_signed: https && selfSigned,
              forget: savedIntegration ? forget.filter((id) => !fields[id]) : [],
            }
          : null;
      await onsave({
        ...form,
        groups: form.visibility === 'groups' ? form.groups : [],
        probe_url: form.probe_url?.trim() || null,
        integration,
      });
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!ondelete || !tile || !(await ask(t.confirmDeleteTile(tile.name)))) return;
    try {
      await ondelete();
    } catch (e) {
      error = errorText(e);
    }
  }

  function onPickKeydown(event: KeyboardEvent) {
    if (event.key !== 'Enter') return;
    event.preventDefault();
    if (candidateUrl) pickUrl(candidateUrl);
    else if (matches.length) pickApp(matches[0]!);
    else if (widgetMatches.length) pickWidget(widgetMatches[0]!);
    else if (siteMatches.length) pickSite(siteMatches[0]!);
  }
</script>

<Dialog
  title={tile ? t.editTileTitle : builtin && step === 'form' ? t.newWidgetTitle : t.newTileTitle}
  {onclose}
  wide={step !== 'form'}
  footer={step === 'form' ? formFooter : undefined}
>
  {#if step === 'pick'}
    <!-- svelte-ignore a11y_autofocus -->
    <input
      class="input"
      type="search"
      bind:value={query}
      placeholder={t.pickPlaceholder}
      aria-label={t.pickPlaceholder}
      onkeydown={onPickKeydown}
      autocomplete="off"
      autofocus
    />
    <div class="choices">
      {#if candidateUrl}
        <button class="choice wide" type="button" onclick={() => pickUrl(candidateUrl)}>
          <TileIcon icon={null} name={candidateUrl.replace(/^https?:\/\//, '')} size={36} />
          <span><strong>{t.addThisUrl}</strong><small>{candidateUrl}</small></span>
        </button>
      {/if}
      <button class="choice" type="button" onclick={() => pickUrl(candidateUrl)}>
        <span class="plus" aria-hidden="true">+</span>
        <span><strong>{t.customLink}</strong><small>{t.customLinkLead}</small></span>
      </button>
      {#if onadd && !query.trim()}
        {#each servers as server (server.id)}
          <button class="choice" type="button" onclick={() => openSuggestions(server)}>
            <TileIcon icon={server.icon} name={server.name} size={36} />
            <span><strong>{t.suggestTitle(server.name)}</strong><small>{t.suggestLead}</small></span>
          </button>
        {/each}
      {/if}
    </div>
    {#if widgetMatches.length}
      <h3 class="group">{t.pickWidgets}</h3>
      <div class="choices">
        {#each widgetMatches as a (a.id)}
          <button class="choice" type="button" onclick={() => pickWidget(a)}>
            <TileIcon icon="catalog:{a.icon}" name={a.name} size={36} />
            <span><strong>{a.label?.[locale] ?? a.name}</strong><small>{a.description[locale]}</small></span>
          </button>
        {/each}
      </div>
    {/if}
    {#if matches.length}
      <h3 class="group">{t.pickApps}</h3>
      <div class="choices">
        {#each matches as a (a.id)}
          <button class="choice" type="button" onclick={() => pickApp(a)}>
            <TileIcon icon="catalog:{a.icon}" name={a.name} size={36} />
            <span><strong>{a.name}</strong><small>{t.categories[a.category] ?? a.category}</small></span>
          </button>
        {/each}
      </div>
    {/if}
    {#if siteMatches.length}
      <h3 class="group">{t.pickSites}</h3>
      <div class="choices">
        {#each siteMatches as s (s.id)}
          <button class="choice" type="button" onclick={() => pickSite(s)}>
            <TileIcon icon={s.icon ? `catalog:${s.icon}` : null} name={s.name} size={36} />
            <span><strong>{s.name}</strong><small>{t.categories[s.category] ?? s.category}</small></span>
          </button>
        {/each}
      </div>
    {/if}
    {#if query.trim() && !candidateUrl && !matches.length && !siteMatches.length && !widgetMatches.length}
      <p class="none">{t.noResults}</p>
    {/if}
  {:else if step === 'suggest'}
    {#if error}<p class="alert" role="alert">{error}</p>{/if}
    {#if !suggestions && !error}
      <p class="none">{t.loading}</p>
    {:else if suggestions && !suggestions.length}
      <p class="none">{t.suggestNone}</p>
    {:else if suggestions}
      <ul class="suggestions">
        {#each suggestions as s (s.name)}
          {@const known = catalog.find((a) => a.id === s.app_id)}
          <li>
            <TileIcon icon={known ? `catalog:${known.icon}` : null} name={s.name} size={32} />
            <span class="what"><strong>{known?.name ?? s.name}</strong><small>{s.url}</small></span>
            {#if added.includes(s.url)}
              <span class="hint" role="status">{t.suggestAdded}</span>
            {:else}
              <button class="btn btn-ghost small" type="button" onclick={() => pickSuggestion(s)}>{t.configure}</button>
              <button class="btn btn-primary small" type="button" disabled={busy} onclick={() => quickAdd(s)}>{t.add}</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {:else}
    <form id="tile-form" onsubmit={submit} novalidate>
      <div class="icon-row">
        <TileIcon icon={form.icon} name={form.name || '?'} size={56} />
        <div class="icon-actions">
          <span class="label">{t.icon}</span>
          <div class="buttons">
            {#if app && form.icon !== `catalog:${app.icon}`}
              <button class="btn btn-ghost small" type="button" onclick={() => (form.icon = `catalog:${app.icon}`)}
                >{t.appIcon}</button
              >
            {/if}
            {#if admin}
              <button
                class="btn btn-ghost small"
                type="button"
                onclick={fetchFavicon}
                disabled={!form.url || faviconStatus === 'loading'}>{t.fetchFavicon}</button
              >
            {/if}
            <button class="btn btn-ghost small" type="button" onclick={() => fileInput?.click()}>{t.uploadIcon}</button>
            {#if form.icon}
              <button class="btn btn-ghost small" type="button" onclick={() => (form.icon = null)}>{t.removeIcon}</button>
            {/if}
          </div>
          {#if faviconStatus === 'loading'}
            <span class="hint" role="status">{t.fetchingFavicon}</span>
          {:else if faviconStatus === 'none'}
            <span class="hint" role="status">{t.faviconNotFound}</span>
          {/if}
          <input
            bind:this={fileInput}
            class="sr-only"
            type="file"
            accept="image/*,.ico,.svg"
            tabindex="-1"
            onchange={upload}
          />
        </div>
      </div>
      <div class="field">
        <label for="tile-name">{t.name}</label>
        <input id="tile-name" class="input" bind:value={form.name} required maxlength="80" />
      </div>
      {#if !builtin}
        <div class="field">
          <label for="tile-url">{t.url}</label>
          <input
            id="tile-url"
            class="input"
            type="url"
            bind:value={form.url}
            required
            spellcheck="false"
            autocapitalize="none"
            aria-describedby={hint ? 'tile-url-hint' : undefined}
          />
          {#if hint}<span class="hint" id="tile-url-hint">{hint}</span>{/if}
        </div>
        <div class="field">
          <label for="tile-description">{t.description} <span class="optional">({t.optional})</span></label>
          <input id="tile-description" class="input" bind:value={form.description} maxlength="200" />
        </div>
      {/if}
      {#if sections.length > 1}
        <div class="field">
          <label for="tile-section">{t.section}</label>
          <select id="tile-section" class="input" bind:value={form.section_id}>
            {#each sections as s (s.id)}<option value={s.id}>{s.label}</option>{/each}
          </select>
        </div>
      {/if}
      {#if !builtin}
        <label class="check"><input type="checkbox" bind:checked={form.new_tab} /> {t.newTab}</label>
        {#if admin}
          <label class="check"><input type="checkbox" bind:checked={form.status} /> {t.statusCheck}</label>
        {/if}
      {/if}

      {#if builtin && appApi}
        <fieldset class="data">
          <legend>{t.widgetSettings}</legend>
          <p class="hint">{appApi.key_help[locale]}</p>
          {#if appApi.least_privilege[locale]}<p class="hint">{appApi.least_privilege[locale]}</p>{/if}
          {#each appApi.fields as field (field.id)}{@render fieldInput(field)}{/each}
        </fieldset>
      {:else if admin && app && appApi}
        <fieldset class="data">
          <legend>{t.appData}</legend>
          <label class="check">
            <input type="checkbox" bind:checked={dataEnabled} />
            <span><strong>{t.showData}</strong><small>{t.showDataHint}</small></span>
          </label>
          {#if dataEnabled}
            <dl class="help">
              <dt>{t.whereKey}</dt>
              <dd>{appApi.key_help[locale]}</dd>
              <dt>{t.leastPrivilege}</dt>
              <dd>{appApi.least_privilege[locale]}</dd>
            </dl>
            {#if appApi.min_version}<p class="hint">{t.minVersion(appApi.min_version)}</p>{/if}
            {#each appApi.fields as field (field.id)}{@render fieldInput(field)}{/each}
            <fieldset class="widgets">
              <legend>{t.widgetsToShow}</legend>
              {#each app.widgets as w (w.id)}
                <label class="check">
                  <input
                    type="checkbox"
                    checked={widgets.includes(w.id)}
                    onchange={(e) => toggleWidget(w.id, e.currentTarget.checked)}
                  />
                  {w.name[locale]}
                </label>
              {/each}
            </fieldset>
            {#if app.actions.length}
              <fieldset class="widgets">
                <legend>{t.actions}</legend>
                {#each app.actions as a (a.id)}
                  <label class="check">
                    <input
                      type="checkbox"
                      checked={actions.includes(a.id)}
                      onchange={(e) => toggleAction(a.id, e.currentTarget.checked)}
                    />
                    <span>{a.name[locale]} <span class="risk {a.risk}">{t.risks[a.risk]}</span></span>
                  </label>
                {/each}
                <span class="hint">{t.actionsHint}</span>
                {#if log}
                  <details class="log">
                    <summary>{t.actionLog}</summary>
                    {#if log.length}
                      <ul>
                        {#each log as entry (entry.at_ms + entry.op)}
                          <li class:failed={entry.error}>
                            {logLine(entry)} · {entry.error ? t.logResult.failed : t.logResult.ok}
                          </li>
                        {/each}
                      </ul>
                    {:else}
                      <p class="hint">{t.actionLogEmpty}</p>
                    {/if}
                  </details>
                {/if}
              </fieldset>
            {/if}
            {#if https}
              <label class="check">
                <input type="checkbox" bind:checked={selfSigned} />
                <span
                  ><strong>{t.selfSigned}</strong><small
                    >{t.selfSignedHint}{tile?.integration?.pinned && selfSigned ? ` ${t.pinned}` : ''}</small
                  ></span
                >
              </label>
            {/if}
            {#if appApi.fields.some((f) => f.secret)}<p class="hint">{t.secretsNote}</p>{/if}
          {/if}
        </fieldset>
      {/if}

      {#if admin && !builtin}
        <details bind:open={advancedOpen}>
          <summary>{t.advanced}</summary>
          <div class="field">
            <label for="tile-probe">{t.probeUrl} <span class="optional">({t.optional})</span></label>
            <input
              id="tile-probe"
              class="input"
              type="url"
              bind:value={form.probe_url}
              placeholder="http://192.168.1.10:8096"
              spellcheck="false"
              autocapitalize="none"
              aria-describedby="tile-probe-hint"
            />
            <span class="hint" id="tile-probe-hint">{t.probeUrlHint}</span>
          </div>
        </details>
      {/if}
      {#if admin}
        <VisibilityPicker bind:visibility={form.visibility} bind:selected={form.groups} {groups} />
      {/if}
      {#if error}<p class="alert" role="alert">{error}</p>{/if}
    </form>
  {/if}
</Dialog>

{#snippet fieldInput(field: CatalogField)}
  <div class="field">
    <label for="api-{field.id}">
      {field.label[locale]}
      {#if field.optional}<span class="optional">({t.optional})</span>{/if}
    </label>
    {#if field.secret && generated !== field.id}
      <div class="with-action">
        <PasswordInput
          id="api-{field.id}"
          bind:value={fields[field.id]}
          autocomplete="new-password"
          required={!savedIntegration && !field.optional}
          placeholder={savedIntegration ? t.keptSecret : field.placeholder}
        />
        {#if appApi?.generated_token}
          <button class="btn btn-ghost small" type="button" onclick={() => generateToken(field.id)}>{t.generate}</button>
        {/if}
      </div>
      {#if savedIntegration && field.optional}
        <label class="check hint">
          <input type="checkbox" bind:group={forget} value={field.id} />
          {t.forgetSecret}
        </label>
      {/if}
    {:else if field.input === 'multiline'}
      <textarea
        id="api-{field.id}"
        class="input"
        rows="5"
        maxlength="2000"
        bind:value={fields[field.id]}
        placeholder={field.placeholder}
        spellcheck={field.id === 'text'}
      ></textarea>
    {:else if field.input === 'choice'}
      <select id="api-{field.id}" class="input" bind:value={fields[field.id]}>
        {#each field.choices ?? [] as choice (choice.id)}<option value={choice.id}>{choice.label[locale]}</option>{/each}
      </select>
    {:else}
      <input
        id="api-{field.id}"
        class="input"
        type={field.input === 'date' ? 'date' : 'text'}
        bind:value={fields[field.id]}
        placeholder={field.placeholder}
        autocomplete="off"
        spellcheck="false"
        autocapitalize="none"
      />
      {#if generated === field.id}<span class="hint">{t.generatedHint}</span>{/if}
    {/if}
    {#if field.hint}<span class="hint">{field.hint[locale]}</span>{/if}
  </div>
{/snippet}

{#snippet formFooter()}
  {#if tile && ondelete}
    <button class="btn btn-danger" type="button" onclick={remove}>{t.delete}</button>
  {:else}
    <button class="btn btn-ghost" type="button" onclick={() => (step = 'pick')}>{t.back}</button>
  {/if}
  <span class="spacer"></span>
  <button class="btn btn-primary" type="submit" form="tile-form" disabled={busy}>{t.save}</button>
{/snippet}

<style>
  .choices {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 8px;
    margin-top: 14px;
  }
  .choice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px;
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    cursor: pointer;
    min-width: 0;
  }
  .choice:hover,
  .choice:focus-visible {
    border-color: var(--accent);
  }
  .suggestions {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .suggestions li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 0;
  }
  .suggestions li + li {
    border-top: 1px solid var(--border);
  }
  .what {
    flex: 1;
    display: grid;
    min-width: 0;
  }
  .what strong,
  .what small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .what small {
    color: var(--muted);
  }
  textarea {
    resize: vertical;
    min-height: 90px;
  }
  .choice.wide {
    grid-column: 1 / -1;
  }
  .group {
    margin: 18px 0 0;
    font-size: 0.8rem;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .none {
    margin-top: 14px;
    color: var(--muted);
  }
  .choice span:last-child {
    display: grid;
    min-width: 0;
  }
  .choice strong,
  .choice small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .choice small {
    color: var(--muted);
  }
  .plus {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    flex: none;
    border-radius: 22%;
    border: 1px dashed var(--muted);
    color: var(--muted);
    font-size: 1.3rem;
  }
  form {
    display: grid;
    gap: 14px;
  }
  .icon-row {
    display: flex;
    gap: 14px;
    align-items: flex-start;
  }
  .icon-actions {
    display: grid;
    gap: 6px;
  }
  .label {
    font-weight: 600;
    font-size: 0.9rem;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .hint {
    font-size: 0.82rem;
    color: var(--muted);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .check:has(small) {
    align-items: flex-start;
  }
  .check:has(small) input {
    margin-top: 3px;
  }
  .check span {
    display: grid;
  }
  .check small {
    color: var(--muted);
    font-size: 0.82rem;
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 10px;
    min-width: 0;
  }
  legend {
    font-weight: 600;
    font-size: 0.9rem;
    margin-bottom: 8px;
  }
  .data {
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--surface-2) 50%, transparent);
  }
  .data legend {
    padding: 0 4px;
    margin-bottom: 0;
  }
  .widgets {
    gap: 6px;
  }
  .help {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 10px;
    margin: 0;
    font-size: 0.85rem;
  }
  .help dt {
    font-weight: 600;
  }
  .help dd {
    margin: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .with-action {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .with-action > :global(:first-child) {
    flex: 1;
  }
  .risk {
    justify-self: start;
    padding: 0 7px;
    border-radius: 999px;
    font-size: 0.72rem;
    font-weight: 700;
    color: var(--ok);
    background: color-mix(in srgb, var(--ok) 15%, transparent);
  }
  .risk.medium {
    color: var(--warn);
    background: color-mix(in srgb, var(--warn) 16%, transparent);
  }
  .log ul {
    margin: 6px 0 0;
    padding-left: 18px;
    display: grid;
    gap: 2px;
    font-size: 0.82rem;
    color: var(--muted);
  }
  .log li.failed {
    color: var(--danger);
  }
  .log summary {
    font-size: 0.85rem;
  }
  details summary {
    cursor: pointer;
    font-weight: 600;
    font-size: 0.9rem;
  }
  details[open] summary {
    margin-bottom: 10px;
  }
  .spacer {
    flex: 1;
  }
</style>
