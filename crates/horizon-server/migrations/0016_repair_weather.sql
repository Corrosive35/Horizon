-- La migration 13 enregistrait le lieu comme du texte, ce qui rendait illisibles toutes les préférences du compte.
UPDATE users
SET prefs = json_set(prefs, '$.weather', json(json_extract(prefs, '$.weather')))
WHERE json_valid(prefs) AND json_type(prefs, '$.weather') = 'text';
