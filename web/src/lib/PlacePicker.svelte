<script lang="ts">
  import { api, type Place } from './api';
  import { errorText, locale, t } from './i18n';

  let { place = $bindable() }: { place: Place | null } = $props();

  let query = $state('');
  let places = $state<(Place & { detail: string })[] | null>(null);
  let error = $state('');
  let timer: ReturnType<typeof setTimeout> | undefined;

  function search() {
    clearTimeout(timer);
    error = '';
    const q = query.trim();
    if (q.length < 2) {
      places = null;
      return;
    }
    timer = setTimeout(async () => {
      try {
        const found = await api.places(q, locale);
        if (query.trim() === q) places = found;
      } catch (e) {
        error = errorText(e);
      }
    }, 350);
  }

  function choose(found: Place) {
    place = { name: found.name, latitude: found.latitude, longitude: found.longitude };
    query = '';
    places = null;
  }
</script>

<fieldset>
  <legend>{t.weather}</legend>
  {#if place}
    <div class="place">
      <strong>{place.name}</strong>
      <button class="btn btn-ghost small" type="button" onclick={() => (place = null)}>{t.weatherRemove}</button>
    </div>
  {:else}
    <input
      class="input"
      type="search"
      bind:value={query}
      oninput={search}
      placeholder={t.weatherSearch}
      aria-label={t.weatherSearch}
      autocomplete="off"
    />
    {#if places?.length}
      <ul class="places">
        {#each places as found, i (i)}
          <li>
            <button type="button" onclick={() => choose(found)}>
              <strong>{found.name}</strong>
              {#if found.detail}<small>{found.detail}</small>{/if}
            </button>
          </li>
        {/each}
      </ul>
    {:else if places}
      <p class="hint">{t.weatherNoResult}</p>
    {:else}
      <p class="hint">{t.weatherNone}</p>
    {/if}
  {/if}
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
  <p class="hint">{t.weatherHint}</p>
</fieldset>

<style>
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 8px;
  }
  legend {
    font-weight: 600;
    font-size: 0.9rem;
    margin-bottom: 8px;
  }
  .hint {
    color: var(--muted);
    font-size: 0.82rem;
  }
  .place {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .places {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 4px;
  }
  .places button {
    width: 100%;
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 8px 10px;
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    cursor: pointer;
  }
  .places button:hover,
  .places button:focus-visible {
    border-color: var(--accent);
  }
  .places small {
    color: var(--muted);
  }
</style>
