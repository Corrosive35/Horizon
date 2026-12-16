<script lang="ts">
  import { api, type CatalogApp, type GroupRef, type Tile, type TileInput } from './api';
  import Dialog from './Dialog.svelte';
  import TileIcon from './TileIcon.svelte';
  import VisibilityPicker from './VisibilityPicker.svelte';
  import { errorText, locale, normalize, t } from './i18n';

  let {
    catalog,
    sections,
    groups,
    sectionId,
    tile,
    onsave,
    ondelete,
    onclose,
  }: {
    catalog: CatalogApp[];
    sections: { id: number; label: string }[];
    groups: GroupRef[];
    sectionId: number;
    tile?: Tile;
    onsave: (input: TileInput) => Promise<void>;
    ondelete?: () => Promise<void>;
    onclose: () => void;
  } = $props();

  // L'état du formulaire part des props à l'ouverture, puis vit sa vie.
  // svelte-ignore state_referenced_locally
  let step = $state<'pick' | 'form'>(tile ? 'form' : 'pick');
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
    visibility: tile?.access?.visibility ?? 'everyone',
    groups: tile?.access?.groups ?? [],
  });
  let hint = $state('');
  let error = $state('');
  let busy = $state(false);
  let faviconStatus = $state<'' | 'loading' | 'none'>('');
  let fileInput: HTMLInputElement | undefined = $state();

  const app = $derived(catalog.find((a) => a.id === form.app_id));
  const candidateUrl = $derived(toUrl(query.trim()));
  const matches = $derived.by(() => {
    const q = normalize(query.trim());
    if (!q) return catalog;
    return catalog.filter((a) =>
      [a.name, a.category, t.categories[a.category] ?? '', ...a.keywords].some((s) => normalize(s).includes(q)),
    );
  });

  function toUrl(q: string): string | null {
    if (!q || /\s/.test(q)) return null;
    if (/^https?:\/\/\S+$/i.test(q)) return q;
    if (/^\d{1,3}(\.\d{1,3}){3}(:\d+)?(\/.*)?$/.test(q)) return `http://${q}`;
    if (/^[\w-]+(\.[\w-]+)+(:\d+)?(\/.*)?$/.test(q) && /\.[a-z]{2,}/i.test(q)) return `https://${q}`;
    return null;
  }

  function appUrl(a: CatalogApp): string {
    const host = location.hostname.includes(':') ? `[${location.hostname}]` : location.hostname || 'localhost';
    const { scheme, port, path } = a.access;
    const defaultPort = (scheme === 'http' && port === 80) || (scheme === 'https' && port === 443);
    return `${scheme}://${host}${defaultPort ? '' : `:${port}`}${path}`;
  }

  function pickApp(a: CatalogApp) {
    form.name = a.name;
    form.url = appUrl(a);
    form.description = a.description[locale];
    form.app_id = a.id;
    form.icon = `catalog:${a.icon}`;
    hint = a.access.hint?.[locale] ?? t.urlPrefilled;
    step = 'form';
  }

  function pickUrl(url: string | null) {
    form.url = url ?? '';
    step = 'form';
    if (url) void fetchFavicon();
  }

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
      await onsave({ ...form, groups: form.visibility === 'groups' ? form.groups : [] });
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!ondelete || !tile || !confirm(t.confirmDeleteTile(tile.name))) return;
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
  }
</script>

<Dialog
  title={tile ? t.editTileTitle : t.newTileTitle}
  {onclose}
  wide={step === 'pick'}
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
      {#each matches as a (a.id)}
        <button class="choice" type="button" onclick={() => pickApp(a)}>
          <TileIcon icon="catalog:{a.icon}" name={a.name} size={36} />
          <span><strong>{a.name}</strong><small>{t.categories[a.category] ?? a.category}</small></span>
        </button>
      {/each}
      <button class="choice" type="button" onclick={() => pickUrl(candidateUrl)}>
        <span class="plus" aria-hidden="true">+</span>
        <span><strong>{t.customLink}</strong><small>{t.customLinkLead}</small></span>
      </button>
    </div>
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
            <button
              class="btn btn-ghost small"
              type="button"
              onclick={fetchFavicon}
              disabled={!form.url || faviconStatus === 'loading'}>{t.fetchFavicon}</button
            >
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
      {#if sections.length > 1}
        <div class="field">
          <label for="tile-section">{t.section}</label>
          <select id="tile-section" class="input" bind:value={form.section_id}>
            {#each sections as s (s.id)}<option value={s.id}>{s.label}</option>{/each}
          </select>
        </div>
      {/if}
      <label class="check"><input type="checkbox" bind:checked={form.new_tab} /> {t.newTab}</label>
      <VisibilityPicker bind:visibility={form.visibility} bind:selected={form.groups} {groups} />
      {#if error}<p class="alert" role="alert">{error}</p>{/if}
    </form>
  {/if}
</Dialog>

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
  .choice.wide {
    grid-column: 1 / -1;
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
  .spacer {
    flex: 1;
  }
</style>
