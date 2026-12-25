FROM rust:1.98-bookworm
RUN apt-get update \
    && apt-get install -y --no-install-recommends gcc-mingw-w64-x86-64 \
    && rm -rf /var/lib/apt/lists/*
RUN rustup component add clippy rustfmt \
    && rustup target add x86_64-pc-windows-gnu
# A new volume gets the owner of the folder it covers, and compose.yaml runs as
# this user.
RUN mkdir -p /usr/local/cargo/registry /build \
    && chown 1000:1000 /usr/local/cargo/registry /build
