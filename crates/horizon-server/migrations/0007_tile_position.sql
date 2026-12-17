-- Case de la tuile dans la grille de sa section ; NULL : placée à la suite par l'interface.
ALTER TABLE tiles ADD COLUMN x INTEGER CHECK (x BETWEEN 0 AND 99);
ALTER TABLE tiles ADD COLUMN y INTEGER CHECK (y BETWEEN 0 AND 9999);
