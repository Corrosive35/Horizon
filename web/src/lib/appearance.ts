import type { Appearance } from './api';

export function applyAppearance(a: Appearance) {
  const root = document.documentElement;
  root.dataset.bg = a.background;
  if (a.accent) {
    root.style.setProperty('--accent', a.accent);
    root.style.setProperty('--accent-text', readableOn(a.accent));
  } else {
    root.style.removeProperty('--accent');
    root.style.removeProperty('--accent-text');
  }
}

function readableOn(hex: string): string {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const luminance = 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  return luminance > 0.5 ? '#1d0f04' : '#ffffff';
}
