import type { Brand } from './api';

let current = $state<Brand>({ name: null, logo: null });

/** Nom et logo de cette installation. Le serveur les écrit aussi dans la page, avant que l'interface démarre. */
export const brand = {
  get name(): string {
    return current.name ?? 'Horizon';
  },
  get logo(): string | null {
    return current.logo && `api/brand/${current.logo}`;
  },
  set(next: Brand) {
    const changed = next.name !== current.name || next.logo !== current.logo;
    current = { name: next.name, logo: next.logo };
    if (!changed) return;
    document.title = this.name;
    const icon = document.querySelector<HTMLLinkElement>('link[rel="icon"]');
    if (!icon) return;
    if (this.logo) icon.removeAttribute('type');
    icon.href = this.logo ?? 'favicon.svg';
  },
};
