import type { Row } from './api';
import { region, t } from './i18n';

const DAY = 86_400_000;

/** Date écrite par la source : un jour seul est celui du calendrier de la personne, pas minuit UTC. */
export function parseDate(value: string | undefined): Date | null {
  if (!value) return null;
  const day = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  const date = day ? new Date(Number(day[1]), Number(day[2]) - 1, Number(day[3])) : new Date(value);
  return Number.isNaN(date.getTime()) ? null : date;
}

/** Nombre de jours entre aujourd'hui et une date, en jours du calendrier. */
function daysUntil(date: Date, now = new Date()): number {
  const day = (x: Date) => Date.UTC(x.getFullYear(), x.getMonth(), x.getDate());
  return Math.round((day(date) - day(now)) / DAY);
}

const time = new Intl.DateTimeFormat(region, { hour: '2-digit', minute: '2-digit' });
const weekday = new Intl.DateTimeFormat(region, { weekday: 'short' });
const short = new Intl.DateTimeFormat(region, { day: 'numeric', month: 'short' });
const relative = new Intl.RelativeTimeFormat(region, { numeric: 'auto', style: 'short' });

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

/** Sorties à venir ou en cours, dans l'ordre. Le serveur, en UTC, peut envoyer aussi celles de la veille. */
export function upcoming(rows: Row[]): DatedRow[] {
  const now = Date.now();
  return rows
    .map((row) => ({ row, date: parseDate(row.at) }))
    .filter(({ row, date }) => {
      if (!date) return true;
      return row.all_day ? daysUntil(date) >= 0 : date.getTime() + 60 * 60_000 > now;
    })
    .sort((a, b) => (a.date?.getTime() ?? 0) - (b.date?.getTime() ?? 0));
}

/** Articles, du plus récent au plus ancien ; ceux sans date à la fin. */
export function newest(rows: Row[]): DatedRow[] {
  return rows
    .map((row) => ({ row, date: parseDate(row.at) }))
    .sort((a, b) => (b.date?.getTime() ?? 0) - (a.date?.getTime() ?? 0));
}
