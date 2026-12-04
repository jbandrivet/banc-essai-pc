#!/bin/sh
# Construit l'exécutable portable banc-essai-pc à la racine du dossier.
# Compilé dans Ubuntu 22.04 : il marche sur tout Linux 64 bits avec une glibc 2.35 ou plus récente.
set -eu
cd "$(dirname "$0")/.."

IMAGE=banc-essai-construction
docker build -q -t "$IMAGE" packaging/ >/dev/null
docker run --rm --user "$(id -u):$(id -g)" \
    -v "$PWD:/projet" -w /projet \
    -v "$HOME/.cargo/registry:/cargo/registry" \
    -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=target/ubuntu2204 \
    -e PATH=/opt/rust/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    "$IMAGE" /opt/rust/bin/cargo build --release

install -m755 target/ubuntu2204/release/banc-essai-pc banc-essai-pc
echo "Prêt : $(pwd)/banc-essai-pc"
