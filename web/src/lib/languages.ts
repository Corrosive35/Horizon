/** Langues de l'interface. Le serveur en tient la même liste (`LANGUAGES`). */
export const LANGUAGES = {
  fr: 'Français',
  en: 'English',
  de: 'Deutsch',
  es: 'Español',
  it: 'Italiano',
  nl: 'Nederlands',
  pt: 'Português (Brasil)',
} as const;

export type Language = keyof typeof LANGUAGES;

export function isLanguage(value: string | null | undefined): value is Language {
  return !!value && Object.hasOwn(LANGUAGES, value);
}
