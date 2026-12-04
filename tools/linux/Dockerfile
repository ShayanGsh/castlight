# Linux build environment for Castlight core/CLI and (later) the Tauri app.
# Build once via tools/linux.ps1, which tags it castlight-linux-dev.
FROM docker.io/library/rust:1-bookworm

# Tauri 2's Debian dependencies, plus what hidapi and the probes need.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
    libwebkit2gtk-4.1-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    libxdo-dev \
    libssl-dev \
    libudev-dev \
    pkg-config \
    build-essential \
    file \
    curl \
    ca-certificates \
    xz-utils \
 && rm -rf /var/lib/apt/lists/*

# Node 24 and pnpm for the frontend. Corepack ships with Node.
RUN curl -fsSL https://deb.nodesource.com/setup_24.x | bash - \
 && apt-get install -y --no-install-recommends nodejs \
 && corepack enable \
 && COREPACK_ENABLE_DOWNLOAD_PROMPT=0 corepack prepare pnpm@10 --activate \
 && rm -rf /var/lib/apt/lists/*

# Rust components the Linux checks use (`cargo clippy`).
RUN rustup component add clippy rustfmt

# The repository and its caches are mounted over these paths by the script.
ENV CARGO_HOME=/cargo \
    CARGO_TARGET_DIR=/target \
    CARGO_BUILD_JOBS=6 \
    COREPACK_ENABLE_DOWNLOAD_PROMPT=0

WORKDIR /src
CMD ["bash"]
