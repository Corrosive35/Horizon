import type { Row } from './api';
import { locale, t } from './i18n';

const DAY = 86_400_000;

/** Écart, en millisecondes, entre l'heure locale d'un fuseau et l'heure UTC à un instant donné. */
function offset(at: number, tz: string): number {
  const parts = new Intl.DateTimeFormat('en-US', {
    timeZone: tz,
    hourCycle: 'h23',
    year: 'numeric',
    month: 'numeric',
    day: 'numeric',
    hour: 'numeric',
    minute: 'numeric',
    second: 'numeric',
  }).formatToParts(at);
  const n = (type: string) => Number(parts.find((p) => p.type === type)?.value);
  return Date.UTC(n('year'), n('month') - 1, n('day'), n('hour'), n('minute'), n('second')) - at;
}

/** Date écrite par la source : jour seul, heure d'un fuseau nommé (agendas), ou date complète (RSS, API). */
export function parseDate(value: string | undefined, tz?: string): Date | null {
  if (!value) return null;
  const local = /^(\d{4})-(\d{2})-(\d{2})(?:T(\d{2}):(\d{2})(?::(\d{2}))?)?$/.exec(value);
  if (!local) {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? null : date;
  }
  const [y, mo, d, h, mi, s] = local.slice(1).map((v) => Number(v ?? 0)) as [number, number, number, number, number, number];
  if (local[4] === undefined || !tz) return new Date(y, mo - 1, d, h, mi, s);
  const wall = Date.UTC(y, mo - 1, d, h, mi, s);
  try {
    // Deux passes : l'écart se mesure à l'instant trouvé, pas à l'heure murale (changements d'heure).
    const first = wall - offset(wall, tz);
    return new Date(wall - offset(first, tz));
  } catch {
    // Fuseau inconnu du navigateur (noms de Windows dans les agendas Outlook) : heure prise telle quelle.
    return new Date(y, mo - 1, d, h, mi, s);
  }
}

/** Nombre de jours entre aujourd'hui et une date, en jours du calendrier. */
export function daysUntil(date: Date, now = new Date()): number {
  const day = (x: Date) => Date.UTC(x.getFullYear(), x.getMonth(), x.getDate());
  return Math.round((day(date) - day(now)) / DAY);
}

const time = new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit' });
const weekday = new Intl.DateTimeFormat(locale, { weekday: 'short' });
const short = new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short' });
const relative = new Intl.RelativeTimeFormat(locale, { numeric: 'auto', style: 'short' });

export function formatDay(date: Date): string {
  return short.format(date);
}

/** Moment d'un événement à venir : « 19:30 », « demain 19:30 », « jeu. 19:30 », « 24 déc. ». */
export function formatWhen(date: Date, allDay = false): string {
  const days = daysUntil(date);
  const at = allDay ? '' : time.format(date);
  if (days <= 0) return at || t.today;
  const day = days === 1 ? t.tomorrow : days < 7 ? weekday.format(date) : short.format(date);
  return at ? `${day} ${at}` : day;
}

/** Ancienneté d'un article : « il y a 3 h ». */
export function formatAgo(date: Date): string {
  const minutes = Math.round((date.getTime() - Date.now()) / 60_000);
  if (Math.abs(minutes) < 60) return relative.format(Math.min(0, minutes), 'minute');
  if (Math.abs(minutes) < 24 * 60) return relative.format(Math.round(minutes / 60), 'hour');
  if (Math.abs(minutes) < 7 * 24 * 60) return relative.format(Math.round(minutes / (24 * 60)), 'day');
  return short.format(date);
}

export interface DatedRow {
  row: Row;
  date: Date | null;
}

/** Événements à venir ou en cours, dans l'ordre. Le serveur, en UTC, envoie aussi ceux de la veille. */
export function upcoming(rows: Row[]): DatedRow[] {
  const now = Date.now();
  return rows
    .map((row) => ({ row, date: parseDate(row.at, row.tz) }))
    .filter(({ row, date }) => {
      if (!date) return true;
      const end = parseDate(row.until, row.tz)?.getTime();
      if (row.all_day) return end ? end > now : daysUntil(date) >= 0;
      return (end ?? date.getTime() + 60 * 60_000) > now;
    })
    .sort((a, b) => (a.date?.getTime() ?? 0) - (b.date?.getTime() ?? 0));
}

/** Articles, du plus récent au plus ancien ; ceux sans date à la fin. */
export function newest(rows: Row[]): DatedRow[] {
  return rows
    .map((row) => ({ row, date: parseDate(row.at) }))
    .sort((a, b) => (b.date?.getTime() ?? 0) - (a.date?.getTime() ?? 0));
}
