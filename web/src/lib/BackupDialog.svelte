<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type BackupsData, type DashboardData, type ImportMode, type ImportSummary } from './api';
  import Dialog from './Dialog.svelte';
  import { formatBytes } from './format';
  import { ask } from './confirm.svelte';
  import { errorText, locale, t } from './i18n';

  let { onimported, onclose }: { onimported: (d: DashboardData) => void; onclose: () => void } = $props();

  let backups = $state<BackupsData | null>(null);
  let file = $state<{ name: string; text: string } | null>(null);
  let preview = $state<ImportSummary | null>(null);
  let mode = $state<ImportMode>('replace');
  let done = $state<ImportSummary | null>(null);
  let error = $state('');
  let busy = $state(false);
  let input: HTMLInputElement | undefined = $state();

  const when = (ms: number) => new Date(ms).toLocaleString(locale, { dateStyle: 'medium', timeStyle: 'short' });

  onMount(async () => {
    try {
      backups = await api.backups();
    } catch (e) {
      error = errorText(e);
    }
  });

  async function choose(event: Event) {
    const picked = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!picked) return;
    error = '';
    preview = null;
    done = null;
    busy = true;
    try {
      file = { name: picked.name, text: await picked.text() };
      preview = (await api.importConfig(file.text, mode, true)).summary;
    } catch (e) {
      file = null;
      error = errorText(e);
    } finally {
      busy = false;
      if (input) input.value = '';
    }
  }

  async function apply() {
    if (!file || !preview) return;
    if (mode === 'replace' && !(await ask(t.confirmReplace(preview.current_boards), t.importReplace))) return;
    error = '';
    busy = true;
    try {
      const result = await api.importConfig(file.text, mode, false);
      if (result.dashboard) onimported(result.dashboard);
      done = result.summary;
      file = null;
      preview = null;
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title={t.backup} {onclose}>
  <section class="stack">
    <h3>{t.configTitle}</h3>
    <p class="hint">{t.configLead}</p>
    <div class="row">
      <a class="btn btn-ghost" href="api/config" download>{t.exportConfig}</a>
      <button class="btn btn-ghost" type="button" disabled={busy} onclick={() => input?.click()}>{t.importConfig}</button>
      <input bind:this={input} type="file" accept=".yaml,.yml,application/yaml" hidden onchange={choose} />
    </div>

    {#if file && preview}
      <div class="preview">
        <strong>{file.name}</strong>
        <p>{t.importContents(preview.boards, preview.sections, preview.tiles)}</p>
        {#if preview.new_groups.length}<p class="hint">{t.importGroups(preview.new_groups.join(', '))}</p>{/if}
        {#if preview.keys_needed}<p class="hint">{t.importKeys(preview.keys_needed)}</p>{/if}
        <fieldset>
          <legend class="label">{t.importMode}</legend>
          <label class="check"
            ><input type="radio" bind:group={mode} value="replace" />
            <span><strong>{t.importReplace}</strong><small>{t.importReplaceHint(preview.current_boards)}</small></span></label
          >
          <label class="check"
            ><input type="radio" bind:group={mode} value="merge" />
            <span><strong>{t.importMerge}</strong><small>{t.importMergeHint}</small></span></label
          >
        </fieldset>
        <div class="row">
          <button class="btn btn-primary" type="button" disabled={busy} onclick={apply}>{t.importApply}</button>
          <button class="btn btn-ghost" type="button" onclick={() => ((file = null), (preview = null))}>{t.cancel}</button>
        </div>
      </div>
    {/if}
    {#if done}
      <p class="ok" role="status">
        {t.importDone(done.boards, done.tiles)}{done.keys_needed ? ` ${t.importKeys(done.keys_needed)}` : ''}
      </p>
    {/if}
    {#if error}<p class="alert" role="alert">{error}</p>{/if}
  </section>

  <section class="stack copies">
    <h3>{t.copiesTitle}</h3>
    <p class="hint">{t.copiesLead(backups?.daily_kept ?? 7)}</p>
    {#if backups?.backups.length}
      <ul class="list">
        {#each backups.backups as b (b.name)}
          <li>
            <span class="who">
              <strong>{when(b.modified_ms)}</strong>
              <small>{b.before_upgrade ? t.copyBeforeUpgrade : t.copyDaily} · {formatBytes(b.size)}</small>
            </span>
            <a class="btn btn-ghost small" href="api/backups/{b.name}" download>{t.download}</a>
          </li>
        {/each}
      </ul>
    {:else if backups}
      <p class="hint">{t.copiesNone}</p>
    {/if}
    <a class="btn btn-ghost" href="api/backups/snapshot" download>{t.copyNow}</a>
    <p class="hint">{t.restoreHint}</p>
  </section>
</Dialog>

<style>
  .stack {
    display: grid;
    gap: 12px;
  }
  .copies {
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
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .stack > .btn {
    justify-self: start;
  }
  .preview {
    display: grid;
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
  }
  fieldset {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .label {
    margin-bottom: 2px;
    font-size: 0.82rem;
    color: var(--muted);
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    cursor: pointer;
  }
  .check input {
    margin-top: 3px;
  }
  .check span {
    display: grid;
  }
  .check small {
    color: var(--muted);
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
  .ok {
    color: #4ade80;
    font-size: 0.9rem;
  }
</style>
