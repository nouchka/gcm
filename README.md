# Gnome Connexion Manager Reboot

GCM is a tabbed SSH and Telnet connection manager for GNOME. This is a Rust
rewrite of the Python 3 / GTK 3 application in
[kuthulux/gnome-connection-manager](https://github.com/kuthulux/gnome-connection-manager),
whose `gcm.conf` format it reads and writes.

It uses GTK 4, libadwaita and VTE (GTK 4 flavour).

## Features

- Connections in a foldable tree: groups nest with `/` in their name
  (`prod/web`). Which groups are folded is remembered between runs
  (`collapsed-folders` in `[window]`). Click selects; double-click or Enter
  connects, or folds a group; Left and Right fold and unfold. Right-click a group, "Open all
  connections", opens each connection of the group (subgroups included) in its own tab.
- Drag a connection or a whole group onto a group to move it there (onto the empty
  part of the pane for the top level). A group cannot go into itself. Groups exist
  through their connections: one left without any disappears.
- Right-click a connection or a group to edit, duplicate or delete it (deleting a group removes everything in it,
  after a confirmation). A group's settings also hold its name, to rename it.
- Group settings: right-click a group, "Group settings…" (stored in `[group N]` sections, which the
  original ignores). Colors apply to its connections and subgroups that have none of their own.
  Variables (`NAME=value`, one per line) are used as `${NAME}` in the address, user, port, key,
  tunnels and commands of its connections; a subgroup's value overrides its parent's.
- Duplicate a connection, or a whole group (subgroups included) with the same button.
- New / edit / duplicate / delete editor, with optional text and background colors per
  connection. The preferences hold the colors of the connections that have none.
- Tabbed terminals for `ssh` and `telnet`, opened by double-click or the Connect button.
  A header button (or Ctrl+Shift+T) opens a local shell in a tab: in the current folder of the local shell already open (the
  selected tab's first), else in the home folder.
- The terminal area splits in two panes, side by side (Ctrl+Shift+E) or top and bottom
  (Ctrl+Shift+O), once two sessions are open; drag tabs between the panes, Ctrl+Shift+M
  (or the header menu) merges them back. New sessions open in the pane last used.
  A tab's right-click menu moves it to the right or below (splitting if needed); dragging
  a tab onto the terminal area does the same on desktops that deliver such drops.
- Tabs are renamed with F2 or the tab's right-click menu. Connections take one line in the list
  (the details are in the tooltip).
- Automatic answer to the host-key, login and password prompts, once each. A wrong
  password is never retried automatically.
- SSH tunnels (`-L` and dynamic `-D`), commands sent after login (with `##D=<ms>` pauses).
- Session logging to `~/.gcm/logs` (or the `log-path` option), one file per session.
- Reconnection of a finished session in the same tab (Ctrl+N).
- Cluster mode: one typed line sent to several open sessions.
- Password-protected export and import of the connection list.
- Preferences (font, scrollback, TERM, colors, log folder, update check) and the
  update check. Tab shortcuts: Ctrl+W, Ctrl+Tab, Alt+1..9, Ctrl+Shift+K.
- Translations (gettext domain `gcm`): English source; fr, de, it, ko, pl, pt_BR, ru.
- Configuration in `~/.gcm/gcm.conf`, read and written in the original format.
  Existing files keep working, and the original Python code can read files
  written by this version.
- A terminal application, `gcm-tui`, with the grouped list on the left, tabs
  on top and the sessions embedded in the terminal. It shares the
  configuration and the session logic with the GTK application and does not
  need GTK.

## Command line

```bash
gcm                        # start the application
gcm --group prod/web       # also open every connection of the group prod/web (subgroups included)
gcm -g prod -g staging     # several groups
```

The group is found by its full path (case is ignored when only one group matches). When GCM
is already running, the connections open in its window. An unknown group is reported on the
standard error and in the window.

## Terminal application

`gcm-tui` is the same connection manager without GTK:

```bash
gcm-tui
```

The sidebar lists the groups and connections of `~/.gcm/gcm.conf` and runs the
whole height of the window. On its right, a toolbar has the same main controls
as the GUI header (Connect, Reconnect, Local terminal and the Split menu), then
each pane has its own tabs and the active session runs in a real
pseudo-terminal below them (ssh, telnet and local shells, with auto-login and
the commands sent after login).

A project can also carry its own `.gcm.conf` in the folder where `gcm-tui` is
started (same format as `~/.gcm/gcm.conf`). The sidebar is then split in two:
the user's configuration stays on top, and the project's connections and groups
are shown below in a section titled with the folder name. Local connections
opened from it start in that folder. For example, to add a `build` connection
that runs `make build` in the project:

```ini
[host 1]
group = build
name = build
type = local
commands = make build
```

Its connections are reloaded with F5, as the user configuration.

- Up/Down move in the sidebar, Enter opens a connection or folds a group,
  h/l fold and unfold a group.
- F6 switches between the sidebar and the terminal.
- F7 splits the terminal area top and bottom, F8 side by side, F9 puts every
  tab back in one pane. Splitting moves the selected tab into the new pane;
  Alt+Left/Right (or Up/Down) give the keyboard to the other pane.
- Ctrl+N reconnects the selected tab once its session has ended.
- Ctrl+T opens a local terminal, in the folder of the current one when there
  is one. Ctrl+W closes the tab, Ctrl+Tab and Ctrl+Shift+Tab cycle through the
  tabs, Alt+1..9 selects one.
- Shift+PageUp/PageDown scroll the session; typing goes back to the bottom.
- The toolbar buttons, the footer shortcuts and the Split menu entries are
  clickable. The mouse selects a row or a tab with a click, opens a connection
  with a double click, gives the keyboard to the clicked pane and scrolls the
  sidebar or the session with the wheel. Drag the border between the sidebar
  and the panes, or the divider between split panes, to resize them; drag a
  tab to reorder it or move it into the other pane. Hold Shift while dragging
  to select text in the outer terminal, as with other full-screen terminals.
- Ctrl+Q quits.

Shortcuts can be changed in `~/.config/gcm/tui-keys.conf`, one per line
(`action = Key[, Key...]`, or `none` to unbind). Actions: `quit`, `connect`,
`reconnect`, `new-local`, `close-tab`, `next-tab`, `previous-tab`,
`select-tab-1` to `select-tab-9`, `toggle-sidebar`, `reload`, `split` (top and
bottom), `split-side-by-side`, `merge-panes`, `focus-previous-pane`,
`focus-next-pane`.
Keys are written like `Ctrl+T`, `Alt+1` or `Shift+F3`. Both files are reloaded
with F5. A terminal or multiplexer that runs `gcm-tui` may catch its own
shortcuts first: remap those keys here, and in Orca for instance set
"Shortcuts in terminal" to "Terminal first" or change its conflicting
shortcuts. For example:

```
# ~/.config/gcm/tui-keys.conf
new-local = F2
close-tab = F4
next-tab = F3
previous-tab = Shift+F3
```

The TUI only reads the configuration: add and edit connections with `gcm` or
by hand. It does not support session logging yet.

`make install` and the Debian package install both `gcm` and `gcm-tui`.
To build only the terminal application, without GTK:

```bash
cargo build --release --no-default-features --features tui
```

Its package, `gcm-tui`, needs nothing but libc, so it installs on machines
without GTK, libadwaita or VTE:

```bash
make deb-tui                          # build/gcm-tui_<version>_<arch>.deb
```

## Not yet ported

- Some shortcuts of the original (clone a tab, local console, the ALT+ console ones).
- Empty groups, and ordering connections inside a group by hand.
- Other languages of the original. Add a language by translating `po/gcm.pot`
  into `po/<lang>.po`.

## Translations

The messages are in English in the source. Catalogues live in `po/`:

```bash
python3 tools/extract_messages.py   # refresh po/gcm.pot after changing messages
python3 tools/make_po.py             # all catalogues (edit the table there)
make translations                   # compile po/*.po to build/locale
```

## Development

The development environment is a dev container (`.devcontainer/`): Rust, GTK 4,
libadwaita, VTE, ssh and telnet clients, and Xvfb for headless UI tests.

Open the folder in VS Code (or any dev container client) and reopen it in the
container, then:

```bash
cargo test                       # unit tests
xvfb-run cargo test -- --ignored # end-to-end tests (terminal, fake telnet server)
cargo run                        # start the application

# French translation check (needs the fr_FR.UTF-8 locale):
make translations
GCM_TEST_FRENCH=1 GCM_LOCALEDIR=$PWD/build/locale LANG=fr_FR.UTF-8 cargo test french
```

The configuration used by the application is `~/.gcm/`. To test without touching
your own, run it with a temporary home:

```bash
HOME=$(mktemp -d) cargo run
```

## Installation

```bash
make build
sudo make install PREFIX=/usr/local   # also installs the translations
make deb                              # build/gcm_<version>_<arch>.deb
                                      # (DEB_VERSION=<v> overrides the version)
make deb-tui                          # same, terminal application only
```

## Compatibility notes

- Host passwords are encrypted with the original scheme (AES-256 in OFB mode with
  a key derived from the user name and `~/.gcm/.gcm.key`). This scheme is
  weak; it only keeps passwords out of plain text, as before. The cipher is a
  bit-compatible port of the original `pyAES.py`, which is not standard AES.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).

## Continuous integration

GitLab CI (`.gitlab-ci.yml`) tests every merge request. Nothing is built on `master`; pushing a
tag `vX.Y.Z` on `master` tests and publishes the release package, whose version is the tag name (no
release commit), and a GitLab release whose notes
list the commit titles since the previous tag.
