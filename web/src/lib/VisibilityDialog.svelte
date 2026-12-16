<script lang="ts">
  import type { Access, GroupRef } from './api';
  import Dialog from './Dialog.svelte';
  import VisibilityPicker from './VisibilityPicker.svelte';
  import { errorText, t } from './i18n';

  let {
    title,
    access,
    groups,
    onsave,
    onclose,
  }: {
    title: string;
    access: Access | undefined;
    groups: GroupRef[];
    onsave: (access: Access) => Promise<void>;
    onclose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let visibility = $state(access?.visibility ?? 'everyone');
  // svelte-ignore state_referenced_locally
  let selected = $state(access?.groups ?? []);
  let error = $state('');

  async function save() {
    error = '';
    try {
      await onsave({ visibility, groups: visibility === 'groups' ? selected : [] });
    } catch (e) {
      error = errorText(e);
    }
  }
</script>

<Dialog {title} {onclose}>
  <VisibilityPicker bind:visibility bind:selected {groups} />
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
  {#snippet footer()}
    <span class="spacer"></span>
    <button class="btn btn-primary" type="button" onclick={save}>{t.save}</button>
  {/snippet}
</Dialog>

<style>
  .alert {
    margin-top: 12px;
  }
  .spacer {
    flex: 1;
  }
</style>
