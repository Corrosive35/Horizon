<script lang="ts">
  let { code, day, size = 26 }: { code: number; day: boolean; size?: number } = $props();

  // Codes météo de l'OMM, regroupés en sept pictogrammes.
  const kind = $derived(
    code === 0
      ? 'clear'
      : code <= 2
        ? 'partly'
        : code === 3
          ? 'cloudy'
          : code <= 48
            ? 'fog'
            : (code >= 71 && code <= 77) || code === 85 || code === 86
              ? 'snow'
              : code >= 95
                ? 'storm'
                : 'rain',
  );
  const cloud = 'M7 18h10a4 4 0 0 0 .6-7.95A6 6 0 0 0 6.1 11.2 3.5 3.5 0 0 0 7 18z';
</script>

<svg
  viewBox="0 0 24 24"
  width={size}
  height={size}
  aria-hidden="true"
  fill="none"
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
>
  {#if kind === 'clear' && day}
    <circle cx="12" cy="12" r="4" />
    <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
  {:else if kind === 'clear'}
    <path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" />
  {:else if kind === 'partly'}
    <path d="M8 3.5v1.2M3.6 8H2.4M4.9 4.9l.9.9M11.1 4.9l-.9.9M5.3 10.6A3 3 0 0 1 10.7 7" />
    <path d="M9 20h8a3.5 3.5 0 0 0 .5-6.96A5 5 0 0 0 8 13.6 3.2 3.2 0 0 0 9 20z" />
  {:else if kind === 'cloudy'}
    <path d={cloud} />
  {:else if kind === 'fog'}
    <path d="M4 9h16M3 13h18M5 17h14" />
  {:else if kind === 'snow'}
    <path d={cloud} transform="translate(0 -3)" />
    <path d="M8 19h.01M12 21h.01M16 19h.01" stroke-width="2.6" />
  {:else if kind === 'storm'}
    <path d={cloud} transform="translate(0 -3)" />
    <path d="M12 15l-2 4h4l-2 4" />
  {:else}
    <path d={cloud} transform="translate(0 -3)" />
    <path d="M8 18l-1 3M12 18l-1 3M16 18l-1 3" />
  {/if}
</svg>
