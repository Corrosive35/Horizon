ALTER TABLE users ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0 CHECK (disabled IN (0, 1));
ALTER TABLE users ADD COLUMN last_login_ms INTEGER;
ALTER TABLE users ADD COLUMN prefs TEXT NOT NULL DEFAULT '{}';

CREATE TABLE user_groups (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

CREATE TABLE group_members (
    group_id INTEGER NOT NULL REFERENCES user_groups (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, user_id)
) WITHOUT ROWID;

CREATE INDEX group_members_user ON group_members (user_id);

-- everyone : tous les comptes ; public : aussi les visiteurs sans compte ; groups : administrateurs et groupes listés.
ALTER TABLE boards ADD COLUMN visibility TEXT NOT NULL DEFAULT 'everyone'
    CHECK (visibility IN ('everyone', 'public', 'groups'));
ALTER TABLE sections ADD COLUMN visibility TEXT NOT NULL DEFAULT 'everyone'
    CHECK (visibility IN ('everyone', 'public', 'groups'));
ALTER TABLE tiles ADD COLUMN visibility TEXT NOT NULL DEFAULT 'everyone'
    CHECK (visibility IN ('everyone', 'public', 'groups'));

CREATE TABLE board_groups (
    board_id INTEGER NOT NULL REFERENCES boards (id) ON DELETE CASCADE,
    group_id INTEGER NOT NULL REFERENCES user_groups (id) ON DELETE CASCADE,
    PRIMARY KEY (board_id, group_id)
) WITHOUT ROWID;

CREATE TABLE section_groups (
    section_id INTEGER NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    group_id INTEGER NOT NULL REFERENCES user_groups (id) ON DELETE CASCADE,
    PRIMARY KEY (section_id, group_id)
) WITHOUT ROWID;

CREATE TABLE tile_groups (
    tile_id INTEGER NOT NULL REFERENCES tiles (id) ON DELETE CASCADE,
    group_id INTEGER NOT NULL REFERENCES user_groups (id) ON DELETE CASCADE,
    PRIMARY KEY (tile_id, group_id)
) WITHOUT ROWID;

-- Liens d'invitation et de réinitialisation : seul le SHA-256 du jeton est stocké, un lien par utilisateur.
CREATE TABLE password_links (
    token_hash BLOB PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('invite', 'reset')),
    expires_ms INTEGER NOT NULL
) WITHOUT ROWID;

CREATE INDEX password_links_user ON password_links (user_id);
