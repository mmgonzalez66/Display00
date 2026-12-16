#!/usr/bin/env bash
# Genera el PKGBUILD de display00-bin (AUR) para una versión: uso
#   mkpkgbuild-bin.sh VERSION SHA256_DEL_TAR_GZ DIR_DESTINO
# Deja en DIR_DESTINO el PKGBUILD y display00.install. Lo usan release.yml (paquete
# .pkg.tar.zst de la release) y aur.yml (publicación en AUR), así ambos son idénticos.
set -euo pipefail
version="${1#v}" sha="$2" out="$3"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "versión no válida: $1" >&2; exit 1; }
[[ "$sha" =~ ^[0-9a-f]{64}$ ]] || { echo "sha256 no válido: $2" >&2; exit 1; }
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$out"
sed -e "s/^pkgver=.*/pkgver=$version/" \
    -e "s/^pkgrel=.*/pkgrel=1/" \
    -e "s/^sha256sums=.*/sha256sums=('$sha')/" \
    "$here/PKGBUILD-bin" > "$out/PKGBUILD"
cp "$here/display00.install" "$out/display00.install"
grep -q "^sha256sums=('$sha')$" "$out/PKGBUILD"
