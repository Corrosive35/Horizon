<script lang="ts">
  import { iconUrl } from './api';
  import { theme } from './theme.svelte';

  let { icon, name, size = 40 }: { icon: string | null; name: string; size?: number } = $props();

  let failed = $state(false);
  const src = $derived(failed ? null : iconUrl(icon, theme.dark));
  const letter = $derived((name.trim()[0] ?? '?').toUpperCase());
  const hue = $derived([...name].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7));

  $effect(() => {
    void icon;
    failed = false;
  });
</script>

{#if src}
  <img
    class="icon"
    class:plate={icon?.startsWith('upload:')}
    {src}
    alt=""
    width={size}
    height={size}
    loading="lazy"
    onerror={() => (failed = true)}
  />
{:else}
  <span
    class="icon letter"
    style:width="{size}px"
    style:height="{size}px"
    style:font-size="{size * 0.45}px"
    style:--hue={hue}
    aria-hidden="true">{letter}</span
  >
{/if}

<style>
  .icon {
    flex: none;
    border-radius: 22%;
    object-fit: contain;
  }
  /* Beaucoup de favicons sont noirs sur fond transparent : invisibles en thème sombre sans ce fond clair. */
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme='light'])) .plate {
      background: #eef0f6;
      padding: 3px;
    }
  }
  :global(:root[data-theme='dark']) .plate {
    background: #eef0f6;
    padding: 3px;
  }
  .letter {
    display: grid;
    place-items: center;
    font-weight: 700;
    color: hsl(var(--hue) 70% 85%);
    background: hsl(var(--hue) 45% 32%);
  }
</style>
