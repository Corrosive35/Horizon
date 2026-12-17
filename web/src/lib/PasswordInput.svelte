<script lang="ts">
  import { t } from './i18n';

  let {
    id,
    value = $bindable(''),
    autocomplete,
    describedby,
    required = true,
    placeholder,
  }: {
    id: string;
    value?: string;
    autocomplete: 'current-password' | 'new-password';
    describedby?: string;
    required?: boolean;
    placeholder?: string;
  } = $props();

  let visible = $state(false);
</script>

<div class="wrap">
  <input
    {id}
    class="input"
    type={visible ? 'text' : 'password'}
    bind:value
    {autocomplete}
    aria-describedby={describedby}
    {required}
    {placeholder}
  />
  <button
    type="button"
    class="toggle"
    aria-label={visible ? t.hidePassword : t.showPassword}
    aria-pressed={visible}
    onclick={() => (visible = !visible)}
  >
    {#if visible}
      <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
        ><path
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
          d="M3 3l18 18M10.6 10.6a2 2 0 0 0 2.8 2.8M9.9 5.1A10.4 10.4 0 0 1 12 5c6.5 0 10 7 10 7a17.6 17.6 0 0 1-3.2 4.1M6.1 6.1C3.6 7.8 2 12 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.9-1.9"
        /></svg
      >
    {:else}
      <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
        ><path fill="none" stroke="currentColor" stroke-width="2" d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z" /><circle
          cx="12"
          cy="12"
          r="3"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
        /></svg
      >
    {/if}
  </button>
</div>

<style>
  .wrap {
    position: relative;
  }
  .wrap .input {
    padding-right: 44px;
  }
  .toggle {
    position: absolute;
    top: 50%;
    right: 6px;
    transform: translateY(-50%);
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .toggle:hover {
    color: var(--text);
    background: var(--border);
  }
</style>
