import type { Prefs } from './api';
import { isLanguage, type Language } from './languages';
import { setTemperature } from './units.svelte';

const THEME_KEY = 'horizon-theme';
const LANGUAGE_KEY = 'horizon-language';

// Le stockage local peut être indisponible (navigation privée) : tout passe par ces deux fonctions.
function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string | null) {
  try {
    if (value) localStorage.setItem(key, value);
    else localStorage.removeItem(key);
  } catch {
    // Préférence non mémorisée sur cet appareil : sans conséquence.
  }
}

export function storedLanguage(): Language | null {
  const value = read(LANGUAGE_KEY);
  return isLanguage(value) ? value : null;
}

export function applyTheme(theme: string) {
  if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
  write(THEME_KEY, theme === 'light' || theme === 'dark' ? theme : null);
}

/** Applique les préférences du compte ; renvoie vrai s'il faut recharger la page pour changer de langue. */
export function applyPrefs(prefs: Prefs): boolean {
  applyTheme(prefs.theme);
  setTemperature(prefs.temperature);
  const before = storedLanguage();
  write(LANGUAGE_KEY, prefs.language === 'auto' ? null : prefs.language);
  const after = storedLanguage();
  return after !== before && after === (prefs.language === 'auto' ? null : prefs.language);
}

applyTheme(read(THEME_KEY) ?? 'auto');
