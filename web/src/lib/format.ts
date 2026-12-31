import type { Stat, TileStatus } from './api';
import { locale, localized, region, t } from './i18n';
import { formatTemperature } from './units.svelte';

const integer = new Intl.NumberFormat(region, { maximumFractionDigits: 0 });
const percent = new Intl.NumberFormat(region, { style: 'percent', maximumFractionDigits: 0 });

export function formatBytes(bytes: number): string {
  const units = locale === 'fr' ? ['o', 'Ko', 'Mo', 'Go', 'To', 'Po'] : ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  let value = bytes;
  let unit = 0;
  while (Math.abs(value) >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toLocaleString(region, { maximumFractionDigits: digits })} ${units[unit]}`;
}

export function formatPercent(value: number): string {
  return percent.format(value / 100);
}

export function formatStat(stat: Stat): string {
  const v = stat.value;
  if (typeof v !== 'number') return localized(v);
  switch (stat.unit) {
    case 'percent':
      return formatPercent(v);
    case 'bytes':
      return formatBytes(v);
    case 'bytes_per_second':
      return `${formatBytes(v)}/s`;
    case 'celsius':
      return formatTemperature(v);
    default:
      return integer.format(v);
  }
}

export function statusText(status: TileStatus): string {
  if (status.state === 'maintenance') return t.statusMaintenance;
  if (status.state === 'up') return status.ms === undefined ? t.statusUp : `${t.statusUp} · ${status.ms} ms`;
  const reason = status.error ? t.statusErrors[status.error] : status.code ? `HTTP ${status.code}` : '';
  return reason ? `${t.statusDown} (${reason})` : t.statusDown;
}

export function problemText(error: string, http?: number): string {
  const text = t.problems[error] ?? t.problems.bad_response!;
  return http ? `${text} (HTTP ${http})` : text;
}
