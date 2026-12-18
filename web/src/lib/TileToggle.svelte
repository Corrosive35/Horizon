<script lang="ts">
  import { api, type ToggleState } from './api';
  import { actionError } from './actions';
  import { t } from './i18n';

  let {
    tile,
    toggle,
    ondone,
    onnotice,
  }: { tile: number; toggle: ToggleState; ondone: () => void; onnotice: (message: string) => void } = $props();

  // L'état part du dernier relevé du serveur, et suit la réponse d'une action sans attendre le relevé suivant.
  let current = $derived(toggle);
  let choosing = $state(false);
  let busy = $state(false);
  let now = $state(Date.now());

  const labels = $derived(t.toggleLabels[current.action] ?? { on: t.ops.resume!, off: t.ops.pause! });
  const remaining = $derived(!current.on && current.until_ms ? Math.max(0, current.until_ms - now) : null);

  $effect(() => {
    if (current.on || !current.until_ms) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  $effect(() => {
    if (remaining === 0) current = { action: current.action, on: true };
  });

  function clock(ms: number): string {
    const total = Math.round(ms / 1000);
    const pad = (n: number) => String(n).padStart(2, '0');
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    return h ? `${h}:${pad(m)}:${pad(total % 60)}` : `${m}:${pad(total % 60)}`;
  }

  async function run(on: boolean, duration_s: number | null = null) {
    busy = true;
    choosing = false;
    try {
      const result = await api.runAction(tile, current.action, { on, duration_s });
      if (result.toggle) current = result.toggle;
      ondone();
    } catch (e) {
      onnotice(actionError(e));
    } finally {
      busy = false;
    }
  }
</script>

<div class="toggle">
  <button
    class="switch"
    type="button"
    role="switch"
    aria-checked={current.on}
    aria-expanded={current.on && current.timed ? choosing : undefined}
    aria-label={labels.on}
    disabled={busy}
    onclick={() => (!current.on ? run(true) : current.timed ? (choosing = !choosing) : run(false))}
  ></button>
  <span class="state">
    {current.on ? labels.on : labels.off}
    {#if !current.on && current.timed}<small>{remaining !== null ? t.resumeIn(clock(remaining)) : t.untilResumed}</small
      >{/if}
  </span>
  {#if !current.on && current.timed}
    <button class="link" type="button" disabled={busy} onclick={() => run(true)}>{t.ops.resume}</button>
  {/if}
</div>
{#if choosing}
  <div class="chips">
    {#each [300, 1800, 3600] as seconds (seconds)}
      <button class="chip" type="button" onclick={() => run(false, seconds)}>{t.durations[seconds]}</button>
    {/each}
    <button class="chip" type="button" onclick={() => run(false)}>{t.durationIndefinite}</button>
  </div>
{/if}

<style>
  .toggle {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 0.85rem;
  }
  .switch {
    position: relative;
    flex: none;
    width: 38px;
    height: 22px;
    border: 0;
    border-radius: 999px;
    background: var(--ok);
    cursor: pointer;
  }
  .switch::after {
    content: '';
    position: absolute;
    top: 3px;
    left: 19px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transition: left 0.15s;
  }
  .switch[aria-checked='false'] {
    background: var(--warn);
  }
  .switch[aria-checked='false']::after {
    left: 3px;
  }
  .switch:disabled {
    opacity: 0.6;
    cursor: progress;
  }
  .state {
    flex: 1;
    min-width: 0;
    display: grid;
  }
  .state small {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .link {
    border: 0;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 4px 10px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface-2);
    color: var(--text);
    font: inherit;
    font-size: 0.8rem;
    cursor: pointer;
  }
  .chip:hover,
  .chip:focus-visible {
    border-color: var(--accent);
  }
  @media (prefers-reduced-motion: reduce) {
    .switch::after {
      transition: none;
    }
  }
</style>
