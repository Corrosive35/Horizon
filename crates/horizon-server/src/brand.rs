//! Nom et logo choisis par l'administrateur, visibles avant la connexion : page, onglet et application installée.
//! L'image de fond, elle, n'est envoyée qu'à une personne qui a accès au tableau de bord.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{Value, json};

use crate::api::ApiError;
use crate::app::AppState;
use crate::dashboard;
use crate::db::DbError;
use crate::icons;

const ICON_TAG: &str = r#"<link rel="icon" type="image/svg+xml" href="favicon.svg" />"#;
const TOUCH_ICON: &str = r#"href="apple-touch-icon.png""#;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Brand {
    pub name: Option<String>,
    /// Identifiant de l'image, servie par `/api/brand/{id}`.
    pub logo: Option<String>,
}

pub fn router() -> Router<AppState> {
    Router::new().route("/brand/{id}", get(logo))
}

pub fn load(conn: &Connection) -> Result<Brand, DbError> {
    let appearance = dashboard::load_appearance(conn)?;
    let logo = appearance.logo.as_deref().and_then(|l| l.strip_prefix("upload:"));
    Ok(Brand {
        logo: logo.map(str::to_owned),
        name: appearance.name,
    })
}

/// Sans compte, seul le logo en service est lisible : les autres images envoyées restent réservées.
async fn logo(State(state): State<AppState>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let image = state
        .db
        .call(move |conn| {
            if load(conn)?.logo.as_deref() != Some(id.as_str()) {
                return Ok(None);
            }
            Ok(conn
                .query_row("SELECT content_type, data FROM icons WHERE id = ?1", [id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                })
                .optional()?)
        })
        .await?;
    let (content_type, data) =
        image.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Image introuvable."))?;
    Ok(icons::image_response(
        &content_type,
        data,
        "public, max-age=31536000, immutable",
    ))
}

impl Brand {
    /// Nom et icône de l'onglet, écrits dans la page : ils sont justes avant même que l'interface démarre.
    pub fn render(&self, html: &str) -> String {
        let mut html = html.to_owned();
        if let Some(name) = &self.name {
            let name = escape(name);
            html = html
                .replacen("<title>Horizon</title>", &format!("<title>{name}</title>"), 1)
                .replacen(r#"content="Horizon""#, &format!(r#"content="{name}""#), 1);
        }
        if let Some(id) = &self.logo {
            html = html
                .replacen(ICON_TAG, &format!(r#"<link rel="icon" href="api/brand/{id}" />"#), 1)
                .replacen(TOUCH_ICON, &format!(r#"href="api/brand/{id}""#), 1);
        }
        html
    }

    /// Manifeste de l'application installée ; `None` : celui d'origine convient.
    pub fn manifest(&self, original: &[u8]) -> Option<String> {
        if self.name.is_none() && self.logo.is_none() {
            return None;
        }
        let mut manifest: Value = serde_json::from_slice(original).ok()?;
        if let Some(name) = &self.name {
            manifest["name"] = json!(name);
            manifest["short_name"] = json!(name);
        }
        if let Some(id) = &self.logo {
            // L'interface envoie toujours un logo carré de 512 pixels.
            manifest["icons"] = json!([{ "src": format!("api/brand/{id}"), "sizes": "512x512" }]);
        }
        Some(manifest.to_string())
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_and_manifest_carry_the_brand() {
        let page = include_str!("../../../web/index.html");
        let brand = Brand {
            name: Some("Chez <Léa> & Tom".to_owned()),
            logo: Some("abc".to_owned()),
        };
        let html = brand.render(page);
        assert!(html.contains("<title>Chez &lt;Léa&gt; &amp; Tom</title>"));
        assert!(html.contains(r#"<link rel="icon" href="api/brand/abc" />"#));
        assert!(html.contains(r#"<link rel="apple-touch-icon" href="api/brand/abc" />"#));
        assert!(!html.contains(r#"content="Horizon""#));
        assert_eq!(Brand::default().render(page), page);

        let original = include_bytes!("../../../web/public/manifest.webmanifest");
        let manifest: Value = serde_json::from_str(&brand.manifest(original).unwrap()).unwrap();
        assert_eq!(manifest["name"], "Chez <Léa> & Tom");
        assert_eq!(manifest["icons"][0]["src"], "api/brand/abc");
        assert_eq!(manifest["display"], "standalone");
        assert!(Brand::default().manifest(original).is_none());
    }
}
