export interface User {
  id: number;
  username: string;
  display_name: string;
  is_admin: boolean;
}

export interface Session {
  version: string;
  needs_setup: boolean;
  user: User | null;
}

export interface Tile {
  id: number;
  name: string;
  url: string;
  description: string;
  app_id: string | null;
  icon: string | null;
  new_tab: boolean;
}

export interface Section {
  id: number;
  name: string;
  tiles: Tile[];
}

export interface Board {
  id: number;
  name: string;
  sections: Section[];
}

export type Background = 'horizon' | 'dawn' | 'ocean' | 'forest' | 'plain';
export type TileSize = 'small' | 'medium' | 'large';

export interface Appearance {
  background: Background;
  accent: string | null;
  tile_size: TileSize;
  show_clock: boolean;
  show_greeting: boolean;
}

export interface DashboardData {
  boards: Board[];
  appearance: Appearance;
}

export interface Localized {
  fr: string;
  en: string;
}

export interface CatalogApp {
  id: string;
  name: string;
  category: string;
  icon: string;
  keywords: string[];
  description: Localized;
  access: { scheme: string; port: number; path: string; hint: Localized | null };
}

export interface TileInput {
  section_id: number;
  name: string;
  url: string;
  description: string;
  app_id: string | null;
  icon: string | null;
  new_tab: boolean;
}

export class ApiError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

// Chemins relatifs : résolus contre <base>, donc valables sous n'importe quel sous-chemin.
async function request<T>(method: Method, path: string, body?: unknown, file?: File): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      credentials: 'same-origin',
      headers: file
        ? { 'Content-Type': file.type.startsWith('image/') ? file.type : 'image/png' }
        : body === undefined
          ? undefined
          : { 'Content-Type': 'application/json' },
      body: file ?? (body === undefined ? undefined : JSON.stringify(body)),
    });
  } catch {
    throw new ApiError('network', 'Serveur injoignable.', 0);
  }
  if (response.status === 204) return undefined as T;
  const data = await response.json().catch(() => null);
  if (!response.ok) {
    throw new ApiError(data?.error ?? 'http_' + response.status, data?.message ?? response.statusText, response.status);
  }
  return data as T;
}

export const api = {
  session: () => request<Session>('GET', 'api/session'),
  setup: (body: { username: string; display_name?: string; password: string }) =>
    request<Session>('POST', 'api/setup', body),
  login: (body: { username: string; password: string }) => request<Session>('POST', 'api/login', body),
  logout: () => request<void>('POST', 'api/logout', {}),

  dashboard: () => request<DashboardData>('GET', 'api/dashboard'),
  catalog: () => request<CatalogApp[]>('GET', 'api/catalog'),
  createBoard: (name: string) => request<DashboardData>('POST', 'api/boards', { name }),
  renameBoard: (id: number, name: string) => request<DashboardData>('PATCH', `api/boards/${id}`, { name }),
  deleteBoard: (id: number) => request<DashboardData>('DELETE', `api/boards/${id}`),
  setLayout: (boardId: number, sections: { id: number; tiles: number[] }[]) =>
    request<DashboardData>('PUT', `api/boards/${boardId}/layout`, { sections }),
  createSection: (boardId: number, name: string) =>
    request<DashboardData>('POST', 'api/sections', { board_id: boardId, name }),
  renameSection: (id: number, name: string) => request<DashboardData>('PATCH', `api/sections/${id}`, { name }),
  deleteSection: (id: number) => request<DashboardData>('DELETE', `api/sections/${id}`),
  createTile: (input: TileInput) => request<DashboardData>('POST', 'api/tiles', input),
  updateTile: (id: number, input: TileInput) => request<DashboardData>('PATCH', `api/tiles/${id}`, input),
  deleteTile: (id: number) => request<DashboardData>('DELETE', `api/tiles/${id}`),
  setAppearance: (appearance: Appearance) => request<DashboardData>('PUT', 'api/appearance', appearance),
  uploadIcon: (file: File) => request<{ icon: string }>('POST', 'api/icons', undefined, file),
  favicon: (url: string) => request<{ name: string | null; icon: string | null }>('POST', 'api/favicon', { url }),
};

export function iconUrl(icon: string | null): string | null {
  if (!icon) return null;
  if (icon.startsWith('catalog:')) return `api/icons/catalog/${icon.slice(8)}.svg`;
  if (icon.startsWith('upload:')) return `api/icons/${icon.slice(7)}`;
  return null;
}
