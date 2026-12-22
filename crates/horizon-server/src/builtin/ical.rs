//! Agendas iCalendar (RFC 5545) : événements d'une période, récurrences comprises. Les heures restent celles du
//! calendrier, avec leur fuseau : le navigateur, qui connaît tous les fuseaux, les convertit.

use std::collections::{HashMap, HashSet};

use crate::widgets::{Row, civil, days_from_civil, ymd};

const TITLE_MAX: usize = 300;
/// Au-delà, une récurrence limitée par COUNT est ignorée : 55 ans d'événements quotidiens.
const COUNT_DAYS_MAX: i64 = 20_000;

#[derive(Debug, Clone, PartialEq)]
struct Stamp {
    /// Jours depuis le 1er janvier 1970.
    day: i64,
    /// Secondes depuis minuit ; absent : toute la journée.
    secs: Option<i64>,
    tz: Option<String>,
}

#[derive(Debug, Default)]
struct Event {
    uid: String,
    title: String,
    location: String,
    start: Option<Stamp>,
    end: Option<Stamp>,
    rule: Option<Rule>,
    /// Occurrences supprimées (EXDATE).
    skipped: HashSet<i64>,
    /// Occurrence d'origine que cet événement remplace (RECURRENCE-ID).
    replaces: Option<i64>,
    cancelled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug)]
struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<i64>,
    until: Option<i64>,
    /// (rang dans le mois, jour de la semaine, lundi = 0) ; rang 0 : tous.
    by_day: Vec<(i64, i64)>,
    by_month_day: Vec<i64>,
    by_month: Vec<i64>,
    by_set_pos: Vec<i64>,
}

/// Événements qui ont lieu entre `from` et `to` inclus (jours depuis 1970), triés.
pub fn parse(text: &str, from: i64, to: i64) -> Option<Vec<Row>> {
    let (name, events) = read(text)?;
    let mut replaced: HashMap<&str, HashSet<i64>> = HashMap::new();
    for e in &events {
        if let Some(day) = e.replaces {
            replaced.entry(e.uid.as_str()).or_default().insert(day);
        }
    }
    let mut found = Vec::new();
    for e in events.iter().filter(|e| !e.cancelled) {
        let Some(start) = &e.start else { continue };
        let length = e.end.as_ref().map_or(0, |end| last_day(end) - start.day).max(0);
        let moved = replaced.get(e.uid.as_str()).filter(|_| e.replaces.is_none());
        let days = match &e.rule {
            Some(rule) => rule.days(start.day, from - length, to),
            None => vec![start.day],
        };
        for day in days {
            let hidden = e.skipped.contains(&day) || moved.is_some_and(|m| m.contains(&day));
            if !hidden && day <= to && day + length >= from {
                found.push(((day, start.secs), row(e, start, day, &name)));
            }
        }
    }
    found.sort_by_key(|(at, _)| *at);
    Some(found.into_iter().map(|(_, row)| row).collect())
}

/// La fin d'un événement est exclue : une journée entière finit le lendemain à minuit.
fn last_day(end: &Stamp) -> i64 {
    if end.secs.unwrap_or(0) == 0 {
        end.day - 1
    } else {
        end.day
    }
}

fn row(e: &Event, start: &Stamp, day: i64, calendar: &str) -> Row {
    let shift = day - start.day;
    let detail = if e.location.is_empty() { calendar } else { &e.location };
    Row {
        detail: detail.to_owned(),
        at: Some(format(start, shift)),
        until: e.end.as_ref().map(|end| format(end, shift)),
        tz: start.tz.clone(),
        all_day: start.secs.is_none(),
        ..Row::new(e.title.chars().take(TITLE_MAX).collect::<String>())
    }
}

fn format(stamp: &Stamp, shift: i64) -> String {
    let day = ymd(stamp.day + shift);
    match stamp.secs {
        Some(s) => format!("{day}T{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
        None => day,
    }
}

fn read(text: &str) -> Option<(String, Vec<Event>)> {
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let head = text.trim_start_matches('\u{feff}').trim_start();
    if !head.starts_with("BEGIN:VCALENDAR") {
        return None;
    }
    let (mut calendar, mut events) = (String::new(), Vec::new());
    let mut current: Option<Event> = None;
    // Une alarme (VALARM) a ses propres propriétés, à ne pas confondre avec celles de l'événement.
    let mut nested = 0;
    for line in text.lines() {
        let Some((name, params, value)) = property(line) else {
            continue;
        };
        match (name.as_str(), value) {
            ("BEGIN", "VEVENT") => current = Some(Event::default()),
            ("END", "VEVENT") => events.extend(current.take()),
            ("BEGIN", _) if current.is_some() => nested += 1,
            ("END", _) if current.is_some() => nested -= 1,
            ("X-WR-CALNAME", _) => calendar = unescape(value),
            _ => {
                if let Some(event) = current.as_mut().filter(|_| nested == 0) {
                    event.set(&name, &params, value);
                }
            }
        }
    }
    Some((calendar, events))
}

/// `NOM;PARAM=valeur:contenu`, le `:` d'un paramètre entre guillemets ne comptant pas.
fn property(line: &str) -> Option<(String, HashMap<String, String>, &str)> {
    let mut quoted = false;
    let colon = line.find(|c: char| {
        quoted ^= c == '"';
        c == ':' && !quoted
    })?;
    let mut parts = line[..colon].split(';');
    let name = parts.next()?.to_ascii_uppercase();
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_owned()))
        .collect();
    Some((name, params, line[colon + 1..].trim_end()))
}

fn unescape(value: &str) -> String {
    let text = value.replace("\\n", " ").replace("\\N", " ");
    let text = text.replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\");
    text.trim().to_owned()
}

fn day_of(date: &str) -> Option<i64> {
    let part = |range: std::ops::Range<usize>| date.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (part(0..4)?, part(4..6)?, part(6..8)?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then(|| days_from_civil(year, month, day))
}

/// `20261224`, `20261224T190000` ou `20261224T180000Z`.
fn stamp(value: &str, params: &HashMap<String, String>) -> Option<Stamp> {
    let day = day_of(value)?;
    let Some(time) = value.get(8..).and_then(|t| t.strip_prefix('T')) else {
        return Some(Stamp {
            day,
            secs: None,
            tz: None,
        });
    };
    let part = |range: std::ops::Range<usize>| time.get(range)?.parse::<i64>().ok();
    let secs = part(0..2)? * 3600 + part(2..4)? * 60 + part(4..6).unwrap_or(0);
    let tz = if time.ends_with('Z') {
        Some("UTC".to_owned())
    } else {
        params.get("TZID").cloned()
    };
    Some(Stamp {
        day,
        secs: Some(secs),
        tz,
    })
}

impl Event {
    fn set(&mut self, name: &str, params: &HashMap<String, String>, value: &str) {
        match name {
            "UID" => value.clone_into(&mut self.uid),
            "SUMMARY" => self.title = unescape(value),
            "LOCATION" => self.location = unescape(value),
            "DTSTART" => self.start = stamp(value, params),
            "DTEND" => self.end = stamp(value, params),
            "RRULE" => self.rule = Rule::parse(value),
            "EXDATE" => self.skipped.extend(value.split(',').filter_map(day_of)),
            "RECURRENCE-ID" => self.replaces = day_of(value),
            "STATUS" => self.cancelled = value == "CANCELLED",
            _ => {}
        }
    }
}

impl Rule {
    fn parse(value: &str) -> Option<Self> {
        let parts: HashMap<&str, &str> = value.split(';').filter_map(|p| p.split_once('=')).collect();
        let numbers = |key: &str| -> Vec<i64> {
            let list = parts.get(key).copied().unwrap_or_default();
            list.split(',').filter_map(|n| n.parse().ok()).collect()
        };
        let one = |key: &str| numbers(key).first().copied();
        Some(Self {
            freq: match *parts.get("FREQ")? {
                "DAILY" => Freq::Daily,
                "WEEKLY" => Freq::Weekly,
                "MONTHLY" => Freq::Monthly,
                "YEARLY" => Freq::Yearly,
                _ => return None,
            },
            interval: one("INTERVAL").unwrap_or(1).max(1),
            count: one("COUNT"),
            until: parts.get("UNTIL").and_then(|u| day_of(u)),
            by_day: parts
                .get("BYDAY")
                .map(|list| list.split(',').filter_map(week_day).collect())
                .unwrap_or_default(),
            by_month_day: numbers("BYMONTHDAY"),
            by_month: numbers("BYMONTH"),
            by_set_pos: numbers("BYSETPOS"),
        })
    }

    /// Jours de la récurrence entre `from` et `to`. Avec COUNT, il faut compter depuis le début.
    fn days(&self, start: i64, from: i64, to: i64) -> Vec<i64> {
        let to = self.until.map_or(to, |u| u.min(to));
        let Some(count) = self.count else {
            return (from.max(start)..=to).filter(|d| self.matches(start, *d)).collect();
        };
        if to - start > COUNT_DAYS_MAX {
            return Vec::new();
        }
        let count = usize::try_from(count).unwrap_or(0);
        let all = (start..=to).filter(|d| self.matches(start, *d)).take(count);
        all.filter(|d| *d >= from).collect()
    }

    fn matches(&self, start: i64, day: i64) -> bool {
        // Le premier événement a toujours lieu, même hors de la règle.
        if day == start {
            return true;
        }
        let ((y0, m0, d0), (y, m, d)) = (civil(start), civil(day));
        if !self.by_month.is_empty() && !self.by_month.contains(&m) {
            return false;
        }
        let on_day = || self.by_day.is_empty() || self.by_day.iter().any(|(_, w)| *w == weekday(day));
        match self.freq {
            Freq::Daily => (day - start) % self.interval == 0 && on_day(),
            Freq::Weekly => {
                let days = if self.by_day.is_empty() {
                    weekday(day) == weekday(start)
                } else {
                    on_day()
                };
                days && (week(day) - week(start)) % self.interval == 0
            }
            Freq::Monthly => {
                let months = (y * 12 + m) - (y0 * 12 + m0);
                months % self.interval == 0 && self.in_month(y, m, d, d0)
            }
            Freq::Yearly => {
                let month = !self.by_month.is_empty() || m == m0;
                (y - y0) % self.interval == 0 && month && self.in_month(y, m, d, d0)
            }
        }
    }

    fn in_month(&self, year: i64, month: i64, day: i64, default: i64) -> bool {
        let first = days_from_civil(year, month, 1);
        let (next_year, next_month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
        let length = days_from_civil(next_year, next_month, 1) - first;
        let listed = |d: i64| {
            let by_date = if self.by_month_day.is_empty() {
                !self.by_day.is_empty() || d == default
            } else {
                self.by_month_day.iter().any(|n| *n == d || *n == d - length - 1)
            };
            let by_day = self.by_day.is_empty()
                || self.by_day.iter().any(|(rank, w)| {
                    *w == weekday(first + d - 1)
                        && (*rank == 0 || *rank == (d - 1) / 7 + 1 || *rank == -((length - d) / 7 + 1))
                });
            by_date && by_day
        };
        if self.by_set_pos.is_empty() {
            return listed(day);
        }
        let days: Vec<i64> = (1..=length).filter(|d| listed(*d)).collect();
        let total = i64::try_from(days.len()).unwrap_or(0);
        self.by_set_pos.iter().any(|pos| {
            let index = if *pos > 0 { pos - 1 } else { total + pos };
            usize::try_from(index).ok().and_then(|i| days.get(i)) == Some(&day)
        })
    }
}

/// `MO`, `2TU` ou `-1FR`.
fn week_day(value: &str) -> Option<(i64, i64)> {
    let split = value.len().checked_sub(2)?;
    let (rank, name) = (value.get(..split)?, value.get(split..)?);
    let day = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
        .iter()
        .position(|d| *d == name)?;
    let rank = if rank.is_empty() { 0 } else { rank.parse().ok()? };
    Some((rank, i64::try_from(day).ok()?))
}

/// Lundi = 0 ; le 1er janvier 1970 était un jeudi.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

fn week(day: i64) -> i64 {
    (day + 3).div_euclid(7)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(body: &str, from: &str, to: &str) -> Vec<(String, String)> {
        let text = format!("BEGIN:VCALENDAR\r\nX-WR-CALNAME:Famille\r\n{body}\r\nEND:VCALENDAR\r\n");
        let rows = parse(&text, day_of(from).unwrap(), day_of(to).unwrap()).unwrap();
        rows.into_iter().map(|r| (r.title, r.at.unwrap())).collect()
    }

    fn recurring(start: &str, rule: &str, from: &str, to: &str) -> Vec<String> {
        let body = format!("BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:x\r\nDTSTART:{start}\r\nRRULE:{rule}\r\nEND:VEVENT");
        events(&body, from, to).into_iter().map(|(_, at)| at).collect()
    }

    #[test]
    fn events_keep_their_time_zone() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Dîner\\, chez\r\n  Léa\r\n\
                    DTSTART;TZID=\"Europe/Paris\":20261224T193000\r\nDTEND;TZID=Europe/Paris:20261224T230000\r\n\
                    LOCATION:Rennes\r\nBEGIN:VALARM\r\nSUMMARY:Rappel\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let from = day_of("20261222").unwrap();
        let rows = parse(text, from, from + 14).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Dîner, chez Léa");
        assert_eq!(rows[0].detail, "Rennes");
        assert_eq!(rows[0].at.as_deref(), Some("2026-12-24T19:30:00"));
        assert_eq!(rows[0].until.as_deref(), Some("2026-12-24T23:00:00"));
        assert_eq!(rows[0].tz.as_deref(), Some("Europe/Paris"));
        assert!(parse("<html></html>", from, from).is_none());
    }

    #[test]
    fn long_events_last_until_their_final_day() {
        let trip = "BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Séjour\r\nDTSTART;VALUE=DATE:20261218\r\n\
                    DTEND;VALUE=DATE:20261223\r\nEND:VEVENT";
        assert_eq!(events(trip, "20261222", "20261230").len(), 1);
        assert!(events(trip, "20261223", "20261230").is_empty());
    }

    #[test]
    fn recurrences() {
        let days = recurring("20261201T090000Z", "FREQ=WEEKLY;BYDAY=TU,TH", "20261222", "20261231");
        assert_eq!(
            days,
            [
                "2026-12-22T09:00:00",
                "2026-12-24T09:00:00",
                "2026-12-29T09:00:00",
                "2026-12-31T09:00:00"
            ]
        );
        let days = recurring("20261201", "FREQ=WEEKLY;INTERVAL=2", "20261222", "20270105");
        assert_eq!(days, ["2026-12-29"]);
        let days = recurring("20200229", "FREQ=YEARLY", "20270101", "20281231");
        assert_eq!(days, ["2028-02-29"]);
        let days = recurring("19900101", "FREQ=YEARLY", "20261222", "20270105");
        assert_eq!(days, ["2027-01-01"]);
        let days = recurring("20260130", "FREQ=MONTHLY;BYDAY=-1FR", "20261201", "20270131");
        assert_eq!(days, ["2026-12-25", "2027-01-29"]);
        let days = recurring("20260101", "FREQ=MONTHLY;BYMONTHDAY=-1", "20261201", "20261231");
        assert_eq!(days, ["2026-12-31"]);
        let rule = "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1";
        let days = recurring("20260101", rule, "20270101", "20270110");
        assert_eq!(days, ["2027-01-01"]);
        let days = recurring("20261220", "FREQ=DAILY;COUNT=4", "20261222", "20261231");
        assert_eq!(days, ["2026-12-22", "2026-12-23"]);
        let days = recurring("20261220", "FREQ=DAILY;UNTIL=20261223T000000Z", "20261222", "20261231");
        assert_eq!(days, ["2026-12-22", "2026-12-23"]);
    }

    #[test]
    fn moved_and_deleted_occurrences() {
        let body = "BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Cours\r\nDTSTART:20261221T100000\r\nRRULE:FREQ=DAILY\r\n\
                    EXDATE:20261223T100000\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Cours déplacé\r\nRECURRENCE-ID:20261222T100000\r\n\
                    DTSTART:20261222T150000\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:2\r\nSUMMARY:Annulé\r\nSTATUS:CANCELLED\r\n\
                    DTSTART:20261222T100000\r\nEND:VEVENT";
        let found = events(body, "20261222", "20261224");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], ("Cours déplacé".into(), "2026-12-22T15:00:00".into()));
        assert_eq!(found[1], ("Cours".into(), "2026-12-24T10:00:00".into()));
    }
}
