import { t } from './i18n';

export type Question = { message: string; action: string; resolve: (ok: boolean) => void };

export const confirmation = $state<{ question: Question | null }>({ question: null });

/** Confirmation dans l'interface, à la place de `confirm()` du navigateur. */
export function ask(message: string, action: string = t.delete): Promise<boolean> {
  confirmation.question?.resolve(false);
  return new Promise((resolve) => (confirmation.question = { message, action, resolve }));
}
