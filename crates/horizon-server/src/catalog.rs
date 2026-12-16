use std::borrow::Cow;

use rust_embed::Embed;
use serde::{Deserialize, Serialize};

#[derive(Embed)]
#[folder = "../../catalog"]
struct Files;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Localized {
    pub fr: String,
    pub en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Access {
    pub scheme: String,
    pub port: u16,
    pub path: String,
    #[serde(default)]
    pub hint: Option<Localized>,
}

/// Niveau 1 d'une fiche (raccourci) : les autres sections du TOML servent aux lots suivants et sont ignorées ici.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub category: String,
    pub icon: String,
    pub keywords: Vec<String>,
    pub description: Localized,
    pub access: Access,
}

pub struct Catalog {
    apps: Vec<App>,
}

impl Catalog {
    pub fn load() -> Result<Self, String> {
        let mut apps = Vec::new();
        for path in Files::iter() {
            let Some(stem) = path.strip_suffix(".toml").filter(|s| !s.contains('/')) else {
                continue;
            };
            let file = Files::get(&path).ok_or_else(|| format!("{path} illisible"))?;
            let text = std::str::from_utf8(&file.data).map_err(|e| format!("{path} : {e}"))?;
            let app: App = toml::from_str(text).map_err(|e| format!("{path} : {e}"))?;
            if app.id != stem {
                return Err(format!(
                    "{path} : l'identifiant « {} » ne correspond pas au fichier",
                    app.id
                ));
            }
            if !valid_icon_name(&app.icon) || Files::get(&format!("icons/{}.svg", app.icon)).is_none() {
                return Err(format!("{path} : icône « {} » absente de catalog/icons", app.icon));
            }
            apps.push(app);
        }
        apps.sort_by_key(|a| a.name.to_lowercase());
        Ok(Self { apps })
    }

    pub fn apps(&self) -> &[App] {
        &self.apps
    }

    pub fn contains(&self, id: &str) -> bool {
        self.apps.iter().any(|a| a.id == id)
    }

    pub fn icon(&self, name: &str) -> Option<Cow<'static, [u8]>> {
        if !valid_icon_name(name) {
            return None;
        }
        Files::get(&format!("icons/{name}.svg")).map(|f| f.data)
    }
}

/// Le nom sert à construire un chemin : seuls minuscules, chiffres et tirets sont acceptés.
pub fn valid_icon_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_is_valid() {
        let catalog = Catalog::load().unwrap();
        assert!(catalog.apps().len() >= 26);
        for app in catalog.apps() {
            assert!(!app.name.is_empty() && !app.keywords.is_empty(), "{}", app.id);
            assert!(
                !app.description.fr.is_empty() && !app.description.en.is_empty(),
                "{}",
                app.id
            );
            assert!(matches!(app.access.scheme.as_str(), "http" | "https"), "{}", app.id);
            assert!(catalog.icon(&app.icon).is_some(), "{}", app.id);
        }
    }

    #[test]
    fn icon_names_cannot_escape_the_folder() {
        let catalog = Catalog::load().unwrap();
        assert!(catalog.icon("../LICENSE").is_none());
        assert!(catalog.icon("Jellyfin").is_none());
        assert!(catalog.icon("jellyfin").is_some());
    }
}
