import { ApiError, type ItemState, type LogEntry } from './api';
import { problemText } from './format';
import { errorText, locale, t } from './i18n';

/** Message d'une action refusée : erreur de l'app (clé, réseau…) ou d'Horizon (action désactivée…). */
export function actionError(e: unknown): string {
  if (e instanceof ApiError && t.problems[e.code]) return problemText(e.code);
  return errorText(e);
}

export function opLabel(op: string): string {
  const [name, seconds] = op.split(':');
  const base = t.ops[name!] ?? name!;
  return seconds ? `${base} ${t.durations[Number(seconds)] ?? `${seconds} s`}` : base;
}

export function logLine(entry: LogEntry): string {
  const when = new Date(entry.at_ms).toLocaleString(locale, { dateStyle: 'short', timeStyle: 'short' });
  const what = [opLabel(entry.op), entry.target].filter(Boolean).join(' ');
  return `${when} · ${entry.user ?? '?'} · ${what}`;
}

export const STATE_ORDER: ItemState[] = ['error', 'busy', 'running', 'ok', 'paused', 'stopped'];
