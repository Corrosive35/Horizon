-- Largeur en colonnes de la grille ; hauteur en rangées, NULL : ajustée au contenu par l'interface.
ALTER TABLE tiles ADD COLUMN width INTEGER NOT NULL DEFAULT 1 CHECK (width BETWEEN 1 AND 6);
ALTER TABLE tiles ADD COLUMN height INTEGER CHECK (height BETWEEN 1 AND 6);
