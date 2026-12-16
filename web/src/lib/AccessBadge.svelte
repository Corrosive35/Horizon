<script lang="ts">
  import type { Access } from './api';
  import { t } from './i18n';

  let { access }: { access: Access | undefined } = $props();
</script>

{#if access?.visibility === 'groups'}
  <span class="badge" title={t.restricted} aria-label={t.restricted} role="img">
    <svg viewBox="0 0 24 24" width="13" height="13" aria-hidden="true"
      ><path
        d="M7 11V8a5 5 0 0110 0v3M5 11h14v10H5z"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linejoin="round"
      /></svg
    >
  </span>
{:else if access?.visibility === 'public'}
  <span class="badge public" title={t.publicBadge} aria-label={t.publicBadge} role="img">
    <svg viewBox="0 0 24 24" width="13" height="13" aria-hidden="true"
      ><circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2" /><path
        d="M3 12h18M12 3c3 3.5 3 14.5 0 18M12 3c-3 3.5-3 14.5 0 18"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
      /></svg
    >
  </span>
{/if}

<style>
  .badge {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .badge.public {
    background: color-mix(in srgb, #4ade80 18%, transparent);
    color: #4ade80;
  }
</style>
