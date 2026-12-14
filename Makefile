# Build and install GCM (Rust). Usage:
#   make                  build the release binary and the translations
#   make check            run the tests, validate the desktop entry and catalogues
#   make install DESTDIR=/tmp/stage PREFIX=/usr
CARGO ?= cargo
PREFIX ?= /usr/local
DESTDIR ?=
APP_ID = com.kuthulu.gcm
LOCALEDIR = $(PREFIX)/share/locale
LANGS = $(notdir $(basename $(wildcard po/*.po)))
BUILD_LOCALE = build/locale

.PHONY: all build translations check install deb clean

all: build translations

# The binary looks for its catalogues in $(PREFIX)/share/locale.
# DESTDIR (also passed through MAKEFLAGS) must not reach cargo: the gettext-sys build script runs "make install"
# of the gettext it builds, which would then install into the package staging area.
build:
	env -u DESTDIR -u MAKEFLAGS -u MFLAGS -u MAKELEVEL GCM_LOCALEDIR=$(LOCALEDIR) $(CARGO) build --release
	env -u DESTDIR -u MAKEFLAGS -u MFLAGS -u MAKELEVEL GCM_LOCALEDIR=$(LOCALEDIR) $(CARGO) build --release --no-default-features --features tui --bin gcm-tui

# po/<lang>.po -> build/locale/<lang>/LC_MESSAGES/gcm.mo
translations:
	@for l in $(LANGS); do \
		mkdir -p $(BUILD_LOCALE)/$$l/LC_MESSAGES && \
		msgfmt --check -o $(BUILD_LOCALE)/$$l/LC_MESSAGES/gcm.mo po/$$l.po || exit 1; \
	done

check:
	$(CARGO) test
	$(CARGO) test --no-default-features --features tui
	desktop-file-validate data/$(APP_ID).desktop
	python3 tools/extract_messages.py build/gcm.pot
	@for l in $(LANGS); do msgfmt --check -o /dev/null po/$$l.po || exit 1; done

install: build translations
	install -Dm755 target/release/gcm $(DESTDIR)$(PREFIX)/bin/gcm
	install -Dm755 target/release/gcm-tui $(DESTDIR)$(PREFIX)/bin/gcm-tui
	install -Dm644 data/$(APP_ID).desktop $(DESTDIR)$(PREFIX)/share/applications/$(APP_ID).desktop
	install -Dm644 data/$(APP_ID).png $(DESTDIR)$(PREFIX)/share/icons/hicolor/128x128/apps/$(APP_ID).png
	install -Dm644 LICENSE $(DESTDIR)$(PREFIX)/share/doc/gcm/LICENSE
	@for l in $(LANGS); do \
		install -Dm644 $(BUILD_LOCALE)/$$l/LC_MESSAGES/gcm.mo \
			$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES/gcm.mo || exit 1; \
	done

# Debian package: build/gcm_<version>_<arch>.deb, installed under /usr.
# Cargo's "2.0.0-dev" becomes the Debian version "2.0.0~dev"; the CI overrides
# it with DEB_VERSION=<version>.
VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
DEB_VERSION ?= $(subst -,~,$(VERSION))
DEB_ARCH ?= $(shell dpkg --print-architecture)
DEB_STAGE = build/deb
DEB_FILE = build/gcm_$(DEB_VERSION)_$(DEB_ARCH).deb

deb:
	rm -rf $(DEB_STAGE)
	$(MAKE) install DESTDIR=$(CURDIR)/$(DEB_STAGE) PREFIX=/usr
	mkdir -p $(DEB_STAGE)/DEBIAN
	printf '%s\n' \
		'Package: gcm' \
		'Version: $(DEB_VERSION)' \
		'Architecture: $(DEB_ARCH)' \
		'Maintainer: GCM local build <gcm@localhost>' \
		'Section: net' \
		'Priority: optional' \
		'Depends: libc6, libgtk-4-1 (>= 4.10), libadwaita-1-0 (>= 1.5), libvte-2.91-gtk4-0 (>= 0.76)' \
		'Recommends: openssh-client' \
		"Installed-Size: $$(du -sk $(DEB_STAGE) | cut -f1)" \
		'Homepage: https://github.com/kuthulux/gnome-connection-manager' \
		'Description: Gnome Connexion Manager Reboot (Rust port)' \
		' Manage SSH and telnet connections in tabs, with saved hosts, groups,' \
		' cluster input, tunnels, session logs and auto-login.' \
		> $(DEB_STAGE)/DEBIAN/control
	dpkg-deb --root-owner-group --build $(DEB_STAGE) $(DEB_FILE)
	@echo "Package: $(DEB_FILE)"

clean:
	$(CARGO) clean
	rm -rf build
