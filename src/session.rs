//! Pure logic for terminal sessions: the ssh/telnet command line and the
//! detection of login prompts. No GTK here, so it is unit-tested directly.

use crate::config::Host;

/// Port used when a telnet connection still has the ssh default (22).
const TELNET_DEFAULT_PORT: &str = "23";

/// `Host::kind` of the pseudo-connection that runs the user's shell on this machine.
pub const LOCAL_KIND: &str = "local";

/// The user's shell: `$SHELL`, else `/bin/sh`.
pub fn local_shell() -> String {
    std::env::var("SHELL").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "/bin/sh".to_owned())
}

/// Builds the argv for a connection. Values come from the configuration and
/// are passed as separate arguments (never through a shell).
pub fn build_command(host: &Host) -> Vec<String> {
    if host.kind == LOCAL_KIND {
        return vec![local_shell()];
    }
    if host.kind == "telnet" {
        let port = if host.port == "22" { TELNET_DEFAULT_PORT } else { host.port.as_str() };
        return vec!["telnet".into(), host.host.clone(), port.into()];
    }

    let mut argv: Vec<String> = vec!["ssh".into(), "-p".into(), host.port.clone()];
    if !host.user.is_empty() {
        argv.push("-l".into());
        argv.push(host.user.clone());
    }
    if !host.private_key.is_empty() {
        argv.push("-i".into());
        argv.push(host.private_key.clone());
    }
    if host.x11 {
        argv.push("-X".into());
    }
    if host.agent {
        argv.push("-A".into());
    }
    if host.compression {
        argv.push("-C".into());
    }
    if let Ok(seconds) = host.keepalive.trim().parse::<u32>() {
        if seconds > 0 {
            argv.push("-o".into());
            argv.push(format!("ServerAliveInterval={seconds}"));
        }
    }
    for spec in host.tunnel.iter().filter(|t| !t.is_empty()) {
        match spec.strip_suffix(":*:*") {
            // "port:*:*" is a dynamic (SOCKS) forward: ssh -D port
            Some(port) => {
                argv.push("-D".into());
                argv.push(port.to_owned());
            }
            None => {
                argv.push("-L".into());
                argv.push(spec.clone());
            }
        }
    }
    argv.extend(host.extra_params.split_whitespace().map(str::to_owned));
    argv.push(host.host.clone());
    argv
}

/// One batch of the "commands after login" text, sent `delay_ms` after the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandStep {
    pub delay_ms: u32,
    /// Lines joined with carriage returns, without the final one.
    pub text: String,
}

/// Splits the host's commands into timed batches, as the original did: a
/// `##D=<ms>` line sends the lines before it, then adds `<ms>` to the delay
/// of the batches that follow. `first_delay_ms` is the delay of the first batch.
pub fn command_schedule(commands: &str, first_delay_ms: u32) -> Vec<CommandStep> {
    let mut steps = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut delay = first_delay_ms;
    for line in commands.lines() {
        match line.strip_prefix("##D=") {
            Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                if !lines.is_empty() {
                    steps.push(CommandStep { delay_ms: delay, text: lines.join("\r") });
                    lines.clear();
                }
                delay = delay.saturating_add(n.parse().unwrap_or(u32::MAX));
            }
            _ => lines.push(line),
        }
    }
    if !lines.is_empty() {
        steps.push(CommandStep { delay_ms: delay, text: lines.join("\r") });
    }
    steps
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    /// ssh asking whether to trust a new host key. Never answered by GCM:
    /// the user decides in the terminal, so a password is not sent to an
    /// unverified host without that decision.
    HostKeyConfirm,
    /// telnet asking for the user name.
    Login,
    /// ssh or telnet asking for the password.
    Password,
}

/// Recognises the prompts the original GCM answered automatically.
pub fn detect_prompt(line: &str) -> Option<Prompt> {
    let l = line.trim_end().to_ascii_lowercase();
    if l.contains("(yes/no") && l.ends_with('?') {
        Some(Prompt::HostKeyConfirm)
    } else if l.ends_with("assword:") {
        Some(Prompt::Password)
    } else if l.ends_with("login:") || l.ends_with("sername:") {
        Some(Prompt::Login)
    } else {
        None
    }
}

/// Answers prompts with the stored credentials. Each answer is given at most
/// once: a wrong password is never sent again, so the account is not locked
/// by repeated attempts. The user then types it by hand.
#[derive(Debug)]
pub struct AutoLogin {
    user: String,
    password: String,
    user_sent: bool,
    password_sent: bool,
}

impl AutoLogin {
    pub fn new(user: String, password: String) -> Self {
        AutoLogin { user, password, user_sent: false, password_sent: false }
    }

    /// True once the password has been sent: nothing more to automate.
    pub fn finished(&self) -> bool {
        self.password_sent
    }

    /// Text to send to the child process for this prompt, if any.
    pub fn answer(&mut self, prompt: Prompt) -> Option<String> {
        match prompt {
            Prompt::Login if !self.user_sent && !self.user.is_empty() => {
                self.user_sent = true;
                Some(format!("{}\n", self.user))
            }
            Prompt::Password if !self.password_sent && !self.password.is_empty() => {
                self.password_sent = true;
                Some(format!("{}\n", self.password))
            }
            _ => None,
        }
    }
}

/// Last line of `text` that is not blank: where the cursor sits at a prompt.
pub fn last_nonempty_line(text: &str) -> Option<&str> {
    text.lines().rev().find(|l| !l.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_connection_runs_the_shell_alone() {
        let local = Host { kind: LOCAL_KIND.into(), ..Host::default() };
        assert_eq!(build_command(&local), vec![local_shell()]);
        assert!(!local_shell().is_empty());
    }

    fn ssh_host() -> Host {
        Host {
            name: "web".into(),
            host: "10.0.0.5".into(),
            user: "root".into(),
            port: "2222".into(),
            ..Host::default()
        }
    }

    #[test]
    fn ssh_command_with_options() {
        let h = Host {
            private_key: "/home/me/.ssh/id".into(),
            x11: true,
            compression: true,
            keepalive: "60".into(),
            extra_params: "-o  StrictHostKeyChecking=accept-new".into(),
            ..ssh_host()
        };
        assert_eq!(
            build_command(&h),
            vec![
                "ssh", "-p", "2222", "-l", "root", "-i", "/home/me/.ssh/id", "-X", "-C",
                "-o", "ServerAliveInterval=60", "-o", "StrictHostKeyChecking=accept-new",
                "10.0.0.5"
            ]
        );
    }

    #[test]
    fn ssh_command_without_optional_values() {
        let h = Host { keepalive: "0".into(), ..ssh_host() };
        assert_eq!(build_command(&h), vec!["ssh", "-p", "2222", "-l", "root", "10.0.0.5"]);
    }

    #[test]
    fn tunnels_become_local_and_dynamic_forwards() {
        let h = Host {
            tunnel: vec!["8080:localhost:80".into(), "".into(), "1080:*:*".into()],
            ..ssh_host()
        };
        assert_eq!(
            build_command(&h),
            vec!["ssh", "-p", "2222", "-l", "root", "-L", "8080:localhost:80", "-D", "1080", "10.0.0.5"]
        );
    }

    #[test]
    fn telnet_ignores_tunnels() {
        let h = Host { kind: "telnet".into(), tunnel: vec!["8080:x:80".into()], ..ssh_host() };
        assert_eq!(build_command(&h), vec!["telnet", "10.0.0.5", "2222"]);
    }

    #[test]
    fn commands_are_one_batch_without_delay_directives() {
        assert_eq!(
            command_schedule("ls -l\npwd", 3000),
            vec![CommandStep { delay_ms: 3000, text: "ls -l\rpwd".into() }]
        );
        assert!(command_schedule("", 3000).is_empty());
    }

    #[test]
    fn delay_directives_split_batches_and_move_later_ones() {
        let steps = command_schedule("a\n##D=500\nb\nc\n##D=100\nd", 3000);
        assert_eq!(
            steps,
            vec![
                CommandStep { delay_ms: 3000, text: "a".into() },
                CommandStep { delay_ms: 3500, text: "b\rc".into() },
                CommandStep { delay_ms: 3600, text: "d".into() },
            ]
        );
    }

    #[test]
    fn directive_without_lines_only_moves_the_delay() {
        let steps = command_schedule("##D=200\nx", 1000);
        assert_eq!(steps, vec![CommandStep { delay_ms: 1200, text: "x".into() }]);
    }

    #[test]
    fn malformed_directive_is_ordinary_text() {
        let steps = command_schedule("##D=abc\n##D=\nx", 0);
        assert_eq!(steps, vec![CommandStep { delay_ms: 0, text: "##D=abc\r##D=\rx".into() }]);
    }

    #[test]
    fn telnet_uses_port_23_when_port_is_the_ssh_default() {
        let h = Host { kind: "telnet".into(), port: "22".into(), ..ssh_host() };
        assert_eq!(build_command(&h), vec!["telnet", "10.0.0.5", "23"]);
        let h = Host { kind: "telnet".into(), port: "2323".into(), ..ssh_host() };
        assert_eq!(build_command(&h), vec!["telnet", "10.0.0.5", "2323"]);
    }

    #[test]
    fn detects_the_prompts() {
        assert_eq!(detect_prompt("root@10.0.0.5's password: "), Some(Prompt::Password));
        assert_eq!(detect_prompt("Password:"), Some(Prompt::Password));
        assert_eq!(detect_prompt("login: "), Some(Prompt::Login));
        // Same "sername:" pattern as the original ssh.expect script.
        assert_eq!(detect_prompt("Username: "), Some(Prompt::Login));
        assert_eq!(
            detect_prompt("Are you sure you want to continue connecting (yes/no/[fingerprint])? "),
            Some(Prompt::HostKeyConfirm)
        );
        assert_eq!(detect_prompt("$ ls"), None);
        assert_eq!(detect_prompt("assword: wrong, try again"), None);
    }

    #[test]
    fn each_credential_is_sent_once() {
        let mut a = AutoLogin::new("root".into(), "pw".into());
        // The host-key question is left to the user.
        assert_eq!(a.answer(Prompt::HostKeyConfirm), None);
        assert_eq!(a.answer(Prompt::Login), Some("root\n".into()));
        assert_eq!(a.answer(Prompt::Login), None);
        assert!(!a.finished());
        assert_eq!(a.answer(Prompt::Password), Some("pw\n".into()));
        assert!(a.finished());
        // A second password prompt (wrong password) is not answered.
        assert_eq!(a.answer(Prompt::Password), None);
    }

    #[test]
    fn empty_credentials_are_never_sent() {
        let mut a = AutoLogin::new(String::new(), String::new());
        assert_eq!(a.answer(Prompt::Login), None);
        assert_eq!(a.answer(Prompt::Password), None);
        assert!(!a.finished());
    }

    #[test]
    fn last_nonempty_line_skips_blank_tail() {
        assert_eq!(last_nonempty_line("a\nb: \n\n"), Some("b: "));
        assert_eq!(last_nonempty_line("\n  \n"), None);
    }
}
