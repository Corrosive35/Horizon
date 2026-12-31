import { iconUrl, type Appearance } from './api';

/** `preview` : image de fond choisie mais pas encore envoyée. */
export function applyAppearance(a: Appearance, preview?: string) {
  const root = document.documentElement;
  root.dataset.bg = a.background;
  const wallpaper = preview ?? iconUrl(a.wallpaper);
  if (a.background === 'image' && wallpaper) {
    // Absolue : dans une feuille de style, une adresse relative partirait du dossier de la feuille.
    root.style.setProperty('--wallpaper', `url("${new URL(wallpaper, document.baseURI).href}")`);
    root.style.setProperty('--veil', `${a.veil}%`);
  } else clearWallpaper();
  if (a.accent) {
    root.style.setProperty('--accent', a.accent);
    root.style.setProperty('--accent-text', readableOn(a.accent));
  } else {
    root.style.removeProperty('--accent');
    root.style.removeProperty('--accent-text');
  }
}

/** Réservée aux personnes qui ont accès au tableau de bord : elle ne reste pas derrière la page de connexion. */
export function clearWallpaper() {
  const root = document.documentElement;
  if (root.dataset.bg === 'image') delete root.dataset.bg;
  root.style.removeProperty('--wallpaper');
  root.style.removeProperty('--veil');
}

function readableOn(hex: string): string {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const luminance = 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  return luminance > 0.5 ? '#1d0f04' : '#ffffff';
}
