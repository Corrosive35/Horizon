-- La météo devient une préférence de chaque compte : le lieu choisi pour tous passe à chacun.
UPDATE users
SET prefs = json_set(CASE WHEN json_valid(prefs) THEN prefs ELSE '{}' END, '$.weather',
                     (SELECT json(json_extract(value, '$.weather')) FROM settings WHERE key = 'appearance'))
WHERE EXISTS (SELECT 1 FROM settings
              WHERE key = 'appearance' AND json_valid(value) AND json_type(value, '$.weather') = 'object');

UPDATE settings SET value = json_remove(value, '$.weather') WHERE key = 'appearance' AND json_valid(value);
