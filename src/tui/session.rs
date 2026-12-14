//! One embedded terminal: an ssh, telnet or local shell process on a
//! pseudo-terminal, parsed by vt100 and drawn by the TUI.

use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use vt100::Parser;

use crate::cluster;
use crate::config::Host;
use crate::session::{build_command, command_schedule, detect_prompt, last_nonempty_line, AutoLogin};

/// How long after the start the prompts are watched for auto-login.
const AUTOLOGIN_WINDOW: Duration = Duration::from_secs(60);
/// Delay before the first batch of commands, as in the original (3 s).
const COMMAND_FIRST_DELAY_MS: u32 = 3000;

pub struct PtySession {
    parser: Parser,
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    pid: Option<u32>,
    output: Receiver<Vec<u8>>,
    autologin: AutoLogin,
    commands: Vec<(Instant, String)>,
    started: Instant,
    size: (u16, u16),
    pub running: bool,
}

impl PtySession {
    /// Starts `host` in `dir` when it is given (a local shell); the other kinds
    /// ignore it.
    pub fn spawn(
        host: &Host,
        term: &str,
        scrollback: usize,
        rows: u16,
        cols: u16,
        dir: Option<&std::path::Path>,
    ) -> io::Result<Self> {
        let argv = build_command(host);
        let program = argv.first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
        let mut command = CommandBuilder::new(program);
        command.args(&argv[1..]);
        command.env("TERM", term);
        if let Some(dir) = dir {
            command.cwd(dir);
        }

        let pty = native_pty_system();
        let pair = pty
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(other)?;
        let child = pair.slave.spawn_command(command).map_err(other)?;
        let pid = child.process_id();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(other)?;
        let writer = pair.master.take_writer().map_err(other)?;

        let (tx, output) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });

        let started = Instant::now();
        let commands = command_schedule(&host.commands, COMMAND_FIRST_DELAY_MS)
            .into_iter()
            .map(|step| {
                (started + Duration::from_millis(u64::from(step.delay_ms)), cluster::payload(&step.text))
            })
            .collect();

        Ok(PtySession {
            parser: Parser::new(rows, cols, scrollback),
            writer,
            master: pair.master,
            child,
            pid,
            output,
            autologin: AutoLogin::new(host.user.clone(), host.password.clone()),
            commands,
            started,
            size: (rows, cols),
            running: true,
        })
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    /// Folder of the shell still running, read from the process. None when it
    /// has ended or the process is not visible.
    pub fn cwd(&self) -> Option<std::path::PathBuf> {
        if !self.running {
            return None;
        }
        let pid = self.pid?;
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }

    /// Moves the view up (`delta` > 0) or down in the scrollback.
    pub fn scroll(&mut self, delta: isize) {
        let current = self.parser.screen().scrollback() as isize;
        self.parser.set_scrollback((current + delta).max(0) as usize);
    }

    pub fn scroll_to_bottom(&mut self) {
        self.parser.set_scrollback(0);
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        if (rows, cols) == self.size || rows == 0 || cols == 0 {
            return;
        }
        self.size = (rows, cols);
        self.parser.set_size(rows, cols);
        let _ = self.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
    }

    /// Reads the output that arrived, answers the login prompts and sends the
    /// commands whose delay has passed. Called before every draw.
    pub fn pump(&mut self) {
        loop {
            match self.output.try_recv() {
                Ok(bytes) => self.parser.process(&bytes),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.running = false;
                    break;
                }
            }
        }
        if self.running {
            if let Ok(Some(_)) = self.child.try_wait() {
                self.running = false;
            }
        }

        let now = Instant::now();
        while self.commands.first().is_some_and(|(at, _)| *at <= now) {
            let (_, text) = self.commands.remove(0);
            self.send(text.as_bytes());
        }

        if self.running && !self.autologin.finished() && self.started.elapsed() < AUTOLOGIN_WINDOW {
            let contents = self.parser.screen().contents();
            if let Some(prompt) = last_nonempty_line(&contents).and_then(detect_prompt) {
                if let Some(answer) = self.autologin.answer(prompt) {
                    self.send(answer.as_bytes());
                }
            }
        }
    }

    pub fn send(&mut self, bytes: &[u8]) {
        if self.writer.write_all(bytes).and_then(|()| self.writer.flush()).is_err() {
            self.running = false;
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn other(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
