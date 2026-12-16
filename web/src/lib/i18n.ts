import { ApiError } from './api';

const fr = {
  loading: 'Chargement…',
  retry: 'Réessayer',
  unreachable: 'Horizon ne répond pas. Vérifiez que le conteneur tourne, puis réessayez.',
  username: 'Identifiant',
  displayName: 'Nom affiché',
  optional: 'facultatif',
  password: 'Mot de passe',
  passwordConfirm: 'Confirmez le mot de passe',
  showPassword: 'Afficher le mot de passe',
  hidePassword: 'Masquer le mot de passe',
  passwordHint: '8 caractères minimum.',
  passwordMismatch: 'Les deux mots de passe ne correspondent pas.',
  setupTitle: 'Bienvenue sur Horizon',
  setupLead:
    'Créez le compte administrateur. Vous pourrez ensuite ajouter vos applications, inviter d’autres utilisateurs et tout régler depuis cette interface.',
  setupSubmit: 'Créer le compte et commencer',
  displayNameHint: 'Utilisé pour vous saluer. Par défaut : votre identifiant.',
  loginTitle: 'Connexion',
  loginLead: 'Connectez-vous pour accéder à votre tableau de bord.',
  loginSubmit: 'Se connecter',
  logout: 'Se déconnecter',
  account: 'Compte',
  admin: 'Administrateur',
  morning: 'Bonjour',
  afternoon: 'Bon après-midi',
  evening: 'Bonsoir',
  emptyTitle: 'Votre tableau est prêt',
  emptyLead: 'Les applications et les raccourcis que vous ajouterez apparaîtront ici.',
  errors: {
    network: 'Serveur injoignable. Vérifiez votre connexion.',
    invalid_credentials: 'Identifiant ou mot de passe incorrect.',
    already_setup: 'Horizon est déjà configuré : connectez-vous.',
    username_required: 'Choisissez un identifiant.',
    username_invalid: 'L’identifiant ne doit pas contenir d’espace.',
    username_too_long: 'L’identifiant est trop long (64 caractères au plus).',
    display_name_invalid: 'Le nom affiché est trop long ou contient un caractère spécial.',
    password_too_short: 'Le mot de passe doit faire au moins 8 caractères.',
    password_too_long: 'Le mot de passe est trop long.',
    internal: 'Erreur interne du serveur. Consultez le journal du conteneur.',
  } as Record<string, string>,
};

type Messages = typeof fr;

const en: Messages = {
  loading: 'Loading…',
  retry: 'Try again',
  unreachable: 'Horizon is not responding. Check that the container is running, then try again.',
  username: 'Username',
  displayName: 'Display name',
  optional: 'optional',
  password: 'Password',
  passwordConfirm: 'Confirm password',
  showPassword: 'Show password',
  hidePassword: 'Hide password',
  passwordHint: 'At least 8 characters.',
  passwordMismatch: 'The two passwords do not match.',
  setupTitle: 'Welcome to Horizon',
  setupLead:
    'Create the administrator account. You can then add your apps, invite other users and configure everything from this interface.',
  setupSubmit: 'Create account and get started',
  displayNameHint: 'Used to greet you. Defaults to your username.',
  loginTitle: 'Sign in',
  loginLead: 'Sign in to reach your dashboard.',
  loginSubmit: 'Sign in',
  logout: 'Sign out',
  account: 'Account',
  admin: 'Administrator',
  morning: 'Good morning',
  afternoon: 'Good afternoon',
  evening: 'Good evening',
  emptyTitle: 'Your dashboard is ready',
  emptyLead: 'The apps and shortcuts you add will show up here.',
  errors: {
    network: 'Server unreachable. Check your connection.',
    invalid_credentials: 'Incorrect username or password.',
    already_setup: 'Horizon is already set up: please sign in.',
    username_required: 'Choose a username.',
    username_invalid: 'The username must not contain spaces.',
    username_too_long: 'The username is too long (64 characters max).',
    display_name_invalid: 'The display name is too long or contains a special character.',
    password_too_short: 'The password must be at least 8 characters long.',
    password_too_long: 'The password is too long.',
    internal: 'Internal server error. Check the container log.',
  },
};

export const locale: 'fr' | 'en' = navigator.language.toLowerCase().startsWith('fr') ? 'fr' : 'en';
export const t: Messages = locale === 'fr' ? fr : en;
document.documentElement.lang = locale;

export function errorText(error: unknown): string {
  if (error instanceof ApiError) return t.errors[error.code] ?? error.message;
  return t.errors.internal;
}

export function greeting(date: Date): string {
  const h = date.getHours();
  if (h >= 5 && h < 12) return t.morning;
  if (h >= 12 && h < 18) return t.afternoon;
  return t.evening;
}
