-- Nombre de colonnes de la disposition du tableau ; NULL : celui de l'écran.
ALTER TABLE boards ADD COLUMN columns INTEGER CHECK (columns BETWEEN 1 AND 24);
