//! Application storage: `~/.gcm/gcm.conf` plus the key file used to encrypt
//! host passwords. Mirrors the layout and behaviour of the original GCM.

use std::cell::RefCell;
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rand::RngCore;

use crate::config::{self, Config, CONFIG_FILE_NAME, KEY_FILE_NAME};

pub struct Store {
    dir: PathBuf,
    /// Password used for host encryption: user name + key file content.
    material: String,
    pub config: Config,
}

impl Store {
    /// Opens (and creates on first run) the configuration in `dir`.
    pub fn open(dir: &Path) -> io::Result<Store> {
        if !dir.exists() {
            std::fs::DirBuilder::new().mode(0o700).recursive(true).create(dir)?;
        }
        let key_content = load_or_create_key(&dir.join(KEY_FILE_NAME))?;
        let material = config::key_material(&config::current_user(), &key_content);
        let config = config::load(&dir.join(CONFIG_FILE_NAME), &material)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        Ok(Store { dir: dir.to_path_buf(), material, config })
    }

    pub fn conf_path(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE_NAME)
    }

    /// Loads another configuration file, such as a project's `.gcm.conf`,
    /// with the same password key as the user's configuration.
    pub fn load_config(&self, path: &Path) -> io::Result<Config> {
        config::load(path, &self.material)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
    }

    /// Directory for session logs: `[options] log-path` when set (with a
    /// leading `~` expanded), else `<config dir>/logs`.
    pub fn log_dir(&self) -> PathBuf {
        match self.config.options.log_path.as_deref().filter(|p| !p.is_empty()) {
            Some(p) => match p.strip_prefix("~/") {
                Some(rest) => std::env::var_os("HOME")
                    .map(|h| PathBuf::from(h).join(rest))
                    .unwrap_or_else(|| PathBuf::from(p)),
                None => PathBuf::from(p),
            },
            None => self.dir.join("logs"),
        }
    }

    /// Writes the configuration back to disk.
    pub fn save(&self) -> io::Result<()> {
        self.config.save(&self.conf_path(), &self.material)
    }
}

/// Returns the key file content, creating a new random key if the file does
/// not exist. The file is created with mode 0600.
fn load_or_create_key(path: &Path) -> io::Result<String> {
    if path.exists() {
        return std::fs::read_to_string(path);
    }
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    std::io::Write::write_all(&mut f, key.as_bytes())?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(key)
}

/// Shared, single-threaded handle used by the UI callbacks.
pub type SharedStore = std::rc::Rc<RefCell<Store>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Host;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gcm-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn first_run_creates_key_and_empty_config() {
        let dir = temp_dir("first");
        let store = Store::open(&dir).unwrap();
        assert!(store.config.hosts.is_empty());
        let key = std::fs::read_to_string(dir.join(KEY_FILE_NAME)).unwrap();
        assert_eq!(key.len(), 32);
        let mode = std::fs::metadata(dir.join(KEY_FILE_NAME)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saved_hosts_are_loaded_again_with_their_password() {
        let dir = temp_dir("roundtrip");
        {
            let mut store = Store::open(&dir).unwrap();
            store
                .config
                .add_host(Host {
                    name: "web".into(),
                    host: "10.0.0.9".into(),
                    password: "hunter2".into(),
                    ..Host::default()
                })
                .unwrap();
            store.save().unwrap();
        }
        let reopened = Store::open(&dir).unwrap();
        assert_eq!(reopened.config.hosts.len(), 1);
        assert_eq!(reopened.config.hosts[0].password, "hunter2");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
