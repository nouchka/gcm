FROM mcr.microsoft.com/devcontainers/rust:2-1-trixie

# GTK4 / libadwaita / VTE (GTK4 flavour) development headers, plus the runtime
# tools GCM relies on (ssh, telnet) and tools to run the UI headless under Xvfb.
RUN apt-get update \
    && export DEBIAN_FRONTEND=noninteractive \
    && apt-get install -y --no-install-recommends \
        build-essential \
        pkg-config \
        libgtk-4-dev \
        libadwaita-1-dev \
        libvte-2.91-gtk4-dev \
        gettext \
        openssh-client \
        telnet \
        expect \
        xvfb \
        xauth \
        dbus-x11 \
        xdg-utils \
        desktop-file-utils \
    && rm -rf /var/lib/apt/lists/*

# Named volumes mounted below inherit this ownership on first creation.
RUN mkdir -p /usr/local/cargo/registry /usr/local/cargo/git \
    && chown -R vscode:vscode /usr/local/cargo

USER vscode
RUN rustup component add clippy rustfmt
