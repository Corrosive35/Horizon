use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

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
    pub self_signed: bool,
    #[serde(default)]
    pub hint: Option<Localized>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Health {
    pub path: String,
    /// Champ booléen du JSON renvoyé qui signale une maintenance (Nextcloud).
    #[serde(default)]
    pub maintenance: Option<String>,
}

/// Seuls les champs utiles au formulaire partent vers le navigateur ; la mécanique d'authentification reste ici.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Api {
    #[serde(skip_serializing)]
    pub kind: String,
    #[serde(skip_serializing)]
    pub base: String,
    #[serde(skip_serializing)]
    pub auth: String,
    #[serde(default, skip_serializing)]
    pub header: Option<String>,
    #[serde(default, skip_serializing)]
    pub format: Option<String>,
    #[serde(default, skip_serializing)]
    pub param: Option<String>,
    #[serde(default, skip_serializing)]
    pub extra_headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing)]
    pub session: Option<Session>,
    #[serde(default)]
    pub generated_token: bool,
    #[serde(default)]
    pub min_version: Option<String>,
    pub key_help: Localized,
    pub least_privilege: Localized,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Session {
    /// `MÉTHODE /chemin`
    pub login: String,
    pub body: String,
    /// Chemin du jeton dans la réponse JSON, séparé par des points.
    pub token: String,
    pub header: String,
    #[serde(default)]
    pub prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub label: Localized,
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub optional: bool,
    #[serde(default, skip_serializing)]
    pub basic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetDef {
    pub id: String,
    pub name: Localized,
}

/// Les actions (niveau 4) décrites dans les fiches ne sont pas encore lues.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub category: String,
    pub icon: String,
    pub keywords: Vec<String>,
    pub description: Localized,
    pub access: Access,
    #[serde(skip_serializing)]
    pub health: Health,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<Api>,
    #[serde(default)]
    pub widgets: Vec<WidgetDef>,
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
            check(&app).map_err(|e| format!("{path} : {e}"))?;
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

    pub fn get(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }

    pub fn icon(&self, name: &str) -> Option<Cow<'static, [u8]>> {
        if !valid_icon_name(name) {
            return None;
        }
        Files::get(&format!("icons/{name}.svg")).map(|f| f.data)
    }
}

fn check(app: &App) -> Result<(), String> {
    if !app.access.path.starts_with('/') || !app.health.path.starts_with('/') {
        return Err("les chemins doivent commencer par /".to_owned());
    }
    let Some(api) = &app.api else {
        return if app.widgets.is_empty() {
            Ok(())
        } else {
            Err("widgets sans [api]".to_owned())
        };
    };
    if !api.base.starts_with('/') || !matches!(api.kind.as_str(), "rest" | "graphql" | "prometheus") {
        return Err("[api] : kind ou base invalide".to_owned());
    }
    let mut ids = HashSet::new();
    if api.fields.is_empty() || !api.fields.iter().all(|f| ids.insert(f.id.as_str())) {
        return Err("[api] : champs absents ou en double".to_owned());
    }
    if !api.fields.iter().any(|f| f.secret) {
        return Err("[api] : aucun champ secret".to_owned());
    }
    let declared = match api.auth.as_str() {
        "header" => api.header.is_some(),
        "bearer" => true,
        "authorization" => api.format.is_some(),
        "basic" => api.fields.iter().any(|f| f.basic.as_deref() == Some("password")),
        "query" => api.param.is_some(),
        "session" => api.session.as_ref().is_some_and(|s| s.login.split_once(' ').is_some()),
        _ => false,
    };
    if !declared {
        return Err(format!("[api] : authentification « {} » incomplète", api.auth));
    }
    for widget in &app.widgets {
        if !crate::widgets::supported(&app.id, &widget.id) {
            return Err(format!("widget « {} » non implémenté", widget.id));
        }
    }
    Ok(())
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
            if app.api.is_some() {
                assert!(!app.widgets.is_empty(), "{} : API sans widget", app.id);
            }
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
