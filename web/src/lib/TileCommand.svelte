<script lang="ts">
  import { api, type ActionDef } from './api';
  import { actionError } from './actions';
  import { localized } from './format';
  import { t } from './i18n';

  let {
    tile,
    command,
    ondone,
    onnotice,
  }: { tile: number; command: ActionDef; ondone: () => void; onnotice: (message: string) => void } = $props();

  let busy = $state(false);
  let started = $state(false);

  async function run() {
    busy = true;
    try {
      await api.runAction(tile, command.id, {});
      started = true;
      setTimeout(() => (started = false), 4000);
      ondone();
    } catch (e) {
      onnotice(actionError(e));
    } finally {
      busy = false;
    }
  }
</script>

<button class="command" type="button" disabled={busy || started} onclick={run}>
  {started ? t.commandStarted : localized(command.name)}
</button>

<style>
  .command {
    padding: 3px 10px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface-2);
    color: var(--text);
    font: inherit;
    font-size: 0.8rem;
    cursor: pointer;
  }
  .command:hover:not(:disabled),
  .command:focus-visible {
    border-color: var(--accent);
  }
  .command:disabled {
    cursor: default;
    opacity: 0.7;
  }
</style>
