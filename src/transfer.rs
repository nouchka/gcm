//! Export and import of the connection list to a separate file, protected by
//! a password chosen at export time. Same format as the original GCM:
//!
//! ```ini
//! [gcm]
//! gcm = <encrypt(password, reversed password)>   # check value
//!
//! [host 1]
//! ...                                            # passwords encrypted with `password`
//! ```

use std::fmt;

use crate::config::{self, host_pairs, write_section, Host};
use crate::crypto;

#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
    /// The password does not match the file's check value.
    WrongPassword,
    /// The file could not be parsed.
    InvalidFile(String),
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransferError::WrongPassword => write!(f, "wrong password for this file"),
            TransferError::InvalidFile(e) => write!(f, "invalid file: {e}"),
        }
    }
}

impl std::error::Error for TransferError {}

fn reversed(password: &str) -> String {
    password.chars().rev().collect()
}

/// Serialises `hosts` as an export file protected by `password`.
pub fn export(hosts: &[Host], password: &str) -> String {
    let mut out = String::new();
    let check = crypto::encrypt(password, &reversed(password));
    write_section(&mut out, "gcm", &[("gcm", Some(check))]);
    for (i, h) in hosts.iter().enumerate() {
        let pairs = host_pairs(h, password, false);
        write_section(&mut out, &format!("host {}", i + 1), &pairs);
    }
    out
}

/// Parses an export file. Fails with [`TransferError::WrongPassword`] when
/// `password` is not the one used to export the file.
pub fn import(text: &str, password: &str) -> Result<Vec<Host>, TransferError> {
    let mut ini = crate::config::new_ini();
    ini.read(text.to_owned()).map_err(TransferError::InvalidFile)?;
    let check = ini
        .get("gcm", "gcm")
        .ok_or_else(|| TransferError::InvalidFile("missing [gcm] check value".into()))?;
    match crypto::decrypt(password, &check) {
        Ok(v) if v == reversed(password) => {}
        _ => return Err(TransferError::WrongPassword),
    }
    Ok(config::from_ini(&ini, password).hosts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hosts() -> Vec<Host> {
        vec![
            Host {
                group: "prod".into(),
                name: "web".into(),
                host: "10.0.0.5".into(),
                user: "root".into(),
                password: "p@ss ünï".into(),
                port: "2222".into(),
                commands: "cd /tmp\nls".into(),
                ..Host::default()
            },
            Host { name: "sw".into(), host: "192.168.1.2".into(), kind: "telnet".into(), ..Host::default() },
        ]
    }

    #[test]
    fn export_then_import_roundtrip() {
        let file = export(&sample_hosts(), "export-pw");
        let hosts = import(&file, "export-pw").unwrap();
        assert_eq!(hosts, sample_hosts());
    }

    #[test]
    fn import_with_wrong_password_is_refused() {
        let file = export(&sample_hosts(), "export-pw");
        assert_eq!(import(&file, "other"), Err(TransferError::WrongPassword));
    }

    #[test]
    fn file_without_check_value_is_invalid() {
        assert!(matches!(import("[host 1]\nname = x\n", "pw"), Err(TransferError::InvalidFile(_))));
    }

    #[test]
    fn export_file_stores_no_plain_password() {
        let file = export(&sample_hosts(), "export-pw");
        assert!(!file.contains("p@ss"));
        assert!(file.starts_with("[gcm]\n"));
    }
}

#[cfg(test)]
mod python_compat {
    use super::*;

    #[test]
    fn imports_a_file_exported_by_the_original_python_code() {
        let text = include_str!("../tests/data/export_from_python.ini");
        let hosts = import(text, "exp0rt-pw").unwrap();
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].name, "web");
        assert_eq!(hosts[0].password, "p@ss ünï");
        assert_eq!(hosts[0].commands, "cd /tmp\nls");
        assert_eq!(hosts[1].kind, "telnet");
        assert_eq!(hosts[1].password, "");
        assert_eq!(import(text, "bad"), Err(TransferError::WrongPassword));
    }
}
