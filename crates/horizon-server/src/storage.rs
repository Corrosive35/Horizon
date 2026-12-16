use std::path::Path;

pub fn prepare_data_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Impossible de créer {} : {e}.{}", dir.display(), owner_hint(dir)))?;

    let probe = dir.join(".horizon-write-test");
    std::fs::write(&probe, b"ok")
        .and_then(|()| std::fs::remove_file(&probe))
        .map_err(|e| {
            format!(
                "Le dossier {} n'est pas accessible en écriture : {e}.{}",
                dir.display(),
                owner_hint(dir)
            )
        })?;

    if in_container() && !is_mount_point(dir) {
        tracing::warn!(
            "{} n'est pas un volume : vos réglages seront perdus à la prochaine mise à jour du conteneur. \
             Montez un volume ou un dossier de l'hôte sur {}.",
            dir.display(),
            dir.display()
        );
    }
    Ok(())
}

#[cfg(unix)]
fn owner_hint(dir: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    match std::fs::metadata("/proc/self") {
        Ok(me) => format!(
            " Horizon tourne avec l'utilisateur {uid}:{gid} : sur l'hôte, lancez « chown -R {uid}:{gid} <dossier monté \
             sur {}> ».",
            dir.display(),
            uid = me.uid(),
            gid = me.gid()
        ),
        Err(_) => String::new(),
    }
}

#[cfg(not(unix))]
fn owner_hint(_dir: &Path) -> String {
    String::new()
}

fn in_container() -> bool {
    Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists()
}

fn is_mount_point(dir: &Path) -> bool {
    let Ok(dir) = dir.canonicalize() else { return true };
    let Ok(mountinfo) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return true;
    };
    mountinfo
        .lines()
        .filter_map(|line| line.split(' ').nth(4))
        .any(|mount_point| Path::new(&mount_point.replace("\\040", " ")) == dir)
}
