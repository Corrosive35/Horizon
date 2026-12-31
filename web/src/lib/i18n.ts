import { ApiError, type Localized } from './api';
import { isLanguage, type Language } from './languages';
import type { Messages } from './locales/fr';
import { storedLanguage } from './prefs';

// Seule la langue choisie est téléchargée.
const loaders: Record<Language, () => Promise<{ default: Messages }>> = {
  fr: () => import('./locales/fr'),
  en: () => import('./locales/en'),
  de: () => import('./locales/de'),
  es: () => import('./locales/es'),
  it: () => import('./locales/it'),
  nl: () => import('./locales/nl'),
  pt: () => import('./locales/pt'),
};

function preferred(): Language {
  return navigator.languages.map((tag) => tag.slice(0, 2).toLowerCase()).find(isLanguage) ?? 'en';
}

export const locale: Language = storedLanguage() ?? preferred();
/** Variante régionale de l'appareil (en-GB, fr-CA, pt-BR) : dates, heures et nombres la suivent. */
export const region = navigator.languages.find((tag) => tag.toLowerCase().startsWith(locale)) ?? locale;
export const t: Messages = (await loaders[locale]()).default;
document.documentElement.lang = locale;

/**
 * Texte écrit en français et en anglais (catalogue, libellés des tuiles). Dans une autre langue : la traduction du
 * libellé si elle existe, sinon l'anglais.
 */
export function localized(value: string | Localized): string {
  if (typeof value === 'string') return value;
  if (locale === 'fr' || locale === 'en') return value[locale];
  // Un nombre décimal déjà mis en forme : ces langues ont toutes la virgule, comme le français.
  if (/^-?\d/.test(value.fr)) return value.fr;
  return t.labels[value.fr] ?? value.en;
}

/** Le groupe des administrateurs porte un nom traduit ; les autres, celui qu'on leur a donné. */
export function groupLabel(group: { name: string; admins?: boolean }): string {
  return group.admins ? t.adminGroup : group.name;
}

export function errorText(error: unknown): string {
  if (!(error instanceof ApiError)) return t.errors.internal!;
  const text = t.errors[error.code] ?? error.message;
  const line = /^(\d+):(\d+)$/.exec(error.at ?? '');
  if (line) return `${text} ${t.atLine(Number(line[1]), Number(line[2]))}`;
  return error.at ? `${text} (${error.at})` : text;
}

export function greeting(date: Date): string {
  const h = date.getHours();
  if (h >= 5 && h < 12) return t.morning;
  if (h >= 12 && h < 18) return t.afternoon;
  return t.evening;
}

// Comparaison sans casse ni accents, pour la recherche.
export function normalize(text: string): string {
  return text.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase();
}
