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

export class ApiError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

// Chemins relatifs : résolus contre <base>, donc valables sous n'importe quel sous-chemin.
async function request<T>(method: 'GET' | 'POST', path: string, body?: unknown): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      credentials: 'same-origin',
      headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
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
};
