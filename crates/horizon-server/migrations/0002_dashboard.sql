CREATE TABLE boards (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    position INTEGER NOT NULL
);

CREATE TABLE sections (
    id INTEGER PRIMARY KEY,
    board_id INTEGER NOT NULL REFERENCES boards (id) ON DELETE CASCADE,
    -- Vide : section sans titre, son en-tête n'est pas affiché.
    name TEXT NOT NULL,
    position INTEGER NOT NULL
);

CREATE INDEX sections_board ON sections (board_id);

CREATE TABLE tiles (
    id INTEGER PRIMARY KEY,
    section_id INTEGER NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    -- Identifiant de la fiche du catalogue (catalog/<id>.toml), si la tuile vient du catalogue.
    app_id TEXT,
    -- `catalog:<nom>` (icône embarquée) ou `upload:<sha256>` (table icons), NULL : initiale du nom.
    icon TEXT,
    new_tab INTEGER NOT NULL DEFAULT 1 CHECK (new_tab IN (0, 1))
);

CREATE INDEX tiles_section ON tiles (section_id);

CREATE TABLE icons (
    id TEXT PRIMARY KEY,
    content_type TEXT NOT NULL,
    data BLOB NOT NULL
) WITHOUT ROWID;

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

INSERT INTO boards (name, position) VALUES ('Accueil', 0);
