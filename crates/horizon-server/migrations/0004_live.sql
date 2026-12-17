-- Sonde de statut : activée d'office pour les apps du catalogue, au choix pour les liens personnalisés.
ALTER TABLE tiles ADD COLUMN status_check INTEGER NOT NULL DEFAULT 0 CHECK (status_check IN (0, 1));
-- Adresse par laquelle le serveur joint l'app (réseau Docker, IP locale), si elle diffère de celle des visiteurs.
ALTER TABLE tiles ADD COLUMN probe_url TEXT;
UPDATE tiles SET status_check = 1 WHERE app_id IS NOT NULL;

CREATE TABLE integrations (
    tile_id INTEGER PRIMARY KEY REFERENCES tiles (id) ON DELETE CASCADE,
    -- Champs non secrets (JSON) : identifiant, entités à afficher…
    fields TEXT NOT NULL DEFAULT '{}',
    -- Champs secrets (JSON) chiffrés avec la clé de /data/secret.key.
    secret BLOB NOT NULL,
    widgets TEXT NOT NULL DEFAULT '[]',
    self_signed INTEGER NOT NULL DEFAULT 0 CHECK (self_signed IN (0, 1)),
    -- Empreinte SHA-256 (hexadécimal) du certificat auto-signé accepté au premier contact.
    tls_pin TEXT,
    updated_ms INTEGER NOT NULL
);
