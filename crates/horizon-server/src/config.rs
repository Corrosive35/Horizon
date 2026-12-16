use std::path::PathBuf;

pub const DEFAULT_PORT: u16 = 7480;

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub data_dir: PathBuf,
    /// Toujours de la forme `/` ou `/prefixe/`.
    pub base_path: String,
    pub log: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());

        let port =
            match var("HORIZON_PORT") {
                Some(raw) => raw.trim().parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| {
                    format!("HORIZON_PORT invalide : « {raw} » (attendu : un nombre entre 1 et 65535).")
                })?,
                None => DEFAULT_PORT,
            };
        let base_path = normalize_base_path(&var("HORIZON_BASE_PATH").unwrap_or_default())
            .map_err(|e| format!("HORIZON_BASE_PATH invalide : {e}"))?;

        Ok(Self {
            port,
            data_dir: var("HORIZON_DATA_DIR").map_or_else(|| PathBuf::from("data"), PathBuf::from),
            base_path,
            log: var("HORIZON_LOG").unwrap_or_else(|| "info".to_owned()),
        })
    }

    pub fn for_tests(base_path: &str) -> Self {
        Self {
            port: DEFAULT_PORT,
            data_dir: PathBuf::from("data"),
            base_path: normalize_base_path(base_path).expect("sous-chemin de test valide"),
            log: "warn".to_owned(),
        }
    }
}

pub fn normalize_base_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok("/".to_owned());
    }
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("« {raw} » contient un segment vide ou relatif."));
        }
        if !segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~'))
        {
            return Err(format!(
                "« {raw} » ne doit contenir que des lettres sans accent, des chiffres, « - », « _ », « . » ou « ~ »."
            ));
        }
    }
    Ok(format!("/{trimmed}/"))
}

#[cfg(test)]
mod tests {
    use super::normalize_base_path;

    #[test]
    fn base_path_is_normalized() {
        assert_eq!(normalize_base_path("").unwrap(), "/");
        assert_eq!(normalize_base_path("/").unwrap(), "/");
        assert_eq!(normalize_base_path("horizon").unwrap(), "/horizon/");
        assert_eq!(normalize_base_path(" /horizon/ ").unwrap(), "/horizon/");
        assert_eq!(normalize_base_path("/apps/horizon").unwrap(), "/apps/horizon/");
    }

    #[test]
    fn unsafe_base_paths_are_rejected() {
        for raw in ["/a//b", "/../x", "/./x", "/a b", "/é", "/a?b", "/a#b", "/<script>"] {
            assert!(normalize_base_path(raw).is_err(), "{raw} aurait dû être refusé");
        }
    }
}
