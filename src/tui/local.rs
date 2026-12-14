//! Per-project configuration loaded from `.gcm.conf` in the directory where
//! `gcm-tui` was started.

use std::path::Path;

/// File read from the launch directory.
pub const FILE_NAME: &str = ".gcm.conf";

/// Name of the launch folder, used as the title of its sidebar section.
pub fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_name_is_the_last_part_of_the_launch_directory() {
        assert_eq!(folder_name(Path::new("/home/me/project")), "project");
        assert_eq!(folder_name(Path::new("/")), "/");
    }
}
