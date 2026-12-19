-- Groupe des administrateurs : ses membres suivent is_admin. Il sert de visibilité par défaut aux nouvelles tuiles.
ALTER TABLE user_groups ADD COLUMN admins INTEGER NOT NULL DEFAULT 0 CHECK (admins IN (0, 1));
CREATE UNIQUE INDEX user_groups_admins ON user_groups (admins) WHERE admins = 1;

INSERT INTO user_groups (name, admins)
SELECT CASE WHEN EXISTS (SELECT 1 FROM user_groups WHERE name = 'Administrateurs' COLLATE NOCASE)
            THEN 'Administrateurs ' || (SELECT MAX(id) + 1 FROM user_groups)
            ELSE 'Administrateurs' END,
       1;
INSERT OR IGNORE INTO group_members (group_id, user_id)
SELECT g.id, u.id FROM user_groups g, users u WHERE g.admins = 1 AND u.is_admin = 1;
