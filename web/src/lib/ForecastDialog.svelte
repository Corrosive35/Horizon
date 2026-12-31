<script lang="ts">
  import type { Weather } from './api';
  import Dialog from './Dialog.svelte';
  import { formatPercent } from './format';
  import { parseDate } from './rows';
  import { formatDegrees } from './units.svelte';
  import WeatherIcon from './WeatherIcon.svelte';
  import { region, t } from './i18n';

  let { weather, onclose }: { weather: Weather; onclose: () => void } = $props();

  const weekday = new Intl.DateTimeFormat(region, { weekday: 'long' });
  const integer = new Intl.NumberFormat(region, { maximumFractionDigits: 0 });

  // Bornes de l'indice européen de qualité de l'air.
  const air = $derived.by(() => {
    const aqi = weather.air?.aqi;
    if (aqi === undefined) return null;
    const level = [20, 40, 60, 80, 100].findIndex((max) => aqi <= max);
    return { aqi, level: level < 0 ? 5 : level };
  });
  const pollens = $derived(Object.entries(weather.air?.pollens ?? {}).sort((a, b) => b[1] - a[1]));

  // Heures locales du lieu, données telles quelles par Open-Meteo.
  const hour = (value: string) => value.slice(11, 16);

  function dayName(date: string, index: number): string {
    const day = parseDate(date);
    return index === 0 || !day ? t.today : weekday.format(day);
  }
</script>

<Dialog title={t.weatherIn(weather.place)} {onclose}>
  <ul class="days">
    {#each weather.days as day, i (day.date)}
      <li>
        <span class="day">{dayName(day.date, i)}</span>
        <WeatherIcon code={day.code} day={true} size={30} />
        <span class="range"><strong>{formatDegrees(day.max)}</strong> <span class="muted">{formatDegrees(day.min)}</span></span>
        <span class="muted rain">{day.rain === undefined ? '' : `${t.rain} ${formatPercent(day.rain)}`}</span>
      </li>
    {/each}
  </ul>
  <dl>
    {#if weather.sunrise && weather.sunset}
      <div><dt>{t.sunrise}</dt><dd>{hour(weather.sunrise)}</dd></div>
      <div><dt>{t.sunset}</dt><dd>{hour(weather.sunset)}</dd></div>
    {/if}
    {#if air}
      <div>
        <dt>{t.airQuality}</dt>
        <dd class:bad={air.level >= 3}>{t.airLevels[air.level]} ({integer.format(air.aqi)})</dd>
      </div>
    {/if}
    {#if weather.air}
      <div>
        <dt>{t.pollenTitle}</dt>
        <dd>
          {#each pollens as [id, value] (id)}
            <span class="pollen">{t.pollens[id] ?? id} <span class="muted">{integer.format(Math.ceil(value))} {t.pollenUnit}</span></span>
          {:else}
            {t.pollenNone}
          {/each}
        </dd>
      </div>
    {/if}
  </dl>
  <p class="muted source">{t.weatherSource}</p>
</Dialog>

<style>
  .days {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .days li {
    display: grid;
    grid-template-columns: 1fr 34px 84px 96px;
    align-items: center;
    gap: 10px;
    padding: 6px 0;
  }
  .days li + li {
    border-top: 1px solid var(--border);
  }
  .day::first-letter {
    text-transform: uppercase;
  }
  .day {
    display: inline-block;
  }
  .range,
  .rain {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .muted {
    color: var(--muted);
    font-size: 0.88rem;
  }
  dl {
    display: grid;
    gap: 8px;
    margin: 14px 0 0;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 16px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    text-align: right;
  }
  dd.bad {
    color: var(--danger);
  }
  .pollen {
    display: block;
  }
  .source {
    margin-top: 14px;
    font-size: 0.78rem;
  }
</style>
