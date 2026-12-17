-- Actions activées par l'administrateur (identifiants des [[actions]] de la fiche).
ALTER TABLE integrations ADD COLUMN actions TEXT NOT NULL DEFAULT '[]';
-- Éléments épinglés sur la tuile, « liste:nom » : le nom survit à la recréation d'un conteneur, pas l'identifiant.
ALTER TABLE integrations ADD COLUMN favorites TEXT NOT NULL DEFAULT '[]';

CREATE TABLE action_log (
    id INTEGER PRIMARY KEY,
    at_ms INTEGER NOT NULL,
    user_id INTEGER REFERENCES users (id) ON DELETE SET NULL,
    tile_id INTEGER NOT NULL REFERENCES tiles (id) ON DELETE CASCADE,
    action TEXT NOT NULL,
    op TEXT NOT NULL,
    target TEXT,
    -- Code d'erreur renvoyé à l'interface ; NULL : action réussie.
    error TEXT
);

CREATE INDEX action_log_tile ON action_log (tile_id, id);
