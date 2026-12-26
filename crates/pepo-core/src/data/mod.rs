use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::RwLock,
};

use serde::{Deserialize, Serialize};
use tracing::{debug, error, warn};

const DATA_FOLDER: &str = "data/";

pub mod op;

/// Path of one of the vanilla json files (`ops.json`, `whitelist.json`, bans, `usercache.json`). Vanilla keeps them in the
/// server root, and so does Pepo, except where an older Pepo already wrote the file to `data/`.
pub(crate) fn json_file_path(relative: &Path) -> PathBuf {
    json_file_path_in(
        &env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        relative,
    )
}

fn json_file_path_in(root_dir: &Path, relative: &Path) -> PathBuf {
    let root_file = root_dir.join(relative);
    let old_file = root_dir.join(DATA_FOLDER).join(relative);
    if !root_file.is_file() && old_file.is_file() {
        old_file
    } else {
        root_file
    }
}

pub mod advancement_data;
pub mod banlist_serializer;
pub mod banned_ip;
pub mod banned_player;
pub mod datapack;
pub mod player_server;
pub mod usercache;
pub mod whitelist;

#[derive(Default)]
pub struct VanillaData {
    pub banned_ip_list: RwLock<banned_ip::BannedIpList>,
    pub banned_player_list: RwLock<banned_player::BannedPlayerList>,
    pub operator_config: RwLock<op::OperatorConfig>,
    pub user_cache: RwLock<usercache::UserCache>,
    pub whitelist_config: RwLock<whitelist::WhitelistConfig>,
}

impl VanillaData {
    #[must_use]
    pub fn load() -> Self {
        Self {
            banned_ip_list: RwLock::new(banned_ip::BannedIpList::load()),
            banned_player_list: RwLock::new(banned_player::BannedPlayerList::load()),
            operator_config: RwLock::new(op::OperatorConfig::load()),
            user_cache: RwLock::new(usercache::UserCache::load()),
            whitelist_config: RwLock::new(whitelist::WhitelistConfig::load()),
        }
    }
}

/// Copies a data file that could not be loaded aside: the next save replaces it, and the operator's entries (bans,
/// operators, whitelist) must not be lost with it.
fn keep_unreadable_file(path: &Path) {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".broken-{time}"));
    match fs::copy(path, &name) {
        Ok(_) => error!("The file is kept as {}", Path::new(&name).display()),
        Err(err) => error!("Couldn't keep a copy of {}: {err}", path.display()),
    }
}

pub trait LoadJSONConfiguration {
    #[must_use]
    fn load() -> Self
    where
        Self: Sized + Default + Serialize + for<'de> Deserialize<'de>,
    {
        let exe_dir = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let data_dir = exe_dir.join(DATA_FOLDER);
        if !data_dir.exists() {
            debug!("creating new data root folder");
            let _ = fs::create_dir(&data_dir);
        }
        let path = json_file_path(Self::get_path());

        let config = if path.exists() {
            let file_content = match fs::read_to_string(&path) {
                Ok(c) => c,
                Err(err) => {
                    error!(
                        "Couldn't read configuration file at {}: {err}",
                        path.display()
                    );
                    keep_unreadable_file(&path);
                    return Self::default();
                }
            };

            match serde_json::from_str(&file_content) {
                Ok(c) => c,
                Err(err) => {
                    error!(
                        "Couldn't parse data config at {}. Reason: {err}. Falling back to default.",
                        path.display()
                    );
                    keep_unreadable_file(&path);
                    Self::default()
                }
            }
        } else {
            let content = Self::default();

            if let Ok(json_str) = serde_json::to_string_pretty(&content) {
                let _ = pepo_config::write_private_file(&path, json_str);
            }

            content
        };

        config.validate();
        config
    }

    fn get_path() -> &'static Path;

    fn validate(&self);
}

pub trait SaveJSONConfiguration: LoadJSONConfiguration {
    fn save(&self)
    where
        Self: Sized + Default + Serialize + for<'de> Deserialize<'de>,
    {
        let exe_dir = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let data_dir = exe_dir.join(DATA_FOLDER);
        if !data_dir.exists() {
            debug!("creating new data root folder");
            let _ = fs::create_dir(&data_dir);
        }
        let path = json_file_path(Self::get_path());

        let content = match serde_json::to_string_pretty(self) {
            Ok(content) => content,
            Err(err) => {
                warn!(
                    "Couldn't serialize operator data config to {}. Reason: {err}",
                    path.display()
                );
                return;
            }
        };

        if let Err(err) = pepo_config::write_private_file(&path, content) {
            warn!(
                "Couldn't write operator config to {}. Reason: {err}",
                path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_files_are_in_the_server_root_unless_only_data_has_one() {
        let root = tempfile::tempdir().expect("temp dir");
        let name = Path::new("ops.json");
        assert_eq!(json_file_path_in(root.path(), name), root.path().join(name));

        let old = root.path().join(DATA_FOLDER).join(name);
        fs::create_dir_all(root.path().join(DATA_FOLDER)).expect("data dir");
        fs::write(&old, "[]").expect("old file");
        assert_eq!(json_file_path_in(root.path(), name), old);

        fs::write(root.path().join(name), "[]").expect("root file");
        assert_eq!(json_file_path_in(root.path(), name), root.path().join(name));
    }
}
