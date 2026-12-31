-- Agenda, note, compte à rebours, infos du jour et donnée d'une API ne sont plus proposés.
DELETE FROM tiles WHERE app_id IN ('agenda', 'note', 'countdown', 'day-info', 'json-api');

-- Une tuile RSS a désormais une adresse : le site de son premier flux, sans l'identifiant qu'elle peut contenir.
UPDATE tiles
SET url = COALESCE((SELECT scheme || substr(host, instr(host, '@') + 1) || '/'
                    FROM (SELECT scheme, substr(rest, 1, instr(rest || '/', '/') - 1) AS host
                          FROM (SELECT substr(feed, 1, instr(feed, '://') + 2) AS scheme,
                                       substr(feed, instr(feed, '://') + 3) AS rest
                                FROM (SELECT trim(substr(feeds, 1, instr(feeds || char(10), char(10)) - 1)) AS feed
                                      FROM (SELECT json_extract(fields, '$.feeds') AS feeds
                                            FROM integrations WHERE tile_id = tiles.id))))), url)
WHERE app_id = 'rss' AND url = '';
