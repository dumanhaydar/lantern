#!/bin/bash
# Fabrique la version publique de Lantern : app universelle (Apple Silicon et
# Intel), signée Developer ID, dans une image disque notarisée par Apple.
#
#   ./player/release.sh              construit, signe, notarise
#   ./player/release.sh --no-notarize   construit et signe seulement (essai)
#
# Une fois pour toutes, enregistrer ses identifiants Apple dans le trousseau :
#   xcrun notarytool store-credentials lantern-notary --apple-id <id> --team-id <équipe>
#
# Variables facultatives :
#   LANTERN_SIGN_ID         identité de signature (défaut : le premier
#                           certificat « Developer ID Application » du trousseau)
#   LANTERN_NOTARY_PROFILE  profil notarytool (défaut : lantern-notary)
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$(pwd)"
NOTARIZE=1
[ "${1:-}" = "--no-notarize" ] && NOTARIZE=0

[ "$(uname -s)" = "Darwin" ] || { echo "Ne se construit que sur macOS." >&2; exit 1; }
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target list --installed | grep -qx "$t" || { echo "Cible Rust absente : rustup target add $t" >&2; exit 1; }
done

SIGN_ID="${LANTERN_SIGN_ID:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -1)}"
[ -n "$SIGN_ID" ] || { echo "Aucun certificat « Developer ID Application » dans le trousseau." >&2; exit 1; }
PROFILE="${LANTERN_NOTARY_PROFILE:-lantern-notary}"

VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$ROOT/player/Info.plist")"
DIST="$ROOT/player/dist"
WORK="$DIST/work"
APP="$DIST/Lantern.app"
DMG="$DIST/Lantern-$VERSION.dmg"
rm -rf "$WORK" "$APP" "$DMG"
mkdir -p "$WORK"

export MACOSX_DEPLOYMENT_TARGET=12.0

echo "== moteur et outil d'export (Rust, deux architectures)"
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release -p cinem-mlv-core -p cinem-mlv --target "$t"
done

echo "== lecteur (Swift, deux architectures)"
for arch in arm64 x86_64; do
    t=$([ "$arch" = arm64 ] && echo aarch64-apple-darwin || echo x86_64-apple-darwin)
    swiftc -O -swift-version 5 \
        -target "$arch-apple-macos12.0" \
        -import-objc-header "$ROOT/include/cinem_mlv.h" \
        "$ROOT"/player/Sources/*.swift \
        -L "$ROOT/target/$t/release" -lcinem_mlv_core \
        -framework Cocoa -framework QuartzCore -liconv \
        -o "$WORK/Lantern-$arch"
done

echo "== assemblage de Lantern.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/player/Info.plist" "$APP/Contents/Info.plist"
cp "$ROOT/player/icon/Lantern.icns" "$APP/Contents/Resources/Lantern.icns"
lipo -create "$WORK/Lantern-arm64" "$WORK/Lantern-x86_64" -output "$APP/Contents/MacOS/Lantern"
lipo -create "$ROOT/target/aarch64-apple-darwin/release/cinem-mlv" "$ROOT/target/x86_64-apple-darwin/release/cinem-mlv" \
    -output "$APP/Contents/MacOS/cinem-mlv"
cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE"

echo "== signature ($SIGN_ID)"
# l'outil embarqué d'abord, puis l'app qui le contient ; runtime renforcé exigé par la notarisation
codesign --force --timestamp --options runtime --sign "$SIGN_ID" "$APP/Contents/MacOS/cinem-mlv"
codesign --force --timestamp --options runtime --sign "$SIGN_ID" "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"

echo "== image disque"
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Lantern $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"
codesign --force --timestamp --sign "$SIGN_ID" "$DMG"

if [ "$NOTARIZE" = 1 ]; then
    echo "== notarisation (peut prendre quelques minutes)"
    OUT="$(xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait 2>&1)" || true
    echo "$OUT"
    if ! echo "$OUT" | grep -q "status: Accepted"; then
        ID="$(echo "$OUT" | sed -n 's/^ *id: \([0-9a-f-]*\).*/\1/p' | head -1)"
        [ -n "$ID" ] && xcrun notarytool log "$ID" --keychain-profile "$PROFILE" || true
        echo "La notarisation a échoué." >&2
        exit 1
    fi
    xcrun stapler staple "$DMG"
    xcrun stapler validate "$DMG"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$DMG"
else
    echo "== notarisation sautée (--no-notarize)"
fi

rm -rf "$WORK"
echo
echo "Prêt : $DMG"
lipo -archs "$APP/Contents/MacOS/Lantern"
shasum -a 256 "$DMG"
