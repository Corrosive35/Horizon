<script lang="ts">
  import { api, type Appearance, type Background, type Place, type TileSize } from './api';
  import { applyAppearance } from './appearance';
  import Dialog from './Dialog.svelte';
  import { errorText, locale, t } from './i18n';

  let {
    appearance,
    onsave,
    onclose,
  }: { appearance: Appearance; onsave: (a: Appearance) => Promise<void>; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let draft = $state<Appearance>({ ...appearance });
  let error = $state('');
  let saved = false;
  let placeQuery = $state('');
  let places = $state<(Place & { detail: string })[] | null>(null);
  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  const backgrounds: Background[] = ['horizon', 'dawn', 'ocean', 'forest', 'plain'];
  const sizes: TileSize[] = ['small', 'medium', 'large'];
  const accents = ['#ffa368', '#f87171', '#f472b6', '#a78bfa', '#60a5fa', '#2dd4bf', '#4ade80', '#facc15'];

  $effect(() => applyAppearance(draft));

  async function save() {
    error = '';
    try {
      await onsave({ ...draft });
      saved = true;
    } catch (e) {
      error = errorText(e);
    }
  }

  function searchPlaces() {
    clearTimeout(searchTimer);
    const q = placeQuery.trim();
    if (q.length < 2) {
      places = null;
      return;
    }
    searchTimer = setTimeout(async () => {
      try {
        const found = await api.places(q, locale);
        if (placeQuery.trim() === q) places = found;
      } catch (e) {
        error = errorText(e);
      }
    }, 350);
  }

  function choosePlace(place: Place) {
    draft.weather = { name: place.name, latitude: place.latitude, longitude: place.longitude };
    placeQuery = '';
    places = null;
  }

  function close() {
    if (!saved) applyAppearance(appearance);
    onclose();
  }
</script>

<Dialog title={t.appearance} onclose={close}>
  <div class="grid">
    <fieldset>
      <legend>{t.background}</legend>
      <div class="options">
        {#each backgrounds as bg (bg)}
          <label class="swatch bg-{bg}" class:active={draft.background === bg}>
            <input class="sr-only" type="radio" name="bg" value={bg} bind:group={draft.background} />
            <span>{t.backgrounds[bg]}</span>
          </label>
        {/each}
      </div>
    </fieldset>

    <fieldset>
      <legend>{t.accent}</legend>
      <div class="options accents">
        <label class="dot default" class:active={!draft.accent} title={t.accentDefault}>
          <input class="sr-only" type="radio" name="accent" checked={!draft.accent} onchange={() => (draft.accent = null)} />
          <span class="sr-only">{t.accentDefault}</span>
        </label>
        {#each accents as color (color)}
          <label class="dot" class:active={draft.accent === color} style:background={color} title={color}>
            <input class="sr-only" type="radio" name="accent" value={color} bind:group={draft.accent} />
            <span class="sr-only">{color}</span>
          </label>
        {/each}
        <label class="custom" title={t.accentCustom}>
          <input
            type="color"
            value={draft.accent ?? '#ffa368'}
            oninput={(e) => (draft.accent = (e.currentTarget as HTMLInputElement).value)}
          />
          <span class="sr-only">{t.accentCustom}</span>
        </label>
      </div>
    </fieldset>

    <fieldset>
      <legend>{t.tileSize}</legend>
      <div class="options">
        {#each sizes as size (size)}
          <label class="pill" class:active={draft.tile_size === size}>
            <input class="sr-only" type="radio" name="size" value={size} bind:group={draft.tile_size} />
            {t.sizes[size]}
          </label>
        {/each}
      </div>
    </fieldset>

    <div class="toggles">
      <label class="check"><input type="checkbox" bind:checked={draft.show_clock} /> {t.showClock}</label>
      <label class="check"><input type="checkbox" bind:checked={draft.show_greeting} /> {t.showGreeting}</label>
      <label class="check"><input type="checkbox" bind:checked={draft.show_resources} /> {t.showResources}</label>
    </div>

    <fieldset>
      <legend>{t.weather}</legend>
      {#if draft.weather}
        <div class="place">
          <strong>{draft.weather.name}</strong>
          <button class="btn btn-ghost small" type="button" onclick={() => (draft.weather = null)}>{t.weatherRemove}</button>
        </div>
      {:else}
        <input
          class="input"
          type="search"
          bind:value={placeQuery}
          oninput={searchPlaces}
          placeholder={t.weatherSearch}
          aria-label={t.weatherSearch}
          autocomplete="off"
        />
        {#if places?.length}
          <ul class="places">
            {#each places as place, i (i)}
              <li>
                <button type="button" onclick={() => choosePlace(place)}>
                  <strong>{place.name}</strong>
                  {#if place.detail}<small>{place.detail}</small>{/if}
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
      <p class="hint">{t.weatherHint}</p>
    </fieldset>
    {#if error}<p class="alert" role="alert">{error}</p>{/if}
  </div>

  {#snippet footer()}
    <span class="spacer"></span>
    <button class="btn btn-primary" type="button" onclick={save}>{t.save}</button>
  {/snippet}
</Dialog>

<style>
  .grid {
    display: grid;
    gap: 18px;
  }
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
  .options {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  label {
    cursor: pointer;
  }
  .swatch {
    width: 84px;
    height: 56px;
    display: flex;
    align-items: flex-end;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    border: 2px solid var(--border);
    font-size: 0.8rem;
    font-weight: 600;
    color: #fff;
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.6);
  }
  .bg-horizon {
    background: linear-gradient(180deg, #2a3570, #10162c 55%, #ff9a62);
  }
  .bg-dawn {
    background: linear-gradient(180deg, #3b2a5a, #1a1430 50%, #ff7a8a);
  }
  .bg-ocean {
    background: linear-gradient(180deg, #123a5a, #0b1a2c 55%, #2dd4bf);
  }
  .bg-forest {
    background: linear-gradient(180deg, #1f3a2a, #0f1a14 55%, #8bd17c);
  }
  .bg-plain {
    background: #141a2e;
  }
  .active {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent);
  }
  .accents {
    align-items: center;
  }
  .dot {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: 2px solid var(--border);
  }
  .dot.default {
    background: conic-gradient(#ffa368, #c4501c, #ffa368);
  }
  .custom input {
    width: 36px;
    height: 32px;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
  }
  .pill {
    padding: 6px 14px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface-2);
  }
  .pill.active {
    box-shadow: none;
    background: var(--accent-soft);
  }
  label:has(:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .toggles {
    display: grid;
    gap: 8px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .spacer {
    flex: 1;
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
