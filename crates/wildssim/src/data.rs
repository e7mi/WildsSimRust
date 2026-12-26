use std::path::{Path, PathBuf};

const FILES: [(&str, &[u8]); 21] = [
    (
        "MHWilds_CHARM.csv",
        include_bytes!("../../simmodel/data/MHWilds_CHARM.csv"),
    ),
    (
        "MHWilds_COMBO_SHININGCHARM.csv",
        include_bytes!("../../simmodel/data/MHWilds_COMBO_SHININGCHARM.csv"),
    ),
    (
        "MHWilds_DECO.csv",
        include_bytes!("../../simmodel/data/MHWilds_DECO.csv"),
    ),
    (
        "MHWilds_DEF_UPGRADE.csv",
        include_bytes!("../../simmodel/data/MHWilds_DEF_UPGRADE.csv"),
    ),
    (
        "MHWilds_EQUIP_ARM.csv",
        include_bytes!("../../simmodel/data/MHWilds_EQUIP_ARM.csv"),
    ),
    (
        "MHWilds_EQUIP_BODY.csv",
        include_bytes!("../../simmodel/data/MHWilds_EQUIP_BODY.csv"),
    ),
    (
        "MHWilds_EQUIP_HEAD.csv",
        include_bytes!("../../simmodel/data/MHWilds_EQUIP_HEAD.csv"),
    ),
    (
        "MHWilds_EQUIP_LEG.csv",
        include_bytes!("../../simmodel/data/MHWilds_EQUIP_LEG.csv"),
    ),
    (
        "MHWilds_EQUIP_WST.csv",
        include_bytes!("../../simmodel/data/MHWilds_EQUIP_WST.csv"),
    ),
    (
        "MHWilds_GROUP_SHININGCHARM.csv",
        include_bytes!("../../simmodel/data/MHWilds_GROUP_SHININGCHARM.csv"),
    ),
    (
        "MHWilds_SKILL.csv",
        include_bytes!("../../simmodel/data/MHWilds_SKILL.csv"),
    ),
    (
        "MHWilds_WEAPON.csv",
        include_bytes!("../../simmodel/data/MHWilds_WEAPON.csv"),
    ),
    (
        "conf/LogicConfig.csv",
        include_bytes!("../../simmodel/data/conf/LogicConfig.csv"),
    ),
    (
        "conf/viewConfig.csv",
        include_bytes!("../../simmodel/data/conf/viewConfig.csv"),
    ),
    (
        "save/additionalCharm.csv",
        include_bytes!("../../simmodel/data/save/additionalCharm.csv"),
    ),
    (
        "save/artian.csv",
        include_bytes!("../../simmodel/data/save/artian.csv"),
    ),
    (
        "save/clude.csv",
        include_bytes!("../../simmodel/data/save/clude.csv"),
    ),
    (
        "save/condition.csv",
        include_bytes!("../../simmodel/data/save/condition.csv"),
    ),
    (
        "save/decocount.json",
        include_bytes!("../../simmodel/data/save/decocount.json"),
    ),
    (
        "save/myset.csv",
        include_bytes!("../../simmodel/data/save/myset.csv"),
    ),
    (
        "save/recentSkill.csv",
        include_bytes!("../../simmodel/data/save/recentSkill.csv"),
    ),
];

const EXTRACT_DIR: &str = "WildsSimData";

pub fn resolve_data_root() -> Result<PathBuf, String> {
    if let Ok(root) = std::env::var("WILDSSIM_DATA_DIR") {
        if !root.trim().is_empty() {
            return Ok(PathBuf::from(root));
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|p| p.to_path_buf()));
    // A C#-style portable layout next to the exe is user-owned data; use it as is.
    // The current directory is not searched: launching from a folder that happens to
    // hold another copy of the data silently switched where saves were written.
    if let Some(dir) = &exe_dir {
        if dir.join("MHWilds_SKILL.csv").exists() {
            return Ok(dir.clone());
        }
    }
    #[cfg(debug_assertions)]
    {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("simmodel")
            .join("data");
        if source.join("MHWilds_SKILL.csv").exists() {
            return Ok(source);
        }
    }
    // %TEMP% is last because Storage Sense and cleanup tools delete it, taking the
    // user's charms and sets with it.
    let candidates = [
        exe_dir.map(|dir| dir.join(EXTRACT_DIR)),
        std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("WildsSim")),
        Some(std::env::temp_dir().join(EXTRACT_DIR)),
    ];
    choose_root(candidates.into_iter().flatten())
}

fn choose_root(candidates: impl IntoIterator<Item = PathBuf>) -> Result<PathBuf, String> {
    let mut first_error = None;
    for root in candidates {
        // Check before prepare: prepare itself creates save/, which would make a
        // fresh folder look like it already holds user data.
        let had_save = root.join("save").is_dir();
        match prepare(&root) {
            Ok(()) => return Ok(root),
            Err(error) => {
                // A folder that already holds user saves must not be abandoned
                // on a transient failure (file lock, AV scan): falling through
                // to %TEMP% would hide the data and risk losing new saves.
                if had_save {
                    return Err(format!(
                        "データフォルダ {} の展開に失敗しました。: {}",
                        root.display(),
                        error
                    ));
                }
                // Do not leave the empty save/ we just created: the next launch
                // would mistake it for existing user data and stop falling back.
                remove_created_save(&root);
                if first_error.is_none() {
                    first_error = Some(format!("{}: {}", root.display(), error));
                }
            }
        }
    }
    Err(first_error.unwrap_or_else(|| "データフォルダを決定できませんでした".to_string()))
}

fn remove_created_save(root: &Path) {
    let save = root.join("save");
    // Called only when save/ did not exist as a directory before prepare, so
    // everything under it came from this failed attempt.
    if save.is_dir() {
        let _ = std::fs::remove_dir_all(&save);
    }
}

fn is_master(relative: &str) -> bool {
    relative.starts_with("MHWilds_")
}

// Masters are overwritten so a newer build's game data takes effect; conf/ and save/
// are only created when missing because they hold the user's edits.
pub(crate) fn prepare(root: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(root.join("save"))?;
    for (relative, bytes) in FILES.iter() {
        let path = root.join(relative);
        if path.exists() {
            if !is_master(relative) || std::fs::read(&path)? == *bytes {
                continue;
            }
        } else if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        simmodel::file_operation::write_atomic(&path, bytes)?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct TempDir(pub PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn temp_root() -> TempDir {
        TempDir(std::env::temp_dir().join(format!("wildssim-data-{}", simmodel::Uuid::new_v4())))
    }

    fn embedded(relative: &str) -> &'static [u8] {
        FILES.iter().find(|(name, _)| *name == relative).unwrap().1
    }

    #[test]
    fn prepare_extracts_all_files() {
        let root = temp_root();
        prepare(&root.0).unwrap();
        for (relative, bytes) in FILES.iter() {
            assert_eq!(std::fs::read(root.0.join(relative)).unwrap(), *bytes);
        }
    }

    #[test]
    fn fresh_folder_failure_falls_back_but_existing_save_does_not() {
        let broken = temp_root();
        std::fs::create_dir_all(broken.0.join("MHWilds_SKILL.csv")).unwrap();
        let fallback = temp_root();
        assert_eq!(
            choose_root([broken.0.clone(), fallback.0.clone()]),
            Ok(fallback.0.clone())
        );
        // The failed attempt cleans up its save/ so a retry still falls back.
        assert!(!broken.0.join("save").exists());
        assert_eq!(
            choose_root([broken.0.clone(), fallback.0.clone()]),
            Ok(fallback.0.clone())
        );
        assert!(fallback.0.join("MHWilds_SKILL.csv").is_file());

        let with_save = temp_root();
        std::fs::create_dir_all(with_save.0.join("save")).unwrap();
        std::fs::create_dir_all(with_save.0.join("MHWilds_SKILL.csv")).unwrap();
        let untouched = temp_root();
        assert!(choose_root([with_save.0.clone(), untouched.0.clone()]).is_err());
        assert!(!untouched.0.exists());
    }

    #[test]
    fn prepare_refreshes_stale_masters_only() {
        let root = temp_root();
        prepare(&root.0).unwrap();
        let master = root.0.join("MHWilds_SKILL.csv");
        let conf = root.0.join("conf/LogicConfig.csv");
        let save = root.0.join("save/myset.csv");
        std::fs::write(&master, "stale").unwrap();
        std::fs::write(&conf, "user conf").unwrap();
        std::fs::write(&save, "user save").unwrap();

        prepare(&root.0).unwrap();

        assert_eq!(
            std::fs::read(&master).unwrap(),
            embedded("MHWilds_SKILL.csv")
        );
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), "user conf");
        assert_eq!(std::fs::read_to_string(&save).unwrap(), "user save");
    }
}
