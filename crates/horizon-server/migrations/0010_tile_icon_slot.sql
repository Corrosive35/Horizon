-- Tuile réduite à son icône : quart de sa case qu'elle occupe ; NULL : tuile normale.
ALTER TABLE tiles ADD COLUMN icon_slot INTEGER CHECK (icon_slot BETWEEN 0 AND 3);
