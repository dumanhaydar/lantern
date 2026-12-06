#!/bin/bash
# Construit le lecteur macOS : player/build/Lantern.app
# Il faut Rust (https://rustup.rs) et les outils de ligne de commande d'Xcode
# (xcode-select --install). Xcode lui-même n'est pas nécessaire.
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$(pwd)"

[ "$(uname -s)" = "Darwin" ] || { echo "Ce lecteur ne se construit que sur macOS." >&2; exit 1; }
command -v cargo >/dev/null || { echo "Rust est absent : voir https://rustup.rs" >&2; exit 1; }
command -v swiftc >/dev/null || { echo "swiftc est absent : lancer xcode-select --install" >&2; exit 1; }

export MACOSX_DEPLOYMENT_TARGET=12.0
ARCH="$(uname -m)"

echo "== moteur (Rust)"
cargo build --release -p cinem-mlv-core -p cinem-mlv

echo "== lecteur (Swift)"
APP="$ROOT/player/build/Lantern.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/player/Info.plist" "$APP/Contents/Info.plist"
cp "$ROOT/player/icon/Lantern.icns" "$APP/Contents/Resources/Lantern.icns"
cp "$ROOT/player/icon/LanternBadge.icns" "$APP/Contents/Resources/LanternBadge.icns"

swiftc -O -swift-version 5 \
    -target "$ARCH-apple-macos12.0" \
    -import-objc-header "$ROOT/include/cinem_mlv.h" \
    "$ROOT"/player/Sources/*.swift \
    -L "$ROOT/target/release" -lcinem_mlv_core \
    -framework Cocoa -framework QuartzCore -framework AVFoundation -liconv \
    -o "$APP/Contents/MacOS/Lantern"

# aperçu Quick Look (Space dans le Finder) et vignettes des fichiers .mlv
source "$ROOT/player/QuickLook/build-quicklook.sh"
# macOS refuse les extensions signées seulement en local : on prend le
# certificat Developer ID s'il est dans le trousseau
SIGN_ID="${LANTERN_SIGN_ID:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -1)}"
build_quicklook "$APP" "$ROOT/target/release" "$ARCH" "${SIGN_ID:--}"

# l'outil d'export, lancé par le lecteur dans un processus à part
mkdir -p "$APP/Contents/Helpers"
cp "$ROOT/target/release/lantern" "$APP/Contents/Helpers/lantern"

if [ -n "$SIGN_ID" ]; then
    codesign --force --options runtime --sign "$SIGN_ID" "$APP/Contents/Helpers/lantern"
    codesign --force --options runtime --sign "$SIGN_ID" "$APP"
else
    codesign --force --sign - "$APP" >/dev/null 2>&1 || true
fi

# l'app vient d'être recréée : on la réannonce à macOS pour qu'il garde
# l'association avec les fichiers .mlv
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
[ -x "$LSREGISTER" ] && "$LSREGISTER" -f "$APP" || true

echo
echo "Construit : $APP"
echo "Lancer    : open \"$APP\" --args /chemin/vers/fichier.MLV"
echo "Installer : cp -R \"$APP\" /Applications/"
