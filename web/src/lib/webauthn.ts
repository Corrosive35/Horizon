import type { PasskeyAssertion, PasskeyCreation, PasskeyRegistration, PasskeyRequest } from './api';
import { errorText, t } from './i18n';

const toBytes = (text: string) =>
  Uint8Array.from(atob(text.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));

const toText = (buffer: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(buffer)))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');

export type PasskeyBlock = 'insecure' | 'address' | 'browser';

/** Raison pour laquelle ce navigateur ne peut pas utiliser de passkey ici, `null` s'il le peut. */
export function passkeyBlock(): PasskeyBlock | null {
  if (!window.isSecureContext) return 'insecure';
  const host = location.hostname;
  if (/^[\d.]+$/.test(host) || host.includes(':') || host.startsWith('[')) return 'address';
  if (!('PublicKeyCredential' in window) || !navigator.credentials) return 'browser';
  return null;
}

export function passkeyError(error: unknown): string {
  if (error instanceof DOMException) {
    if (error.name === 'NotAllowedError' || error.name === 'AbortError') return t.passkeyCancelled;
    if (error.name === 'InvalidStateError') return t.errors.passkey_exists!;
    if (error.name === 'SecurityError') return t.passkeyBlocked.address;
  }
  return errorText(error);
}

export async function createPasskey(options: PasskeyCreation): Promise<PasskeyRegistration> {
  const credential = (await navigator.credentials.create({
    publicKey: {
      ...options,
      challenge: toBytes(options.challenge),
      user: { ...options.user, id: toBytes(options.user.id) },
      excludeCredentials: options.excludeCredentials.map((c) => ({ ...c, id: toBytes(c.id) })),
    },
  })) as PublicKeyCredential | null;
  if (!credential) throw new DOMException('', 'NotAllowedError');
  const response = credential.response as AuthenticatorAttestationResponse;
  return {
    id: toText(credential.rawId),
    client_data: toText(response.clientDataJSON),
    attestation: toText(response.attestationObject),
  };
}

export async function getPasskey(options: PasskeyRequest): Promise<PasskeyAssertion> {
  const credential = (await navigator.credentials.get({
    publicKey: { ...options, challenge: toBytes(options.challenge) },
  })) as PublicKeyCredential | null;
  if (!credential) throw new DOMException('', 'NotAllowedError');
  const response = credential.response as AuthenticatorAssertionResponse;
  return {
    id: toText(credential.rawId),
    client_data: toText(response.clientDataJSON),
    authenticator_data: toText(response.authenticatorData),
    signature: toText(response.signature),
    user_handle: response.userHandle ? toText(response.userHandle) : null,
  };
}
