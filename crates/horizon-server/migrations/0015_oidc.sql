-- Identité d'un compte chez un fournisseur OpenID : son émetteur et son identifiant stable (`sub`), jamais son adresse
-- électronique ni son nom, que la personne peut changer.
CREATE TABLE oidc_identities (
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_ms INTEGER NOT NULL,
    PRIMARY KEY (issuer, subject)
) WITHOUT ROWID;

CREATE UNIQUE INDEX oidc_identities_user ON oidc_identities (user_id, issuer);

-- Appartenance donnée par le fournisseur OpenID : elle est retirée quand il ne cite plus ce groupe.
ALTER TABLE group_members ADD COLUMN oidc INTEGER NOT NULL DEFAULT 0 CHECK (oidc IN (0, 1));
