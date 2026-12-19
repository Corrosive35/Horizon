<script lang="ts">
  import { onMount } from 'svelte';
  import { confirmation, type Question } from './confirm.svelte';
  import { dismissable } from './dismiss';
  import { t } from './i18n';

  let { question }: { question: Question } = $props();

  const id = $props.id();
  let dialog: HTMLDialogElement;
  let accepted = false;

  onMount(() => dialog.showModal());

  // Effacer la question met aussitôt la prop à null : la réponse part avant.
  function finish() {
    const current = question;
    current.resolve(accepted);
    if (confirmation.question === current) confirmation.question = null;
  }
</script>

<dialog
  bind:this={dialog}
  class="card confirm"
  role="alertdialog"
  aria-describedby="{id}-message"
  onclose={finish}
  use:dismissable={() => dialog.close()}
>
  <p id="{id}-message">{question.message}</p>
  <div class="buttons">
    <button class="btn btn-ghost" type="button" onclick={() => dialog.close()}>{t.cancel}</button>
    <button
      class="btn btn-danger"
      type="button"
      onclick={() => {
        accepted = true;
        dialog.close();
      }}>{question.action}</button
    >
  </div>
</dialog>

<style>
  .confirm {
    width: min(420px, calc(100vw - 32px));
    padding: 20px;
    color: var(--text);
  }
  .confirm::backdrop {
    background: rgba(5, 8, 18, 0.55);
    backdrop-filter: blur(2px);
  }
  p {
    margin: 0 0 18px;
    line-height: 1.45;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
