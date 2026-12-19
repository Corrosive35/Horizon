-- Groupe personnel : créé avec le compte, supprimé avec lui. Ce que l'utilisateur ajoute n'est visible que de ce groupe.
ALTER TABLE user_groups ADD COLUMN owner_id INTEGER REFERENCES users (id) ON DELETE CASCADE;
CREATE UNIQUE INDEX user_groups_owner ON user_groups (owner_id) WHERE owner_id IS NOT NULL;

INSERT OR IGNORE INTO user_groups (name, owner_id)
SELECT CASE WHEN EXISTS (SELECT 1 FROM user_groups g WHERE g.name = u.username) THEN u.username || ' (perso)'
            ELSE u.username END,
       u.id
FROM users u;
INSERT OR IGNORE INTO group_members (group_id, user_id)
SELECT id, owner_id FROM user_groups WHERE owner_id IS NOT NULL;

-- Section d'un utilisateur, que lui seul modifie ; NULL : section partagée, gérée par les administrateurs.
ALTER TABLE sections ADD COLUMN owner_id INTEGER REFERENCES users (id) ON DELETE CASCADE;

-- Disposition d'un utilisateur pour ce qu'il ne possède pas ; sans ligne, celle des administrateurs s'applique.
CREATE TABLE user_board_layout (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    board_id INTEGER NOT NULL REFERENCES boards (id) ON DELETE CASCADE,
    columns INTEGER CHECK (columns BETWEEN 1 AND 24),
    PRIMARY KEY (user_id, board_id)
) WITHOUT ROWID;

CREATE TABLE user_section_layout (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    section_id INTEGER NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY (user_id, section_id)
) WITHOUT ROWID;

CREATE TABLE user_tile_layout (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    tile_id INTEGER NOT NULL REFERENCES tiles (id) ON DELETE CASCADE,
    x INTEGER CHECK (x BETWEEN 0 AND 99),
    y INTEGER CHECK (y BETWEEN 0 AND 9999),
    width INTEGER NOT NULL CHECK (width BETWEEN 1 AND 6),
    height INTEGER CHECK (height BETWEEN 1 AND 6),
    icon_slot INTEGER CHECK (icon_slot BETWEEN 0 AND 3),
    PRIMARY KEY (user_id, tile_id)
) WITHOUT ROWID;
