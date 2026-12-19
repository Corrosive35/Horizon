<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { dismissable } from './dismiss';
  import { t } from './i18n';

  let {
    title,
    onclose,
    children,
    footer,
    wide = false,
  }: { title: string; onclose: () => void; children: Snippet; footer?: Snippet; wide?: boolean } = $props();

  const id = $props.id();
  let dialog: HTMLDialogElement;

  onMount(() => dialog.showModal());
</script>

<dialog
  bind:this={dialog}
  class="card dialog"
  class:wide
  {onclose}
  use:dismissable={() => dialog.close()}
  aria-labelledby="{id}-title"
>
  <header>
    <h2 id="{id}-title">{title}</h2>
    <button class="icon-btn" type="button" aria-label={t.close} onclick={() => dialog.close()}>
      <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
        ><path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg
      >
    </button>
  </header>
  <div class="body">{@render children()}</div>
  {#if footer}
    <footer>{@render footer()}</footer>
  {/if}
</dialog>

<style>
  .dialog {
    width: min(520px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
    padding: 0;
    color: var(--text);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .dialog[open] {
    display: flex;
  }
  .dialog.wide {
    width: min(720px, calc(100vw - 32px));
  }
  .dialog::backdrop {
    background: rgba(5, 8, 18, 0.55);
    backdrop-filter: blur(2px);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 20px 8px;
  }
  h2 {
    font-size: 1.1rem;
  }
  .body {
    padding: 8px 20px 20px;
    overflow-y: auto;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
  }
</style>
