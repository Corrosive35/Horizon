import type { Language } from './languages';

export type TemperatureUnit = 'auto' | 'celsius' | 'fahrenheit';

export interface Prefs {
  theme: 'auto' | 'light' | 'dark';
  language: 'auto' | Language;
  home_board: number | null;
  weather: Place | null;
  temperature: TemperatureUnit;
  /** Moteur de recherche proposé quand aucune tuile ne correspond. */
  search: SearchEngine | null;
}

export type SearchEngine = 'duckduckgo' | 'google' | 'bing' | 'qwant' | 'startpage' | 'brave' | 'ecosia';

export interface User {
  id: number;
  username: string;
  display_name: string;
  is_admin: boolean;
  /** Faux pour un compte qui ne se connecte que par le fournisseur OpenID. */
  has_password: boolean;
  prefs: Prefs;
}

export interface Session {
  version: string;
  needs_setup: boolean;
  guest_access: boolean;
  brand: Brand;
  /** Nom du fournisseur OpenID, quand la connexion par ce service est activée. */
  sso: string | null;
  user: User | null;
}

export interface Brand {
  name: string | null;
  /** Identifiant de l'image (`api/brand/<id>`). */
  logo: string | null;
}

export type Visibility = 'everyone' | 'public' | 'groups';

export interface Access {
  visibility: Visibility;
  groups: number[];
}

export interface GroupRef {
  id: number;
  name: string;
  /** Groupe personnel d'un compte. */
  personal?: boolean;
  /** Groupe des administrateurs, tenu à jour par le serveur. */
  admins?: boolean;
}

export interface Tile {
  id: number;
  name: string;
  url: string;
  description: string;
  app_id: string | null;
  icon: string | null;
  new_tab: boolean;
  status: boolean;
  /** Colonnes occupées ; hauteur en rangées, `null` : ajustée au contenu. */
  width: number;
  height: number | null;
  /** Case dans la grille de la section, `null` : placée à la suite. */
  x: number | null;
  y: number | null;
  /** Tuile réduite à son icône : quart de sa case (0 à 3) ; `null` : tuile normale. */
  icon_slot: number | null;
  probe_url?: string | null;
  access?: Access;
  integration?: IntegrationView;
}

export interface LayoutSection {
  id: number;
  tiles: Pick<Tile, 'id' | 'x' | 'y' | 'width' | 'height' | 'icon_slot'>[];
}

export interface IntegrationView {
  fields: Record<string, string>;
  widgets: string[];
  actions: string[];
  favorites: string[];
  self_signed: boolean;
  pinned: boolean;
  /** Connexion importée sans sa clé : elle est à saisir dans la tuile. */
  missing_secret: boolean;
}

export interface Section {
  id: number;
  name: string;
  tiles: Tile[];
  /** Celui qui regarde peut la renommer, la supprimer, y ajouter et modifier des tuiles. */
  editable: boolean;
  access?: Access;
}

export interface Board {
  id: number;
  name: string;
  columns?: number;
  sections: Section[];
  access?: Access;
}

export type Background = 'horizon' | 'dawn' | 'ocean' | 'forest' | 'plain' | 'image';
export type TileSize = 'small' | 'medium' | 'large';

export interface Appearance {
  background: Background;
  accent: string | null;
  tile_size: TileSize;
  show_clock: boolean;
  show_greeting: boolean;
  show_resources: boolean;
  /** Nom affiché à la place d'« Horizon ». */
  name: string | null;
  /** Images envoyées (`upload:<id>`). */
  logo: string | null;
  wallpaper: string | null;
  /** Voile posé sur l'image de fond, de 0 à 90 %. */
  veil: number;
}

export interface Place {
  name: string;
  latitude: number;
  longitude: number;
}

export interface DashboardData {
  boards: Board[];
  appearance: Appearance;
  groups?: GroupRef[];
}

export interface UserRow {
  id: number;
  username: string;
  display_name: string;
  is_admin: boolean;
  disabled: boolean;
  has_password: boolean;
  two_factor: boolean;
  passkeys: number;
  /** Associé à une identité du fournisseur OpenID. */
  sso: boolean;
  last_login_ms: number | null;
  link_expires_ms: number | null;
  groups: number[];
}

export interface UsersData {
  users: UserRow[];
  groups: (GroupRef & { members: number; owner_id: number | null })[];
  guest_access: boolean;
  link?: { user_id: number; kind: 'invite' | 'reset'; token: string; expires_ms: number };
}

/** Mot de passe correct, double authentification active : le code se demande avec ce jeton. */
export interface SecondFactor {
  second_factor: { token: string };
}

export type LoginResult = Session | SecondFactor;

export interface SecurityData {
  sso_linked: boolean;
  totp: boolean;
  recovery_codes: number;
  passkeys: { id: number; name: string; created_ms: number; last_used_ms: number | null }[];
}

export interface SsoSettings {
  enabled: boolean;
  name: string;
  issuer: string;
  client_id: string;
  create_accounts: boolean;
  /** Vide : aucun. */
  admin_group: string;
  sync_groups: boolean;
}

export interface TotpSetup {
  secret: string;
  uri: string;
  qr_svg: string;
}

export interface RecoveryCodes {
  recovery_codes: string[];
  security: SecurityData;
}

/** Options WebAuthn du serveur ; les valeurs binaires sont en base64url. */
export interface PasskeyCreation extends Omit<PublicKeyCredentialCreationOptions, 'challenge' | 'user' | 'excludeCredentials'> {
  challenge: string;
  user: { id: string; name: string; displayName: string };
  excludeCredentials: { type: 'public-key'; id: string }[];
}

export interface PasskeyRequest extends Omit<PublicKeyCredentialRequestOptions, 'challenge'> {
  challenge: string;
}

export interface PasskeyRegistration {
  id: string;
  client_data: string;
  attestation: string;
}

export interface PasskeyAssertion {
  id: string;
  client_data: string;
  authenticator_data: string;
  signature: string;
  user_handle: string | null;
}

export interface InviteInfo {
  kind: 'invite' | 'reset';
  username: string;
  display_name: string;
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
  /** `url` : service en ligne, proposé à son adresse publique. */
  access: { scheme: string; port: number; path: string; self_signed: boolean; hint: Localized | null; url?: string };
  api?: CatalogApi;
  widgets: { id: string; name: Localized }[];
  actions: ActionDef[];
  lists: { id: string; name: Localized }[];
}

export interface ActionDef {
  id: string;
  name: Localized;
  risk: 'low' | 'medium' | 'high';
  kind: 'toggle' | 'command' | 'item';
  list?: string;
}

export type ItemState = 'running' | 'stopped' | 'paused' | 'ok' | 'error' | 'busy';

export interface ItemOp {
  action: string;
  op: string;
  confirm: boolean;
}

export interface Item {
  id: string;
  name: string;
  state: ItemState;
  detail?: string;
  /** Nouvelle image disponible (conteneur). */
  update?: boolean;
  /** Durée approchée depuis le démarrage (conteneur). */
  uptime_s?: number;
  temp_c?: number;
  ops?: ItemOp[];
}

export interface ToggleState {
  action: string;
  on: boolean;
  until_ms?: number;
  /** Suspension avec durée (Pi-hole) ; sinon un simple interrupteur. */
  timed?: boolean;
}

export interface ListData {
  items: Item[];
  favorites: string[];
}

export interface ActionResult {
  toggle?: ToggleState;
  list?: ListData;
}

export interface ActionBody {
  op?: string;
  target?: string;
  on?: boolean;
  duration_s?: number | null;
}

export interface LogEntry {
  at_ms: number;
  user: string | null;
  action: string;
  op: string;
  target: string | null;
  error: string | null;
}

export interface CatalogSite {
  id: string;
  name: string;
  category: string;
  url: string;
  icon: string | null;
  keywords: string[];
  description: Localized;
}

export interface CatalogData {
  apps: CatalogApp[];
  sites: CatalogSite[];
}

export interface CatalogApi {
  generated_token: boolean;
  min_version: string | null;
  key_help: Localized;
  least_privilege: Localized;
  fields: CatalogField[];
}

export interface CatalogField {
  id: string;
  label: Localized;
  secret: boolean;
  optional: boolean;
  placeholder?: string;
  input?: 'multiline';
  hint?: Localized;
}

export interface IntegrationInput {
  fields: Record<string, string>;
  widgets: string[];
  actions: string[];
  self_signed: boolean;
  /** Clés facultatives à effacer. */
  forget?: string[];
}

export interface TileInput {
  section_id: number;
  name: string;
  url: string;
  description: string;
  app_id: string | null;
  icon: string | null;
  new_tab: boolean;
  visibility: Visibility;
  groups: number[];
  status: boolean;
  probe_url: string | null;
  integration: IntegrationInput | null;
}

export type Unit = 'count' | 'percent' | 'bytes' | 'bytes_per_second' | 'celsius' | 'text';

export interface Stat {
  label: string | Localized;
  value: number | string | Localized;
  unit: Unit;
  tone?: 'good' | 'warn' | 'bad';
}

export interface Problem {
  error: string;
  http?: number;
}

export interface TileStatus {
  state: 'up' | 'down' | 'maintenance';
  ms?: number;
  code?: number;
  error?: string;
}

/** Ligne d'une liste : lecture en cours, article, événement… */
export interface Row {
  title: string;
  detail?: string;
  kind?: string;
  progress?: number;
  url?: string;
  at?: string;
  all_day?: boolean;
  poster?: string;
}

export interface WidgetLive {
  id: string;
  stats?: Stat[];
  rows?: Row[];
  error?: Problem;
}

export interface TileLive {
  status?: TileStatus;
  widgets?: WidgetLive[];
  toggles?: ToggleState[];
  favorites?: { list: string; item: Item }[];
}

export interface Usage {
  used: number;
  total: number;
}

export interface Weather {
  place: string;
  temperature: number;
  code: number;
  is_day: boolean;
  min: number;
  max: number;
  days: { date: string; code: number; min: number; max: number; rain?: number }[];
  sunrise?: string;
  sunset?: string;
  air?: { aqi?: number; pollens: Record<string, number> };
}

/** Conteneur d'un serveur Unraid qui n'a pas encore de tuile. */
export interface Suggestion {
  name: string;
  image: string;
  app_id: string | null;
  url: string;
}

export interface LogLine {
  at: string;
  text: string;
}

export interface LiveData {
  tiles: Record<string, TileLive>;
  resources?: { cpu?: number; memory?: Usage; disk?: Usage; uptime_s?: number };
  weather?: Weather;
  /** Délai avant le prochain appel utile : plus court quand un widget rapide (débits…) est affiché. */
  next_ms: number;
}

export class ApiError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
    /** Emplacement de l'erreur dans un fichier importé. */
    readonly at?: string,
  ) {
    super(message);
  }
}

export type ImportMode = 'replace' | 'merge';

export interface ImportSummary {
  boards: number;
  sections: number;
  tiles: number;
  icons: number;
  new_groups: string[];
  keys_needed: number;
  current_boards: number;
}

export interface BackupsData {
  backups: { name: string; size: number; modified_ms: number; before_upgrade: boolean }[];
  daily_kept: number;
}

type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

// Chemins relatifs : résolus contre <base>, donc valables sous n'importe quel sous-chemin.
async function request<T>(
  method: Method,
  path: string,
  body?: unknown,
  raw?: { type: string; data: Blob | string },
): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      credentials: 'same-origin',
      headers: raw
        ? { 'Content-Type': raw.type }
        : body === undefined
          ? undefined
          : { 'Content-Type': 'application/json' },
      body: raw ? raw.data : body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError('network', 'Serveur injoignable.', 0);
  }
  if (response.status === 204) return undefined as T;
  const data = await response.json().catch(() => null);
  if (!response.ok) {
    throw new ApiError(
      data?.error ?? 'http_' + response.status,
      data?.message ?? response.statusText,
      response.status,
      data?.at,
    );
  }
  return data as T;
}

function upload(path: string, file: Blob): Promise<{ icon: string }> {
  const type = file.type.startsWith('image/') ? file.type : 'image/png';
  return request('POST', path, undefined, { type, data: file });
}

export const api = {
  session: () => request<Session>('GET', 'api/session'),
  setup: (body: { username: string; display_name?: string; password: string }) =>
    request<Session>('POST', 'api/setup', body),
  login: (body: { username: string; password: string }) => request<LoginResult>('POST', 'api/login', body),
  loginCode: (token: string, code: string) => request<Session>('POST', 'api/login/code', { token, code }),
  passkeyLoginOptions: () => request<PasskeyRequest>('POST', 'api/passkeys/login/options', {}),
  passkeyLogin: (assertion: PasskeyAssertion) => request<Session>('POST', 'api/passkeys/login', assertion),
  security: () => request<SecurityData>('GET', 'api/me/security'),
  passkeyOptions: (password: string) => request<PasskeyCreation>('POST', 'api/me/passkeys/options', { password }),
  addPasskey: (body: PasskeyRegistration & { name: string }) => request<SecurityData>('POST', 'api/me/passkeys', body),
  removePasskey: (id: number, password: string) =>
    request<SecurityData>('DELETE', `api/me/passkeys/${id}`, { password }),
  totpSetup: (password: string) => request<TotpSetup>('POST', 'api/me/totp/setup', { password }),
  totpEnable: (code: string) => request<RecoveryCodes>('POST', 'api/me/totp', { code }),
  totpDisable: (password: string) => request<SecurityData>('DELETE', 'api/me/totp', { password }),
  renewRecoveryCodes: (password: string) => request<RecoveryCodes>('POST', 'api/me/recovery-codes', { password }),
  sso: () => request<SsoSettings & { has_secret: boolean }>('GET', 'api/oidc'),
  /** `client_secret` absent : celui qui est enregistré est gardé. */
  saveSso: (body: SsoSettings & { client_secret?: string }) =>
    request<SsoSettings & { has_secret: boolean }>('PUT', 'api/oidc', body),
  /** Adresse du fournisseur où envoyer la personne ; elle revient sur Horizon une fois identifiée. */
  ssoStart: (invite?: string) => request<{ url: string }>('POST', 'api/oidc/start', { invite }),
  ssoLink: (password: string) => request<{ url: string }>('POST', 'api/me/oidc', { password }),
  ssoUnlink: (password: string) => request<SecurityData>('DELETE', 'api/me/oidc', { password }),
  logout: () => request<void>('POST', 'api/logout', {}),

  dashboard: () => request<DashboardData>('GET', 'api/dashboard'),
  catalog: () => request<CatalogData>('GET', 'api/catalog'),
  createBoard: (name: string) => request<DashboardData>('POST', 'api/boards', { name }),
  renameBoard: (id: number, name: string) => request<DashboardData>('PATCH', `api/boards/${id}`, { name }),
  deleteBoard: (id: number) => request<DashboardData>('DELETE', `api/boards/${id}`),
  setLayout: (boardId: number, sections: LayoutSection[], columns: number) =>
    request<DashboardData>('PUT', `api/boards/${boardId}/layout`, { sections, columns }),
  createSection: (boardId: number, name: string) =>
    request<DashboardData>('POST', 'api/sections', { board_id: boardId, name }),
  renameSection: (id: number, name: string) => request<DashboardData>('PATCH', `api/sections/${id}`, { name }),
  deleteSection: (id: number) => request<DashboardData>('DELETE', `api/sections/${id}`),
  createTile: (input: TileInput) => request<DashboardData>('POST', 'api/tiles', input),
  updateTile: (id: number, input: TileInput) => request<DashboardData>('PATCH', `api/tiles/${id}`, input),
  deleteTile: (id: number) => request<DashboardData>('DELETE', `api/tiles/${id}`),
  setAppearance: (appearance: Appearance) => request<DashboardData>('PUT', 'api/appearance', appearance),
  uploadIcon: (file: Blob) => upload('api/icons', file),
  uploadWallpaper: (file: Blob) => upload('api/wallpapers', file),
  importConfig: (yaml: string, mode: ImportMode, dryRun: boolean) =>
    request<{ summary: ImportSummary; dashboard?: DashboardData }>(
      'POST',
      `api/config?mode=${mode}${dryRun ? '&dry_run=true' : ''}`,
      undefined,
      { type: 'application/yaml', data: yaml },
    ),
  backups: () => request<BackupsData>('GET', 'api/backups'),
  favicon: (url: string) => request<{ name: string | null; icon: string | null }>('POST', 'api/favicon', { url }),
  live: () => request<LiveData>('GET', 'api/live'),
  list: (tile: number, list: string) => request<ListData>('GET', `api/tiles/${tile}/lists/${list}`),
  runAction: (tile: number, action: string, body: ActionBody) =>
    request<ActionResult>('POST', `api/tiles/${tile}/actions/${action}`, body),
  itemLogs: (tile: number, list: string, item: string) =>
    request<LogLine[]>('GET', `api/tiles/${tile}/lists/${list}/${encodeURIComponent(item)}/logs`),
  suggestions: (tile: number) => request<Suggestion[]>('GET', `api/tiles/${tile}/suggestions`),
  actionLog: (tile: number) => request<LogEntry[]>('GET', `api/tiles/${tile}/actions`),
  setFavorites: (tile: number, favorites: string[]) =>
    request<{ favorites: string[] }>('PUT', `api/tiles/${tile}/favorites`, { favorites }),
  places: (q: string, lang: string) =>
    request<(Place & { detail: string })[]>(
      'GET',
      `api/weather/places?q=${encodeURIComponent(q)}&lang=${encodeURIComponent(lang)}`,
    ),
  setVisibility: (kind: 'board' | 'section' | 'tile', id: number, access: Access) =>
    request<DashboardData>('PUT', `api/visibility/${kind}/${id}`, access),

  users: () => request<UsersData>('GET', 'api/users'),
  createUser: (body: { username: string; display_name: string; is_admin: boolean; groups: number[] }) =>
    request<UsersData>('POST', 'api/users', body),
  updateUser: (id: number, body: { display_name: string; is_admin: boolean; disabled: boolean; groups: number[] }) =>
    request<UsersData>('PATCH', `api/users/${id}`, body),
  deleteUser: (id: number) => request<UsersData>('DELETE', `api/users/${id}`),
  userLink: (id: number) => request<UsersData>('POST', `api/users/${id}/link`, {}),
  resetSecurity: (id: number) => request<UsersData>('DELETE', `api/users/${id}/security`),
  createGroup: (name: string) => request<UsersData>('POST', 'api/groups', { name }),
  renameGroup: (id: number, name: string) => request<UsersData>('PATCH', `api/groups/${id}`, { name }),
  deleteGroup: (id: number) => request<UsersData>('DELETE', `api/groups/${id}`),
  setGuestAccess: (enabled: boolean) => request<UsersData>('PUT', 'api/guest-access', { enabled }),

  invite: (token: string) => request<InviteInfo>('GET', `api/invites/${token}`),
  acceptInvite: (token: string, password: string) =>
    request<LoginResult>('POST', `api/invites/${token}`, { password }),
  updateMe: (body: { display_name: string; prefs: Prefs }) => request<Session>('PATCH', 'api/me', body),
  changePassword: (current: string, next: string) =>
    request<void>('POST', 'api/me/password', { current, new: next }),
};

export function ssoCallbackUrl(): string {
  return new URL('api/oidc/callback', document.baseURI).href;
}

export function inviteUrl(token: string): string {
  return new URL(`#invite=${token}`, document.baseURI).href;
}

/** `dark` : le serveur sert la variante claire des logos sombres (GitHub, Notion…) quand elle existe. */
export function iconUrl(icon: string | null, dark = false): string | null {
  if (!icon) return null;
  if (icon.startsWith('catalog:')) return `api/icons/catalog/${icon.slice(8)}.svg${dark ? '?theme=dark' : ''}`;
  if (icon.startsWith('upload:')) return `api/icons/${icon.slice(7)}`;
  return null;
}
