#!/bin/sh
# Construit banc-essai-pc_<version>_amd64.deb à la racine du projet.
# Compile dans Ubuntu 22.04 (packaging/construire.sh) : le paquet n'exige qu'une glibc 2.35.
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
PKG=banc-essai-pc
DEB="${PKG}_${VERSION}_amd64.deb"
ROOT=target/deb/$PKG
BIN=target/ubuntu2204/release/banc-essai-pc

sh packaging/construire.sh
rm -rf "$ROOT"
install -Dm755 "$BIN" "$ROOT/usr/bin/$PKG"
install -Dm755 packaging/auto-maj "$ROOT/usr/libexec/$PKG/auto-maj"
install -Dm644 packaging/org.bancessaipc.policy "$ROOT/usr/share/polkit-1/actions/org.bancessaipc.policy"
install -Dm644 packaging/banc-essai-pc.desktop "$ROOT/usr/share/applications/$PKG.desktop"
install -Dm644 packaging/banc-essai-pc.svg "$ROOT/usr/share/icons/hicolor/scalable/apps/$PKG.svg"
install -Dm644 README.md "$ROOT/usr/share/doc/$PKG/README.md"
cat > "$ROOT/usr/share/doc/$PKG/copyright" <<COPYRIGHT
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: banc-essai-pc

Files: *
Copyright: 2026 Jean-Baptiste Andrivet
License: GPL-3+
 On Debian systems, the full text of the GNU General Public License
 version 3 can be found in /usr/share/common-licenses/GPL-3.
COPYRIGHT
printf '%s (%s) unstable; urgency=low\n\n  * Version %s.\n\n -- Jean-Baptiste Andrivet <jeanbaptisteandrivet@gmail.com>  %s\n' \
  "$PKG" "$VERSION" "$VERSION" "$(LC_ALL=C date -R)" | gzip -9n > "$ROOT/usr/share/doc/$PKG/changelog.gz"
chmod 644 "$ROOT/usr/share/doc/$PKG/"*

GLIBC=$(objdump -T "$BIN" | grep -oE 'GLIBC_[0-9.]+' | sed 's/GLIBC_//' | sort -Vu | tail -1)
mkdir -p "$ROOT/DEBIAN"
cat > "$ROOT/DEBIAN/control" <<CONTROL
Package: $PKG
Version: $VERSION
Section: utils
Priority: optional
Architecture: amd64
Installed-Size: $(du -sk "$ROOT/usr" | cut -f1)
Depends: libc6 (>= $GLIBC), libgcc-s1, libgl1, libegl1, libxkbcommon0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libxcursor1, libxi6, libxrandr2, libxkbcommon-x11-0, ca-certificates, curl, apt, pkexec | policykit-1, polkitd | policykit-1
Recommends: fonts-dejavu-core, pciutils, iputils-ping, network-manager
Maintainer: Jean-Baptiste Andrivet <jeanbaptisteandrivet@gmail.com>
Description: Banc d'essai PC : puissance de l'ordinateur et usages conseillés
 Mesure le processeur (un cœur et tous les cœurs), la mémoire vive, le disque,
 la carte graphique en 2D et en 3D (dont une scène 4K très lourde pour les
 grosses cartes), en plein écran avec les images par seconde, et la tenue dans la durée quand
 l'ordinateur chauffe, ainsi que la connexion Internet. Donne ensuite une note sur 10 pour cinq usages : jeux
 vidéo, station de travail, serveur, multimédia et bureautique, avec les
 raisons. 1000 points = un PC de jeu milieu de gamme récent.
 .
 Sans fenêtre : banc-essai-pc --mesure (processeur, mémoire, disque) et
 banc-essai-pc --gpu (carte graphique par EGL).
 .
 Se met à jour tout seul depuis sa page GitHub, jamais pendant un essai.
CONTROL

dpkg-deb --root-owner-group -b "$ROOT" "$DEB"
install -m755 "$BIN" banc-essai-pc
echo "$DEB (glibc >= $GLIBC)"
