-- Secret TOTP chiffré avec secret.key ; NULL : pas de double authentification.
ALTER TABLE users ADD COLUMN totp_secret BLOB;
-- Dernière étape de 30 s acceptée : un code déjà utilisé ne resert pas.
ALTER TABLE users ADD COLUMN totp_last_step INTEGER;
-- Identifiant opaque transmis aux passkeys à la place de l'identifiant du compte.
ALTER TABLE users ADD COLUMN passkey_handle BLOB;

CREATE TABLE recovery_codes (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code_hash BLOB NOT NULL,
    PRIMARY KEY (user_id, code_hash)
) WITHOUT ROWID;

CREATE TABLE passkeys (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    credential_id BLOB NOT NULL UNIQUE,
    -- Clé publique au format COSE, telle que l'authentificateur l'a donnée.
    public_key BLOB NOT NULL,
    rp_id TEXT NOT NULL,
    sign_count INTEGER NOT NULL DEFAULT 0,
    name TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    last_used_ms INTEGER
);

CREATE INDEX passkeys_user ON passkeys (user_id);
