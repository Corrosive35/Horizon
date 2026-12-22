use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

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
    /// Service en ligne : adresse proposée telle quelle, au lieu d'une adresse sur votre serveur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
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
    /// Service en ligne qui sert son API sur un autre domaine (github.com → api.github.com).
    #[serde(default, skip_serializing)]
    pub public: Option<PublicApi>,
    /// En-tête anti-CSRF : l'app répond 409 en donnant sa valeur, à renvoyer ensuite (Transmission).
    #[serde(default, skip_serializing)]
    pub handshake: Option<String>,
    #[serde(default, skip_serializing)]
    pub session: Option<Session>,
    /// Champ facultatif d'une clé plus large, utilisée seulement pour les actions (la clé de lecture reste restreinte).
    #[serde(default, skip_serializing)]
    pub action_key: Option<String>,
    /// `websocket` : méthode JSON-RPC d'authentification suivie de ses paramètres, gabarit JSON.
    #[serde(default, skip_serializing)]
    pub login: Option<String>,
    #[serde(default)]
    pub generated_token: bool,
    #[serde(default)]
    pub min_version: Option<String>,
    /// Secondes d'attente, au-delà du délai habituel : Mail-in-a-Box relance toutes ses vérifications à chaque appel.
    #[serde(default, skip_serializing)]
    pub timeout: Option<u64>,
    pub key_help: Localized,
    pub least_privilege: Localized,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PublicApi {
    pub host: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Session {
    /// `MÉTHODE /chemin`
    pub login: String,
    pub body: String,
    /// Chemin du jeton dans la réponse JSON, séparé par des points.
    #[serde(default)]
    pub token: String,
    /// Début de la ligne qui porte le jeton, quand la réponse est un texte (`Auth=` pour FreshRSS).
    #[serde(default)]
    pub line: Option<String>,
    /// Le corps est un formulaire `application/x-www-form-urlencoded`, pas du JSON.
    #[serde(default)]
    pub form: bool,
    /// Cookie qui porte la session, quand le jeton n'est pas dans la réponse (Deluge).
    #[serde(default)]
    pub cookie: Option<String>,
    pub header: String,
    #[serde(default)]
    pub prefix: String,
    /// Secondes avant une nouvelle connexion. PocketBase (Beszel) traite un jeton expiré en visiteur, sans erreur :
    /// les listes reviennent vides au lieu d'un 401 qui déclencherait la reconnexion.
    #[serde(default)]
    pub renew_after: Option<u64>,
}

impl Session {
    fn finds_token(&self) -> bool {
        !self.token.is_empty() || self.cookie.is_some() || self.line.is_some()
    }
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
    /// `multiline`, `date` ou `choice` ; absent : une ligne de texte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<Localized>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: Localized,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetDef {
    pub id: String,
    pub name: Localized,
    #[serde(default, skip_serializing)]
    pub refresh: Refresh,
}

/// Rythme de lecture d'un widget, selon la vitesse à laquelle ses données changent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Refresh {
    /// Débits, lectures en cours, charge du processeur.
    Fast,
    #[default]
    Normal,
    /// Bibliothèques, stockage, calendriers, certificats.
    Slow,
    /// Sites publics : flux RSS, agendas en ligne, calendriers officiels.
    Rare,
}

impl Refresh {
    pub fn every(self) -> Duration {
        Duration::from_secs(match self {
            Self::Fast => 10,
            Self::Normal => 60,
            Self::Slow => 300,
            Self::Rare => 900,
        })
    }
}

/// Les fiches décrivent toutes les actions étudiées ; seules celles implémentées (`actions::spec`) sont gardées.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionDef {
    pub id: String,
    pub name: Localized,
    pub risk: String,
    /// `toggle`, `command` ou `item`, déduit de l'implémentation au chargement.
    #[serde(default, skip_deserializing)]
    pub kind: String,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListDef {
    pub id: String,
    pub name: Localized,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    /// Nom traduit, pour un widget sans application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<Localized>,
    pub category: String,
    pub icon: String,
    /// Widget sans application (`builtin`) : la tuile n'a ni adresse ni statut.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
    /// Un utilisateur peut l'ajouter dans ses sections : le serveur n'y lit aucune adresse saisie.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub member: bool,
    pub keywords: Vec<String>,
    pub description: Localized,
    pub access: Access,
    #[serde(skip_serializing)]
    pub health: Health,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<Api>,
    #[serde(default)]
    pub widgets: Vec<WidgetDef>,
    #[serde(default)]
    pub actions: Vec<ActionDef>,
    #[serde(default)]
    pub lists: Vec<ListDef>,
}

/// Site public proposé à l'ajout d'une tuile : un raccourci pré-rempli, sans statut ni API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub id: String,
    pub name: String,
    pub category: String,
    pub url: String,
    /// Absente : l'interface récupère le favicon du site à l'ajout.
    #[serde(default)]
    pub icon: Option<String>,
    pub keywords: Vec<String>,
    pub description: Localized,
}

#[derive(Deserialize)]
struct SiteList {
    sites: Vec<Site>,
}

const SITES_FILE: &str = "sites.toml";
const SITE_CATEGORIES: &[&str] = &[
    "entertainment",
    "social",
    "office",
    "cloud",
    "ai",
    "tools",
    "dev",
    "daily",
    "news",
];

pub struct Catalog {
    apps: Vec<App>,
    sites: Vec<Site>,
}

impl Catalog {
    pub fn load() -> Result<Self, String> {
        let mut apps = Vec::new();
        for path in Files::iter() {
            let Some(stem) = path
                .strip_suffix(".toml")
                .filter(|s| !s.contains('/') && path != SITES_FILE)
            else {
                continue;
            };
            let file = Files::get(&path).ok_or_else(|| format!("{path} illisible"))?;
            let text = std::str::from_utf8(&file.data).map_err(|e| format!("{path} : {e}"))?;
            let mut app: App = toml::from_str(text).map_err(|e| format!("{path} : {e}"))?;
            keep_implemented_actions(&mut app);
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
        let sites = load_sites()?;
        Ok(Self { apps, sites })
    }

    pub fn apps(&self) -> &[App] {
        &self.apps
    }

    pub fn sites(&self) -> &[Site] {
        &self.sites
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

    /// En thème sombre, la variante claire d'un logo sombre (`github-light` pour `github`) quand elle existe.
    pub fn themed_icon(&self, name: &str, dark: bool) -> Option<Cow<'static, [u8]>> {
        let light = dark.then(|| self.icon(&format!("{name}-light"))).flatten();
        light.or_else(|| self.icon(name))
    }
}

fn load_sites() -> Result<Vec<Site>, String> {
    let file = Files::get(SITES_FILE).ok_or_else(|| format!("{SITES_FILE} absent"))?;
    let text = std::str::from_utf8(&file.data).map_err(|e| format!("{SITES_FILE} : {e}"))?;
    let list: SiteList = toml::from_str(text).map_err(|e| format!("{SITES_FILE} : {e}"))?;
    let mut ids = HashSet::new();
    for site in &list.sites {
        let problem = if !ids.insert(site.id.as_str()) {
            Some("identifiant en double")
        } else if site.name.trim().is_empty() || site.keywords.is_empty() || site.description.fr.is_empty() {
            Some("nom, mots-clés ou description manquants")
        } else if !SITE_CATEGORIES.contains(&site.category.as_str()) {
            Some("catégorie inconnue")
        } else if !reqwest::Url::parse(&site.url).is_ok_and(|u| u.scheme() == "https" && u.has_host()) {
            Some("adresse https:// attendue")
        } else if site
            .icon
            .as_deref()
            .is_some_and(|i| !valid_icon_name(i) || Files::get(&format!("icons/{i}.svg")).is_none())
        {
            Some("icône absente de catalog/icons")
        } else {
            None
        };
        if let Some(problem) = problem {
            return Err(format!("{SITES_FILE} : site « {} » : {problem}", site.id));
        }
    }
    Ok(list.sites)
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
    if !api.base.starts_with('/')
        || !matches!(
            api.kind.as_str(),
            "rest" | "graphql" | "prometheus" | "websocket" | "builtin"
        )
        || (api.kind == "builtin") != app.builtin
        || (api.kind == "websocket") != (api.auth == "login")
    {
        return Err("[api] : kind ou base invalide".to_owned());
    }
    let mut ids = HashSet::new();
    if !api.fields.iter().all(|f| ids.insert(f.id.as_str())) {
        return Err("[api] : champs en double".to_owned());
    }
    let https = |u: &str| reqwest::Url::parse(u).is_ok_and(|u| u.scheme() == "https" && u.has_host());
    if !app.access.url.as_deref().is_none_or(https) || !api.public.as_ref().is_none_or(|p| https(&p.url)) {
        return Err("adresse https:// attendue".to_owned());
    }
    let inputs_ok = api.fields.iter().all(|f| match f.input.as_deref() {
        None | Some("multiline" | "date") => f.choices.is_empty(),
        Some("choice") => !f.choices.is_empty() && !f.secret,
        Some(_) => false,
    });
    if !inputs_ok {
        return Err("[api] : saisie d'un champ invalide".to_owned());
    }
    if api.auth != "none" && !api.fields.iter().any(|f| f.secret) {
        return Err("[api] : aucun champ secret".to_owned());
    }
    let declared = match api.auth.as_str() {
        "none" => api.fields.is_empty() || app.builtin,
        "header" => api.header.is_some(),
        "bearer" => true,
        "authorization" => api.format.is_some(),
        "basic" => api.fields.iter().any(|f| f.basic.as_deref() == Some("password")),
        "query" => api.param.is_some(),
        "login" => api.login.as_ref().is_some_and(|l| l.split_once(' ').is_some()),
        "session" => api
            .session
            .as_ref()
            .is_some_and(|s| s.login.split_once(' ').is_some() && s.finds_token()),
        _ => false,
    };
    if !declared {
        return Err(format!("[api] : authentification « {} » incomplète", api.auth));
    }
    for widget in &app.widgets {
        let supported = if app.builtin {
            crate::builtin::exists(&app.id) && widget.id == crate::builtin::WIDGET
        } else {
            crate::widgets::supported(&app.id, &widget.id)
        };
        if !supported {
            return Err(format!("widget « {} » non implémenté", widget.id));
        }
    }
    for list in &app.lists {
        if crate::actions::list(&app.id, &list.id).is_none() {
            return Err(format!("liste « {} » non implémentée", list.id));
        }
    }
    for action in &app.actions {
        if action
            .list
            .as_ref()
            .is_some_and(|l| !app.lists.iter().any(|d| &d.id == l))
        {
            return Err(format!("action « {} » : liste non déclarée", action.id));
        }
    }
    if api
        .action_key
        .as_ref()
        .is_some_and(|k| !api.fields.iter().any(|f| &f.id == k && f.secret && f.optional))
    {
        return Err("[api] : action_key doit désigner un champ secret facultatif".to_owned());
    }
    Ok(())
}

fn keep_implemented_actions(app: &mut App) {
    let id = app.id.clone();
    app.actions.retain_mut(|a| match crate::actions::spec(&id, &a.id) {
        Some(crate::actions::Kind::Toggle { .. }) => {
            a.kind = "toggle".to_owned();
            true
        }
        Some(crate::actions::Kind::Command) => {
            a.kind = "command".to_owned();
            true
        }
        Some(crate::actions::Kind::Item { list, .. }) => {
            a.kind = "item".to_owned();
            a.list = Some(list.to_owned());
            true
        }
        None => false,
    });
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
    fn sites_are_valid_and_dark_logos_have_a_light_variant() {
        let catalog = Catalog::load().unwrap();
        assert!(catalog.sites().len() >= 50);
        let notion = catalog.sites().iter().find(|s| s.id == "notion").unwrap();
        let icon = notion.icon.as_deref().unwrap();
        assert_ne!(catalog.themed_icon(icon, true), catalog.themed_icon(icon, false));
        assert_eq!(catalog.themed_icon("youtube", true), catalog.icon("youtube"));
    }

    #[test]
    fn icon_names_cannot_escape_the_folder() {
        let catalog = Catalog::load().unwrap();
        assert!(catalog.icon("../LICENSE").is_none());
        assert!(catalog.icon("Jellyfin").is_none());
        assert!(catalog.icon("jellyfin").is_some());
    }
}
