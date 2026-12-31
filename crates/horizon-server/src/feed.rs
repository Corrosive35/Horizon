//! Tuile RSS : flux RSS 0.9x, 1.0, 2.0 et Atom. Une DTD est refusée par l'analyseur : pas d'entité externe ni
//! d'expansion.

use reqwest::{Client, Url};
use roxmltree::{Document, Node};
use tokio::task::JoinSet;

use crate::api::ApiError;
use crate::live::{MAX_BODY, Problem, read};
use crate::net;
use crate::widgets::Row;

/// Champ et widget uniques de la fiche.
pub const FIELD: &str = "feeds";
pub const WIDGET: &str = "main";

const FEEDS_MAX: usize = 8;
const PER_FEED: usize = 15;
const TITLE_MAX: usize = 300;

fn lines(feeds: &str) -> impl Iterator<Item = &str> {
    feeds.lines().map(str::trim).filter(|l| !l.is_empty())
}

fn address(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url)
}

/// Contrôle des adresses saisies, avant leur enregistrement.
pub fn check(feeds: &str) -> Result<(), ApiError> {
    if !lines(feeds).all(|l| address(l).is_some()) {
        return Err(ApiError::invalid(
            "url_invalid",
            "Adresse invalide : elle doit commencer par http:// ou https://.",
        ));
    }
    if lines(feeds).count() > FEEDS_MAX {
        return Err(ApiError::invalid(
            "feeds_too_many",
            format!("Un flux par ligne, {FEEDS_MAX} au plus."),
        ));
    }
    Ok(())
}

/// Site du premier flux, sans l'identifiant que son adresse peut contenir : toutes les personnes qui voient la tuile
/// voient ce lien.
pub fn site(feeds: &str) -> Option<String> {
    let url = lines(feeds).find_map(address)?;
    Some(format!("{}/", url.origin().ascii_serialization()))
}

/// Lit tous les flux à la fois. Un flux en panne n'efface pas les autres ; l'erreur n'est montrée que si aucun ne
/// répond.
pub async fn fetch(client: Option<&Client>, feeds: &str) -> Result<Vec<Row>, Problem> {
    let mut problem = Problem::new("unreachable");
    let Some(client) = client else {
        return Err(problem);
    };
    let mut jobs = JoinSet::new();
    for url in lines(feeds).filter_map(address).take(FEEDS_MAX) {
        jobs.spawn(download(client.clone(), url));
    }
    let mut found: Option<Vec<Row>> = None;
    while let Some(done) = jobs.join_next().await {
        let Ok(body) = done else { continue };
        match body.map(|b| parse(&b)) {
            Ok(Some(rows)) => found.get_or_insert_default().extend(rows),
            Ok(None) => problem = Problem::new("not_a_feed"),
            Err(p) => problem = p,
        }
    }
    found.ok_or(problem)
}

async fn download(client: Client, url: Url) -> Result<Vec<u8>, Problem> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| Problem::new(net::failure(&e)))?;
    crate::live::check(response.status().as_u16())?;
    read(response, MAX_BODY).await
}

fn parse(bytes: &[u8]) -> Option<Vec<Row>> {
    let text = decode(bytes);
    let document = Document::parse(text.trim_start_matches('\u{feff}').trim_start()).ok()?;
    let root = document.root_element();
    if !matches!(root.tag_name().name(), "rss" | "RDF" | "feed") {
        return None;
    }
    let channel = child(root, "channel").unwrap_or(root);
    let source = child(channel, "title").map(plain).unwrap_or_default();
    // RSS 1.0 place ses articles à côté de `channel`, pas dedans.
    let holder = if child(channel, "item").is_some() {
        channel
    } else {
        root
    };
    let entries = holder
        .children()
        .filter(|n| matches!(n.tag_name().name(), "item" | "entry"));
    Some(entries.filter_map(|e| entry(e, &source)).take(PER_FEED).collect())
}

fn entry(node: Node, source: &str) -> Option<Row> {
    let date = ["pubDate", "published", "date", "updated"]
        .into_iter()
        .find_map(|name| child(node, name));
    let title = child(node, "title").map(plain).filter(|t| !t.is_empty())?;
    Some(Row {
        detail: source.to_owned(),
        url: link(node),
        at: date.map(content).filter(|d| d.len() <= 64),
        ..Row::new(title.chars().take(TITLE_MAX).collect::<String>())
    })
}

/// Adresse de l'article ; seuls http et https sont gardés, pour ne jamais produire un lien `javascript:`.
fn link(node: Node) -> Option<String> {
    let links = node.children().filter(|n| n.tag_name().name() == "link");
    let mut found = links
        .filter(|n| matches!(n.attribute("rel"), None | Some("alternate")))
        .map(|n| n.attribute("href").map_or_else(|| content(n), str::to_owned));
    let guid = || child(node, "guid").map(content);
    let url = found.find(|u| !u.is_empty()).or_else(guid)?;
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.to_string())
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.tag_name().name() == name)
}

fn content(node: Node) -> String {
    let parts = node.descendants().filter(Node::is_text);
    parts.filter_map(|n| n.text()).collect::<String>().trim().to_owned()
}

/// Un titre peut contenir du HTML échappé : balises retirées, entités courantes décodées.
fn plain(node: Node) -> String {
    let raw = content(node);
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw.as_str();
    while let Some(start) = rest.find('<') {
        let tag = rest[start + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!'));
        match rest[start..].find('>') {
            Some(end) if tag => {
                out.push_str(&rest[..start]);
                rest = &rest[start + end + 1..];
            }
            _ => {
                out.push_str(&rest[..=start]);
                rest = &rest[start + 1..];
            }
        }
    }
    out.push_str(rest);
    let mut text = out;
    for (entity, value) in [
        ("&nbsp;", " "),
        ("&#39;", "'"),
        ("&#039;", "'"),
        ("&#8217;", "’"),
        ("&rsquo;", "’"),
        ("&quot;", "\""),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ] {
        text = text.replace(entity, value);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// UTF-8, ou Latin-1 pour les anciens flux qui le déclarent.
fn decode(bytes: &[u8]) -> String {
    let declaration = String::from_utf8_lossy(&bytes[..bytes.len().min(120)]).to_ascii_lowercase();
    if declaration.contains("iso-8859-1") || declaration.contains("windows-1252") {
        return bytes.iter().map(|b| char::from(*b)).collect();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_checked() {
        assert!(check("https://a.example/1\n\nhttps://a.example/2").is_ok());
        assert!(check("ftp://a.example").is_err());
        assert!(check("exemple.fr/flux").is_err());
        assert!(check(&"https://a.example\n".repeat(FEEDS_MAX + 1)).is_err());
        let first = "https://moi:secret@a.example:8443/rss/une.xml?x=1\nhttps://b.example/";
        assert_eq!(site(first).as_deref(), Some("https://a.example:8443/"));
    }

    #[test]
    fn rss_items_are_read() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Journal</title><link>https://exemple.fr</link>
<item><title><![CDATA[L&#39;<b>actualité</b> du jour]]></title><link>https://exemple.fr/1</link>
<pubDate>Tue, 22 Dec 2026 10:00:00 +0100</pubDate></item>
<item><title>Piège</title><link>javascript:alert(1)</link></item>
<item><title></title><link>https://exemple.fr/3</link></item>
</channel></rss>"#;
        let rows = parse(xml.as_bytes()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "L'actualité du jour");
        assert_eq!(rows[0].detail, "Journal");
        assert_eq!(rows[0].url.as_deref(), Some("https://exemple.fr/1"));
        assert_eq!(rows[0].at.as_deref(), Some("Tue, 22 Dec 2026 10:00:00 +0100"));
        assert_eq!(rows[1].url, None);
    }

    #[test]
    fn atom_and_latin1_feeds() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Versions</title>
<entry><title>1 &lt; 2</title><link rel="self" href="https://a.example/self"/>
<link rel="alternate" href="https://a.example/2"/><updated>2026-12-22T10:00:00Z</updated></entry></feed>"#;
        let rows = parse(xml.as_bytes()).unwrap();
        assert_eq!(rows[0].title, "1 < 2");
        assert_eq!(rows[0].url.as_deref(), Some("https://a.example/2"));

        let mut xml = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss><channel><item><title>caf".to_vec();
        xml.push(0xE9);
        xml.extend_from_slice(b"</title></item></channel></rss>");
        assert_eq!(parse(&xml).unwrap()[0].title, "café");
    }

    #[test]
    fn entities_and_pages_are_refused() {
        let bomb = r#"<!DOCTYPE r [<!ENTITY a "b">]><rss><channel><item><title>&a;</title></item></channel></rss>"#;
        assert!(parse(bomb.as_bytes()).is_none());
        assert!(parse(b"<html><body>Bonjour<br></body></html>").is_none());
    }
}
