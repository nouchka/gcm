//! Per-project configuration loaded from `.gcm.conf` in the directory where
//! `gcm-tui` was started.

use crate::config::Config;
use crate::hosts::{join_group, normalize_group};

/// File read from the launch directory.
pub const FILE_NAME: &str = ".gcm.conf";
/// Group under which the connections of that file are shown in the sidebar.
pub const ROOT_GROUP: &str = "local";

/// Adds the connections and group settings of a local configuration to the
/// user's configuration, under the top-level `local` group.
pub fn merge(config: &mut Config, local: Config) {
    for mut host in local.hosts {
        let group = normalize_group(&host.group);
        host.group = if group.is_empty() {
            ROOT_GROUP.to_owned()
        } else {
            join_group(ROOT_GROUP, &group)
        };
        config.hosts.push(host);
    }
    for mut group in local.groups {
        let path = normalize_group(&group.path);
        if !path.is_empty() {
            group.path = join_group(ROOT_GROUP, &path);
            config.groups.push(group);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GroupSettings, Host};
    use crate::hosts::NodeKind;

    fn host(name: &str, group: &str) -> Host {
        Host { name: name.into(), group: group.into(), ..Host::default() }
    }

    #[test]
    fn local_connections_and_groups_are_under_the_local_root() {
        let mut config = Config::default();
        config.hosts.push(host("server", "home/vm"));
        let mut local = Config::default();
        let mut build = host("build", "build");
        build.kind = crate::session::LOCAL_KIND.into();
        build.commands = "make build".into();
        local.hosts.push(build);
        local.groups.push(GroupSettings { path: "build".into(), ..GroupSettings::default() });

        merge(&mut config, local);

        assert_eq!(config.hosts[0].group, "home/vm");
        assert_eq!(config.hosts[1].group, "local/build");
        assert_eq!(config.groups[0].path, "local/build");
        let rows = config.tree_rows();
        let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["home", "vm", "server", "local", "build", "build"]);
        assert_eq!(rows[5].kind, NodeKind::Host(1));
    }

    #[test]
    fn a_local_connection_without_a_group_sits_at_the_local_root() {
        let mut config = Config::default();
        let mut local = Config::default();
        local.hosts.push(host("shell", ""));
        merge(&mut config, local);
        assert_eq!(config.hosts[0].group, "local");
        let labels: Vec<String> = config.tree_rows().into_iter().map(|row| row.label).collect();
        assert_eq!(labels, ["local", "shell"]);
    }
}
