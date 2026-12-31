import type { TemperatureUnit } from './api';

const FAHRENHEIT_REGIONS = ['US', 'BS', 'BZ', 'FM', 'KY', 'LR', 'MH', 'PW'];

/**
 * La région de la langue ne suffit pas : beaucoup de navigateurs hors des États-Unis sont en « en-US ». Le fuseau
 * horaire de l'appareil tranche.
 */
function fahrenheitHere(): boolean {
  const region = new Intl.Locale(navigator.language).region ?? '';
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? '';
  return FAHRENHEIT_REGIONS.includes(region) && /^(America|Pacific|US|Africa\/Monrovia)/.test(zone);
}

let choice = $state<TemperatureUnit>('auto');

export function setTemperature(unit: TemperatureUnit | undefined) {
  choice = unit ?? 'auto';
}

function convert(celsius: number): { value: number; unit: string } {
  const fahrenheit = choice === 'fahrenheit' || (choice === 'auto' && fahrenheitHere());
  return fahrenheit ? { value: (celsius * 9) / 5 + 32, unit: '°F' } : { value: celsius, unit: '°C' };
}

/** « 21 °C » ou « 70 °F ». */
export function formatTemperature(celsius: number): string {
  const { value, unit } = convert(celsius);
  return `${Math.round(value)} ${unit}`;
}

/** « 21° » : météo, où l'unité va de soi. */
export function formatDegrees(celsius: number): string {
  return `${Math.round(convert(celsius).value)}°`;
}
