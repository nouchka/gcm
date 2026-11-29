//! Operations on the saved connections of a [`Config`]: groups, validation,
//! add / update / remove / duplicate.

use std::fmt;

use crate::config::{Config, GroupSettings, Host};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    EmptyName,
    EmptyAddress,
    InvalidPort(String),
    InvalidKind(String),
    NoSuchHost(usize),
    EmptyGroupName,
    /// A value that would be read as a command-line option by ssh or telnet.
    LeadingDash(&'static str),
    /// A tunnel that is not `[bind:]port:host:hostport` or `port:*:*`.
    InvalidTunnel(String),
    /// Dropping a group onto itself or onto one of its own subgroups.
    GroupIntoItself,
    /// A group without any connection.
    NoSuchGroup(String),
    /// A group name that is empty or contains "/".
    InvalidGroupName(String),
    /// Renaming a group to the name of one that exists.
    GroupExists(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostError::EmptyName => write!(f, "the connection needs a name"),
            HostError::EmptyAddress => write!(f, "the connection needs an address"),
            HostError::InvalidPort(p) => write!(f, "invalid port '{p}' (expected 1-65535)"),
            HostError::InvalidKind(k) => write!(f, "invalid type '{k}' (expected ssh or telnet)"),
            HostError::NoSuchHost(i) => write!(f, "no connection at index {i}"),
            HostError::EmptyGroupName => write!(f, "group name cannot be empty"),
            HostError::LeadingDash(field) => write!(f, "the {field} cannot start with '-'"),
            HostError::InvalidTunnel(t) => write!(f, "invalid tunnel '{t}' (use [bind:]port:host:hostport or port:*:*)"),
            HostError::GroupIntoItself => write!(f, "a group cannot be moved into itself"),
            HostError::NoSuchGroup(g) => write!(f, "no group '{g}'"),
            HostError::InvalidGroupName(n) => write!(f, "invalid group name '{n}' (it cannot be empty or contain '/')"),
            HostError::GroupExists(g) => write!(f, "the group '{g}' already exists"),
        }
    }
}

impl std::error::Error for HostError {}

/// Checks the fields of one connection. Returns every problem found.
pub fn validate(host: &Host) -> Vec<HostError> {
    let mut errors = Vec::new();
    if host.name.trim().is_empty() {
        errors.push(HostError::EmptyName);
    }
    if host.host.trim().is_empty() {
        errors.push(HostError::EmptyAddress);
    }
    if host.host.starts_with('-') {
        errors.push(HostError::LeadingDash("host"));
    }
    if host.user.starts_with('-') {
        errors.push(HostError::LeadingDash("user"));
    }
    for t in host.tunnel.iter().filter(|t| !t.is_empty()) {
        if !is_valid_tunnel(t) {
            errors.push(HostError::InvalidTunnel(t.clone()));
        }
    }
    match host.port.trim().parse::<u32>() {
        Ok(p) if (1..=65535).contains(&p) => {}
        _ => errors.push(HostError::InvalidPort(host.port.clone())),
    }
    if host.kind != "ssh" && host.kind != "telnet" {
        errors.push(HostError::InvalidKind(host.kind.clone()));
    }
    errors
}

/// Accepts `[bind:]port:host:hostport` (local forward) and `port:*:*`
/// (dynamic forward). Every field must be non-empty and must not look like an option.
pub fn is_valid_tunnel(spec: &str) -> bool {
    let fields: Vec<&str> = match spec.strip_suffix(":*:*") {
        Some(port) => vec![port],
        None => spec.split(':').collect(),
    };
    let dynamic = spec.ends_with(":*:*");
    let ok_count = dynamic && fields.len() == 1 || !dynamic && (fields.len() == 3 || fields.len() == 4);
    ok_count
        && fields.iter().all(|f| {
            !f.is_empty() && !f.starts_with('-') && !f.chars().any(|c| c.is_whitespace() || c == ',')
        })
}

impl Config {
    /// Distinct group names, in the order they first appear. The empty name
    /// is the top level (no group).
    pub fn groups(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for h in &self.hosts {
            if !seen.contains(&h.group) {
                seen.push(h.group.clone());
            }
        }
        seen
    }

    /// Indexes (into `self.hosts`) of the connections in `group`.
    pub fn hosts_in_group(&self, group: &str) -> Vec<usize> {
        self.hosts
            .iter()
            .enumerate()
            .filter(|(_, h)| h.group == group)
            .map(|(i, _)| i)
            .collect()
    }

    /// The path of the group called `name`: the exact path, else the only one that
    /// differs by case only. None when there is no such group, or two match.
    pub fn find_group(&self, name: &str) -> Option<String> {
        let name = normalize_group(name);
        let paths: Vec<String> =
            self.tree_rows().into_iter().filter(|r| r.kind == NodeKind::Group).map(|r| r.path).collect();
        if paths.contains(&name) {
            return Some(name);
        }
        let mut similar = paths.into_iter().filter(|p| p.to_lowercase() == name.to_lowercase());
        similar.next().filter(|_| similar.next().is_none())
    }

    /// Indexes of the connections in `group` and in its subgroups, in file order.
    pub fn hosts_under_group(&self, group: &str) -> Vec<usize> {
        let group = normalize_group(group);
        (0..self.hosts.len())
            .filter(|&i| is_same_or_inside(&normalize_group(&self.hosts[i].group), &group))
            .collect()
    }

    /// Adds a connection after validating it. Returns its index.
    pub fn add_host(&mut self, host: Host) -> Result<usize, Vec<HostError>> {
        let errors = validate(&host);
        if !errors.is_empty() {
            return Err(errors);
        }
        self.hosts.push(host);
        Ok(self.hosts.len() - 1)
    }

    /// Replaces the connection at `index` after validating it.
    pub fn update_host(&mut self, index: usize, host: Host) -> Result<(), Vec<HostError>> {
        if index >= self.hosts.len() {
            return Err(vec![HostError::NoSuchHost(index)]);
        }
        let errors = validate(&host);
        if !errors.is_empty() {
            return Err(errors);
        }
        self.hosts[index] = host;
        Ok(())
    }

    /// Removes and returns the connection at `index`.
    pub fn remove_host(&mut self, index: usize) -> Result<Host, HostError> {
        if index >= self.hosts.len() {
            return Err(HostError::NoSuchHost(index));
        }
        Ok(self.hosts.remove(index))
    }

    /// Copies the connection at `index` right after itself, with " (copy)"
    /// appended to its name. Returns the index of the copy.
    pub fn duplicate_host(&mut self, index: usize) -> Result<usize, HostError> {
        let original = self
            .hosts
            .get(index)
            .ok_or(HostError::NoSuchHost(index))?
            .clone();
        let copy = Host {
            name: format!("{} (copy)", original.name),
            ..original
        };
        self.hosts.insert(index + 1, copy);
        Ok(index + 1)
    }

    /// Copies the group `path` with its subgroups and connections, as a sibling named
    /// "<name> (copy)" ("(copy 2)", ... when taken). The copies come right after the
    /// last connection of the original group. Returns the path of the new group and
    /// the number of connections copied.
    pub fn duplicate_group(&mut self, path: &str) -> Result<(String, usize), HostError> {
        let path = normalize_group(path);
        if path.is_empty() {
            return Err(HostError::EmptyGroupName);
        }
        let originals: Vec<usize> = (0..self.hosts.len())
            .filter(|&i| is_same_or_inside(&normalize_group(&self.hosts[i].group), &path))
            .collect();
        let Some(&last) = originals.last() else {
            return Err(HostError::NoSuchGroup(path));
        };
        let (parent, leaf) = path.rsplit_once('/').unwrap_or(("", &path));
        let taken = |candidate: &str| {
            self.hosts.iter().any(|h| is_same_or_inside(&normalize_group(&h.group), candidate))
        };
        let mut target = join_group(parent, &format!("{leaf} (copy)"));
        let mut n = 2;
        while taken(&target) {
            target = join_group(parent, &format!("{leaf} (copy {n})"));
            n += 1;
        }
        let copies: Vec<Host> = originals
            .iter()
            .map(|&i| {
                let mut h = self.hosts[i].clone();
                h.group = replace_prefix(&normalize_group(&h.group), &path, &target).unwrap_or_default();
                h
            })
            .collect();
        let count = copies.len();
        self.hosts.splice(last + 1..last + 1, copies);
        let settings: Vec<GroupSettings> = self
            .groups
            .iter()
            .filter_map(|g| {
                let moved = replace_prefix(&g.path, &path, &target)?;
                Some(GroupSettings { path: moved, ..g.clone() })
            })
            .collect();
        self.groups.extend(settings);
        Ok((target, count))
    }

    /// Colors set on `path` or on its nearest parent group that sets both:
    /// (text, background). None when no group does.
    pub fn group_colors(&self, path: &str) -> Option<(String, String)> {
        let path = normalize_group(path);
        self.groups
            .iter()
            .filter(|g| !g.font_color.is_empty() && !g.back_color.is_empty())
            .filter(|g| is_same_or_inside(&path, &g.path))
            .max_by_key(|g| g.path.len())
            .map(|g| (g.font_color.clone(), g.back_color.clone()))
    }

    /// The colors set on the group `path` itself, ("", "") when none.
    pub fn own_group_colors(&self, path: &str) -> (String, String) {
        let path = normalize_group(path);
        self.groups
            .iter()
            .find(|g| g.path == path)
            .map(|g| (g.font_color.clone(), g.back_color.clone()))
            .unwrap_or_default()
    }

    /// Sets the colors of the group `path` (empty strings remove them).
    pub fn set_group_colors(&mut self, path: &str, font: &str, back: &str) -> Result<(), HostError> {
        let path = normalize_group(path);
        if path.is_empty() {
            return Err(HostError::EmptyGroupName);
        }
        match self.groups.iter_mut().find(|g| g.path == path) {
            Some(g) => {
                g.font_color = font.to_owned();
                g.back_color = back.to_owned();
            }
            None => self.groups.push(GroupSettings { path, font_color: font.to_owned(), back_color: back.to_owned(), ..GroupSettings::default() }),
        }
        self.groups.retain(|g| !g.is_empty());
        Ok(())
    }

    /// The variables a connection of group `path` sees: those of its parent groups,
    /// then its own; a deeper group overrides a value of a parent.
    pub fn group_variables(&self, path: &str) -> Vec<(String, String)> {
        let path = normalize_group(path);
        let mut chain: Vec<&GroupSettings> =
            self.groups.iter().filter(|g| is_same_or_inside(&path, &g.path) && !g.variables.is_empty()).collect();
        chain.sort_by_key(|g| g.path.len());
        let mut merged: Vec<(String, String)> = Vec::new();
        for (name, value) in chain.iter().flat_map(|g| g.variables.iter()) {
            match merged.iter_mut().find(|(n, _)| n == name) {
                Some(entry) => entry.1 = value.clone(),
                None => merged.push((name.clone(), value.clone())),
            }
        }
        merged
    }

    /// The variables set on the group `path` itself.
    pub fn own_group_variables(&self, path: &str) -> Vec<(String, String)> {
        let path = normalize_group(path);
        self.groups.iter().find(|g| g.path == path).map(|g| g.variables.clone()).unwrap_or_default()
    }

    /// Sets the variables of the group `path` (an empty list removes them).
    pub fn set_group_variables(&mut self, path: &str, variables: Vec<(String, String)>) -> Result<(), HostError> {
        let path = normalize_group(path);
        if path.is_empty() {
            return Err(HostError::EmptyGroupName);
        }
        match self.groups.iter_mut().find(|g| g.path == path) {
            Some(g) => g.variables = variables,
            None => self.groups.push(GroupSettings { path, variables, ..GroupSettings::default() }),
        }
        self.groups.retain(|g| !g.is_empty());
        Ok(())
    }

    /// The connection as it is run: `${NAME}` replaced by the variables of its group
    /// in the fields that go to ssh, telnet and the remote shell. The password is
    /// left alone: it may well contain "${".
    pub fn expanded_host(&self, host: &Host) -> Host {
        let vars = self.group_variables(&host.group);
        if vars.is_empty() {
            return host.clone();
        }
        let x = |s: &str| expand_variables(s, &vars);
        Host {
            host: x(&host.host),
            user: x(&host.user),
            port: x(&host.port),
            private_key: x(&host.private_key),
            tunnel: host.tunnel.iter().map(|t| x(t)).collect(),
            commands: x(&host.commands),
            extra_params: x(&host.extra_params),
            ..host.clone()
        }
    }

    /// Moves every connection of group `old` into group `new`.
    pub fn rename_group(&mut self, old: &str, new: &str) -> Result<usize, HostError> {
        let new = new.trim();
        if new.is_empty() {
            return Err(HostError::EmptyGroupName);
        }
        let mut changed = 0;
        for h in self.hosts.iter_mut().filter(|h| h.group == old) {
            h.group = new.to_owned();
            changed += 1;
        }
        for g in self.groups.iter_mut().filter(|g| g.path == old) {
            g.path = new.to_owned();
        }
        Ok(changed)
    }

    /// Puts the connection at `index` in `group` (empty for the top level).
    /// The order of the connections does not change.
    pub fn move_host(&mut self, index: usize, group: &str) -> Result<(), HostError> {
        let host = self.hosts.get_mut(index).ok_or(HostError::NoSuchHost(index))?;
        host.group = normalize_group(group);
        Ok(())
    }

    /// Moves the group `path`, with its subgroups and connections, under the
    /// group `new_parent` (empty for the top level). Returns how many
    /// connections changed group. A group cannot go into itself or into one
    /// of its own subgroups. The collapsed state of the moved groups follows.
    pub fn move_group(&mut self, path: &str, new_parent: &str) -> Result<usize, HostError> {
        let path = normalize_group(path);
        let parent = normalize_group(new_parent);
        if path.is_empty() {
            return Err(HostError::EmptyGroupName);
        }
        if is_same_or_inside(&parent, &path) {
            return Err(HostError::GroupIntoItself);
        }
        let leaf = path.rsplit('/').next().unwrap_or(&path);
        let target = join_group(&parent, leaf);
        if target == path {
            return Ok(0);
        }
        Ok(self.retarget_group(&path, &target))
    }

    /// Gives the group `path` a new last segment `new_name`, keeping its parent:
    /// "prod/web" renamed "front" becomes "prod/front", subgroups, connections,
    /// settings and folded state included. Returns the new path. Refuses a name
    /// that is empty, has a "/" or is already taken by a sibling.
    pub fn rename_group_leaf(&mut self, path: &str, new_name: &str) -> Result<String, HostError> {
        let path = normalize_group(path);
        if path.is_empty() {
            return Err(HostError::EmptyGroupName);
        }
        let new_name = new_name.trim();
        if new_name.is_empty() || new_name.contains('/') {
            return Err(HostError::InvalidGroupName(new_name.to_owned()));
        }
        let parent = path.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
        let target = join_group(parent, new_name);
        if target == path {
            return Ok(path);
        }
        let taken = self.hosts.iter().any(|h| is_same_or_inside(&normalize_group(&h.group), &target))
            || self.groups.iter().any(|g| is_same_or_inside(&g.path, &target));
        if taken {
            return Err(HostError::GroupExists(target));
        }
        self.retarget_group(&path, &target);
        Ok(target)
    }

    /// Removes the group `path` with its subgroups, their connections and settings.
    /// Returns how many connections were removed.
    pub fn delete_group(&mut self, path: &str) -> Result<usize, HostError> {
        let path = normalize_group(path);
        if path.is_empty() {
            return Err(HostError::EmptyGroupName);
        }
        let before = self.hosts.len();
        self.hosts.retain(|h| !is_same_or_inside(&normalize_group(&h.group), &path));
        let removed = before - self.hosts.len();
        let had_settings = self.groups.iter().any(|g| is_same_or_inside(&g.path, &path));
        if removed == 0 && !had_settings {
            return Err(HostError::NoSuchGroup(path));
        }
        self.groups.retain(|g| !is_same_or_inside(&g.path, &path));
        self.window.collapsed_folders.retain(|f| !is_same_or_inside(&normalize_group(f), &path));
        Ok(removed)
    }

    /// Rewrites the path `path` (and what is under it) as `target` in the
    /// connections, the settings of groups and the folded groups.
    fn retarget_group(&mut self, path: &str, target: &str) -> usize {
        let mut changed = 0;
        for h in &mut self.hosts {
            if let Some(moved) = replace_prefix(&normalize_group(&h.group), path, target) {
                h.group = moved;
                changed += 1;
            }
        }
        for folded in &mut self.window.collapsed_folders {
            if let Some(moved) = replace_prefix(&normalize_group(folded), path, target) {
                *folded = moved;
            }
        }
        for g in &mut self.groups {
            if let Some(moved) = replace_prefix(&g.path, path, target) {
                g.path = moved;
            }
        }
        changed
    }
}

/// True for a name made of letters, digits and "_" that does not start with a digit.
pub fn is_valid_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Replaces every `${NAME}` that `vars` defines; other text, including unknown names, is kept.
pub fn expand_variables(text: &str, vars: &[(String, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => match vars.iter().find(|(n, _)| n == &after[..end]) {
                Some((_, value)) => {
                    out.push_str(value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push_str("${");
                    rest = after;
                }
            },
            None => {
                out.push_str("${");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Reads the text of the variables editor: one `NAME=value` per line, blank lines
/// and lines starting with `#` ignored. A later line overrides an earlier one.
pub fn parse_variables(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut vars: Vec<(String, String)> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (name, value) = line.split_once('=').ok_or_else(|| line.to_owned())?;
        let name = name.trim();
        if !is_valid_variable_name(name) {
            return Err(line.to_owned());
        }
        match vars.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 = value.trim().to_owned(),
            None => vars.push((name.to_owned(), value.trim().to_owned())),
        }
    }
    Ok(vars)
}

/// Group path without empty segments: "a//b/" becomes "a/b".
pub fn normalize_group(group: &str) -> String {
    group
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// `parent` and `leaf` joined as a group path; either may be empty.
pub fn join_group(parent: &str, leaf: &str) -> String {
    if parent.is_empty() {
        leaf.to_owned()
    } else {
        format!("{parent}/{leaf}")
    }
}

/// True when `group` is `ancestor` or one of its subgroups. The top level
/// (empty `ancestor`) holds every group.
pub fn is_same_or_inside(group: &str, ancestor: &str) -> bool {
    ancestor.is_empty()
        || group == ancestor
        || group.strip_prefix(ancestor).is_some_and(|rest| rest.starts_with('/'))
}

/// Replaces the leading group path `from` of `group` by `to`; None when
/// `group` is neither `from` nor inside it.
fn replace_prefix(group: &str, from: &str, to: &str) -> Option<String> {
    if group == from {
        Some(to.to_owned())
    } else {
        group
            .strip_prefix(from)
            .filter(|rest| rest.starts_with('/'))
            .map(|rest| format!("{to}{rest}"))
    }
}

/// What a row of the connection tree is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    /// A group; `TreeRow::path` is its full path.
    Group,
    /// A connection (index into `Config::hosts`); `TreeRow::path` is its group.
    Host(usize),
}

/// One visible-if-not-folded row of the tree, in display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    pub kind: NodeKind,
    pub path: String,
    pub depth: usize,
    /// Group name without its parents, or the connection name.
    pub label: String,
    /// Connections inside the group, subgroups included (0 for a connection).
    pub count: usize,
}

impl Config {
    /// The connections as a tree: for each level the groups first (in the
    /// order they first appear in the file), then the connections.
    pub fn tree_rows(&self) -> Vec<TreeRow> {
        let groups: Vec<String> = self.hosts.iter().map(|h| normalize_group(&h.group)).collect();
        let mut rows = Vec::new();
        self.push_level("", 0, &groups, &mut rows);
        rows
    }

    fn push_level(&self, parent: &str, depth: usize, groups: &[String], rows: &mut Vec<TreeRow>) {
        let mut children: Vec<String> = Vec::new();
        for g in groups.iter().filter(|g| !g.is_empty() && is_same_or_inside(g, parent) && g.as_str() != parent) {
            let rest = if parent.is_empty() { g.as_str() } else { &g[parent.len() + 1..] };
            let child = join_group(parent, rest.split('/').next().unwrap_or(rest));
            if !children.contains(&child) {
                children.push(child);
            }
        }
        for child in children {
            let count = groups.iter().filter(|g| is_same_or_inside(g, &child)).count();
            let label = child.rsplit('/').next().unwrap_or(&child).to_owned();
            rows.push(TreeRow { kind: NodeKind::Group, path: child.clone(), depth, label, count });
            self.push_level(&child, depth + 1, groups, rows);
        }
        for (i, g) in groups.iter().enumerate().filter(|(_, g)| g.as_str() == parent) {
            rows.push(TreeRow {
                kind: NodeKind::Host(i),
                path: g.clone(),
                depth,
                label: self.hosts[i].name.clone(),
                count: 0,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(name: &str, group: &str) -> Host {
        Host {
            name: name.to_owned(),
            host: "10.0.0.1".to_owned(),
            group: group.to_owned(),
            ..Host::default()
        }
    }

    #[test]
    fn default_host_matches_original_defaults() {
        let h = Host::default();
        assert_eq!(h.port, "22");
        assert_eq!(h.kind, "ssh");
        assert_eq!(h.backspace_key, crate::config::ERASE_BINDING_AUTO);
    }

    #[test]
    fn groups_keep_first_appearance_order() {
        let mut c = Config::default();
        c.add_host(host("a", "prod")).unwrap();
        c.add_host(host("b", "")).unwrap();
        c.add_host(host("c", "prod")).unwrap();
        c.add_host(host("d", "labo")).unwrap();
        assert_eq!(c.groups(), vec!["prod", "", "labo"]);
        assert_eq!(c.hosts_in_group("prod"), vec![0, 2]);
    }

    #[test]
    fn validation_reports_every_problem() {
        let bad = Host {
            name: " ".into(),
            host: "".into(),
            port: "70000".into(),
            kind: "ftp".into(),
            ..Host::default()
        };
        let errs = validate(&bad);
        assert_eq!(errs.len(), 4);
        assert!(errs.contains(&HostError::EmptyName));
        assert!(errs.contains(&HostError::EmptyAddress));
        assert!(errs.contains(&HostError::InvalidKind("ftp".into())));
    }

    #[test]
    fn values_starting_with_dash_are_rejected() {
        let h = Host { host: "-oProxyCommand=x".into(), user: "-x".into(), ..host("a", "") };
        let errs = validate(&h);
        assert!(errs.contains(&HostError::LeadingDash("host")));
        assert!(errs.contains(&HostError::LeadingDash("user")));
    }

    #[test]
    fn tunnel_formats() {
        assert!(is_valid_tunnel("8080:localhost:80"));
        assert!(is_valid_tunnel("127.0.0.1:8080:db:5432"));
        assert!(is_valid_tunnel("1080:*:*"));
        assert!(!is_valid_tunnel("8080"));
        assert!(!is_valid_tunnel("8080::80"));
        assert!(!is_valid_tunnel("-oProxy:1:2:3"));
        assert!(!is_valid_tunnel("1:2:3 4"));
    }

    #[test]
    fn invalid_host_is_not_added() {
        let mut c = Config::default();
        assert!(c.add_host(Host::default()).is_err());
        assert!(c.hosts.is_empty());
    }

    #[test]
    fn update_remove_and_duplicate() {
        let mut c = Config::default();
        let i = c.add_host(host("web", "prod")).unwrap();
        c.update_host(i, host("web2", "prod")).unwrap();
        assert_eq!(c.hosts[0].name, "web2");
        assert_eq!(c.update_host(9, host("x", "")), Err(vec![HostError::NoSuchHost(9)]));

        let copy = c.duplicate_host(0).unwrap();
        assert_eq!(copy, 1);
        assert_eq!(c.hosts[1].name, "web2 (copy)");
        assert_eq!(c.hosts[1].group, "prod");

        let removed = c.remove_host(0).unwrap();
        assert_eq!(removed.name, "web2");
        assert_eq!(c.hosts.len(), 1);
    }

    #[test]
    fn duplicate_group_copies_subgroups_after_the_original() {
        let mut c = Config::default();
        c.add_host(host("web1", "prod/web")).unwrap();
        c.add_host(host("bastion", "prod")).unwrap();
        c.add_host(host("lone", "")).unwrap();
        let (target, count) = c.duplicate_group("prod").unwrap();
        assert_eq!((target.as_str(), count), ("prod (copy)", 2));
        let groups: Vec<_> = c.hosts.iter().map(|h| (h.name.as_str(), h.group.as_str())).collect();
        assert_eq!(
            groups,
            [("web1", "prod/web"), ("bastion", "prod"), ("web1", "prod (copy)/web"), ("bastion", "prod (copy)"), ("lone", "")]
        );
        // A second copy does not collide with the first.
        assert_eq!(c.duplicate_group("prod").unwrap().0, "prod (copy 2)");
        // A subgroup is copied next to itself.
        assert_eq!(c.duplicate_group("prod/web").unwrap().0, "prod/web (copy)");
        assert_eq!(c.duplicate_group("nope"), Err(HostError::NoSuchGroup("nope".into())));
        assert_eq!(c.duplicate_group(" / "), Err(HostError::EmptyGroupName));
    }

    #[test]
    fn group_colors_are_inherited_and_follow_the_group() {
        let mut c = Config::default();
        c.add_host(host("web1", "prod/web")).unwrap();
        c.add_host(host("db1", "prod/db")).unwrap();
        c.set_group_colors("prod", "#ffffff", "#400000").unwrap();
        c.set_group_colors("prod/db", "#000000", "#00ff00").unwrap();
        assert_eq!(c.group_colors("prod/web"), Some(("#ffffff".into(), "#400000".into())));
        assert_eq!(c.group_colors("prod/db"), Some(("#000000".into(), "#00ff00".into())));
        assert_eq!(c.group_colors("other"), None);
        assert_eq!(c.group_colors(""), None);

        c.move_group("prod/db", "").unwrap();
        assert_eq!(c.group_colors("db"), Some(("#000000".into(), "#00ff00".into())));
        assert_eq!(c.group_colors("prod/db"), Some(("#ffffff".into(), "#400000".into())), "the old path falls back on prod");

        let (copy, _) = c.duplicate_group("prod").unwrap();
        assert_eq!(c.group_colors(&format!("{copy}/web")), Some(("#ffffff".into(), "#400000".into())));

        c.set_group_colors("prod", "", "").unwrap();
        assert_eq!(c.group_colors("prod"), None);
        assert_eq!(c.own_group_colors("db"), ("#000000".into(), "#00ff00".into()));
    }

    #[test]
    fn variables_expand_in_the_connection_fields() {
        let v = |n: &str, val: &str| (n.to_owned(), val.to_owned());
        let vars = vec![v("DOMAIN", "example.org"), v("USER", "bob")];
        assert_eq!(expand_variables("web1.${DOMAIN}", &vars), "web1.example.org");
        assert_eq!(expand_variables("${USER}@${DOMAIN}", &vars), "bob@example.org");
        assert_eq!(expand_variables("${UNKNOWN} ${DOMAIN", &vars), "${UNKNOWN} ${DOMAIN");
        assert_eq!(expand_variables("$DOMAIN {DOMAIN}", &vars), "$DOMAIN {DOMAIN}");
        assert_eq!(expand_variables("é${USER}é", &vars), "ébobé");

        let mut c = Config::default();
        let mut h = host("web", "prod/web");
        h.host = "web.${DOMAIN}".into();
        h.user = "${USER}".into();
        h.password = "${USER}".into();
        h.commands = "cd /srv/${DOMAIN}".into();
        c.add_host(h.clone()).unwrap();
        c.set_group_variables("prod", vec![v("DOMAIN", "example.org"), v("USER", "alice")]).unwrap();
        c.set_group_variables("prod/web", vec![v("USER", "bob")]).unwrap();
        let e = c.expanded_host(&h);
        assert_eq!((e.host.as_str(), e.user.as_str()), ("web.example.org", "bob"));
        assert_eq!(e.commands, "cd /srv/example.org");
        assert_eq!(e.password, "${USER}", "the password is never expanded");
        // Outside the group nothing changes.
        h.group = "other".into();
        assert_eq!(c.expanded_host(&h), h);
    }

    #[test]
    fn variables_text_is_parsed_strictly() {
        let v = parse_variables("# comment\nA = 1\n\nB=x=y\nA=2").unwrap();
        assert_eq!(v, vec![("A".to_owned(), "2".to_owned()), ("B".to_owned(), "x=y".to_owned())]);
        assert_eq!(parse_variables("no equal sign"), Err("no equal sign".to_owned()));
        assert_eq!(parse_variables("1bad=x"), Err("1bad=x".to_owned()));
        assert_eq!(parse_variables("a b=x"), Err("a b=x".to_owned()));
        assert_eq!(parse_variables("").unwrap(), vec![]);
    }

    #[test]
    fn rename_group_leaf_keeps_the_parent_and_what_is_inside() {
        let mut c = Config::default();
        c.add_host(host("web1", "prod/web")).unwrap();
        c.add_host(host("w2", "prod/web/eu")).unwrap();
        c.add_host(host("db1", "prod/db")).unwrap();
        c.set_group_colors("prod/web", "#ffffff", "#400000").unwrap();
        c.window.collapsed_folders = vec!["prod/web".into()];

        assert_eq!(c.rename_group_leaf("prod/web", " front ").unwrap(), "prod/front");
        let groups: Vec<_> = c.hosts.iter().map(|h| h.group.as_str()).collect();
        assert_eq!(groups, ["prod/front", "prod/front/eu", "prod/db"]);
        assert_eq!(c.group_colors("prod/front/eu"), Some(("#ffffff".into(), "#400000".into())));
        assert_eq!(c.window.collapsed_folders, vec!["prod/front".to_owned()]);

        assert_eq!(c.rename_group_leaf("prod/front", "front").unwrap(), "prod/front", "same name is a no-op");
        assert_eq!(c.rename_group_leaf("prod/front", "db"), Err(HostError::GroupExists("prod/db".into())));
        assert_eq!(c.rename_group_leaf("prod/front", "a/b"), Err(HostError::InvalidGroupName("a/b".into())));
        assert_eq!(c.rename_group_leaf("prod/front", "  "), Err(HostError::InvalidGroupName(String::new())));
        // A top-level group keeps the top level.
        assert_eq!(c.rename_group_leaf("prod", "live").unwrap(), "live");
        assert_eq!(c.hosts[2].group, "live/db");
    }

    #[test]
    fn delete_group_removes_subgroups_connections_and_settings() {
        let mut c = Config::default();
        c.add_host(host("web1", "prod/web")).unwrap();
        c.add_host(host("bastion", "prod")).unwrap();
        c.add_host(host("lone", "")).unwrap();
        c.add_host(host("prodigy", "production")).unwrap();
        c.set_group_colors("prod", "#ffffff", "#400000").unwrap();
        c.window.collapsed_folders = vec!["prod/web".into(), "production".into()];

        assert_eq!(c.delete_group("prod").unwrap(), 2);
        let names: Vec<_> = c.hosts.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["lone", "prodigy"], "a group with a similar name stays");
        assert!(c.groups.is_empty());
        assert_eq!(c.window.collapsed_folders, vec!["production".to_owned()]);
        assert_eq!(c.delete_group("prod"), Err(HostError::NoSuchGroup("prod".into())));
        assert_eq!(c.delete_group(""), Err(HostError::EmptyGroupName));
    }

    #[test]
    fn hosts_under_group_include_subgroups_but_not_lookalikes() {
        let mut c = Config::default();
        c.add_host(host("web1", "prod/web")).unwrap();
        c.add_host(host("bastion", "prod")).unwrap();
        c.add_host(host("other", "production")).unwrap();
        c.add_host(host("lone", "")).unwrap();
        assert_eq!(c.hosts_under_group("prod"), vec![0, 1]);
        assert_eq!(c.hosts_under_group("prod/web"), vec![0]);
        assert_eq!(c.hosts_under_group("nope"), Vec::<usize>::new());
    }

    #[test]
    fn find_group_by_path_then_by_case() {
        let mut c = Config::default();
        c.add_host(host("web1", "prod/web")).unwrap();
        c.add_host(host("a", "Staging")).unwrap();
        c.add_host(host("b", "staging/eu")).unwrap();
        assert_eq!(c.find_group("prod"), Some("prod".into()));
        assert_eq!(c.find_group(" prod//web/ "), Some("prod/web".into()));
        assert_eq!(c.find_group("PROD/Web"), Some("prod/web".into()));
        assert_eq!(c.find_group("staging"), Some("staging".into()), "the exact path wins");
        assert_eq!(c.find_group("STAGING"), None, "Staging and staging both match: ambiguous");
        assert_eq!(c.find_group("Staging"), Some("Staging".into()));
        assert_eq!(c.find_group("nope"), None);
        assert_eq!(c.find_group(""), None);
    }

    #[test]
    fn rename_group_moves_its_hosts() {
        let mut c = Config::default();
        c.add_host(host("a", "old")).unwrap();
        c.add_host(host("b", "other")).unwrap();
        c.add_host(host("c", "old")).unwrap();
        assert_eq!(c.rename_group("old", "new").unwrap(), 2);
        assert_eq!(c.groups(), vec!["new", "other"]);
        assert_eq!(c.rename_group("new", "  ").unwrap_err(), HostError::EmptyGroupName);
    }

    fn sample() -> Config {
        let mut c = Config::default();
        c.add_host(host("web1", "prod/web")).unwrap();
        c.add_host(host("db1", "prod/db")).unwrap();
        c.add_host(host("lone", "")).unwrap();
        c.add_host(host("bastion", "prod")).unwrap();
        c.add_host(host("lab1", "labo")).unwrap();
        c
    }

    fn summary(c: &Config) -> Vec<String> {
        c.tree_rows()
            .iter()
            .map(|r| format!("{}{}{}", "  ".repeat(r.depth), r.label, if r.kind == NodeKind::Group { "/" } else { "" }))
            .collect()
    }

    #[test]
    fn tree_lists_groups_before_connections_at_each_level() {
        assert_eq!(
            summary(&sample()),
            vec!["prod/", "  web/", "    web1", "  db/", "    db1", "  bastion", "labo/", "  lab1", "lone"]
        );
        let rows = sample().tree_rows();
        assert_eq!(rows[0].count, 3, "prod holds web1, db1 and bastion");
        assert_eq!(rows[0].path, "prod");
        assert_eq!(rows[1].path, "prod/web");
    }

    #[test]
    fn odd_group_spellings_are_read_as_the_same_group() {
        let mut c = Config::default();
        c.add_host(host("a", "/prod//web/")).unwrap();
        c.add_host(host("b", "prod/web")).unwrap();
        assert_eq!(summary(&c), vec!["prod/", "  web/", "    a", "    b"]);
    }

    #[test]
    fn move_host_changes_only_its_group() {
        let mut c = sample();
        c.move_host(2, "labo").unwrap();
        assert_eq!(c.hosts[2].group, "labo");
        assert_eq!(c.hosts[2].name, "lone");
        c.move_host(2, "").unwrap();
        assert_eq!(c.hosts[2].group, "");
        assert_eq!(c.move_host(99, "x"), Err(HostError::NoSuchHost(99)));
    }

    #[test]
    fn move_group_carries_subgroups_and_hosts() {
        let mut c = sample();
        c.window.collapsed_folders = vec!["prod/db".into(), "labo".into()];
        assert_eq!(c.move_group("prod", "labo").unwrap(), 3);
        assert_eq!(c.hosts[0].group, "labo/prod/web");
        assert_eq!(c.hosts[1].group, "labo/prod/db");
        assert_eq!(c.hosts[3].group, "labo/prod");
        assert_eq!(c.hosts[4].group, "labo", "an unrelated host stays");
        assert_eq!(c.window.collapsed_folders, vec!["labo/prod/db", "labo"]);
    }

    #[test]
    fn move_group_to_top_level_and_back_is_neutral() {
        let mut c = sample();
        assert_eq!(c.move_group("prod/web", "").unwrap(), 1);
        assert_eq!(c.hosts[0].group, "web");
        assert_eq!(c.move_group("web", "prod").unwrap(), 1);
        assert_eq!(c.hosts[0].group, "prod/web");
        assert_eq!(c.move_group("prod/web", "prod").unwrap(), 0, "already there");
    }

    #[test]
    fn a_group_cannot_enter_itself_or_its_subgroups() {
        let mut c = sample();
        assert_eq!(c.move_group("prod", "prod"), Err(HostError::GroupIntoItself));
        assert_eq!(c.move_group("prod", "prod/web"), Err(HostError::GroupIntoItself));
        // A sibling whose name merely starts the same is not inside it.
        c.add_host(host("x", "production")).unwrap();
        assert!(c.move_group("prod", "production").is_ok());
        assert_eq!(c.move_group("", "prod"), Err(HostError::EmptyGroupName));
    }
}
