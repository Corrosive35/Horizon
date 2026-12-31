<script lang="ts">
  import { brand } from './brand.svelte';

  let { size = 32 }: { size?: number } = $props();
  const id = `sun-${Math.random().toString(36).slice(2, 8)}`;
</script>

{#if brand.logo}
  <img src={brand.logo} width={size} height={size} alt="" />
{:else}
  <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
    <defs>
      <linearGradient {id} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#ffc27a" />
        <stop offset="1" stop-color="#ff6f61" />
      </linearGradient>
    </defs>
    <rect width="64" height="64" rx="14" fill="#0f1528" />
    <path d="M14 42a18 18 0 0 1 36 0z" fill="url(#{id})" />
    <rect x="9" y="44" width="46" height="4" rx="2" fill="#ffd9b0" />
    <rect x="17" y="51" width="30" height="3" rx="1.5" fill="#ffd9b0" opacity=".45" />
  </svg>
{/if}

<style>
  img {
    object-fit: contain;
  }
</style>
