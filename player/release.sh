#!/bin/bash
# Fabrique la version publique de Lantern : app pour Apple Silicon, signée
# Developer ID, dans une image disque notarisée par Apple ; l'outil en ligne
# de commande lantern seul, dans une archive zip notarisée elle aussi ; et les
# recettes Homebrew qui pointent sur les deux. Pas de version Intel : macOS signale les apps qui contiennent du code Intel, dont il va cesser le support.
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
T=aarch64-apple-darwin
rustup target list --installed | grep -qx "$T" || { echo "Cible Rust absente : rustup target add $T" >&2; exit 1; }

SIGN_ID="${LANTERN_SIGN_ID:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -1)}"
[ -n "$SIGN_ID" ] || { echo "Aucun certificat « Developer ID Application » dans le trousseau." >&2; exit 1; }
PROFILE="${LANTERN_NOTARY_PROFILE:-lantern-notary}"

VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$ROOT/player/Info.plist")"
DIST="$ROOT/player/dist"
WORK="$DIST/work"
APP="$DIST/Lantern.app"
DMG="$DIST/Lantern-$VERSION.dmg"
CLI="$DIST/lantern-cli-$VERSION-macos-arm64.zip"
rm -rf "$WORK" "$APP" "$DMG" "$CLI"
mkdir -p "$WORK"

export MACOSX_DEPLOYMENT_TARGET=12.0

echo "== moteur et outil d'export (Rust)"
cargo build --release -p cinem-mlv-core -p cinem-mlv --target "$T"

echo "== lecteur (Swift)"
mkdir -p "$APP/Contents/MacOS"
swiftc -O -swift-version 5 \
    -target "arm64-apple-macos12.0" \
    -import-objc-header "$ROOT/include/cinem_mlv.h" \
    "$ROOT"/player/Sources/*.swift \
    -L "$ROOT/target/$T/release" -lcinem_mlv_core \
    -framework Cocoa -framework QuartzCore -framework AVFoundation -liconv \
    -o "$APP/Contents/MacOS/Lantern"

echo "== assemblage de Lantern.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Helpers"
cp "$ROOT/player/Info.plist" "$APP/Contents/Info.plist"
cp "$ROOT/player/icon/Lantern.icns" "$APP/Contents/Resources/Lantern.icns"
cp "$ROOT/player/icon/LanternBadge.icns" "$APP/Contents/Resources/LanternBadge.icns"
cp "$ROOT/target/$T/release/lantern" "$APP/Contents/Helpers/lantern"
cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE"

echo "== extensions Quick Look (aperçu et vignettes), signées dans leur bac à sable"
source "$ROOT/player/QuickLook/build-quicklook.sh"
build_quicklook "$APP" "$ROOT/target/$T/release" arm64 "$SIGN_ID"

echo "== signature ($SIGN_ID)"
# l'outil embarqué d'abord, puis l'app qui le contient (les extensions sont déjà
# signées) ; runtime renforcé exigé par la notarisation
codesign --force --timestamp --options runtime --sign "$SIGN_ID" "$APP/Contents/Helpers/lantern"
codesign --force --timestamp --options runtime --sign "$SIGN_ID" "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"

echo "== image disque"
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Lantern $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"
codesign --force --timestamp --sign "$SIGN_ID" "$DMG"

echo "== outil en ligne de commande seul"
# la copie signée qui est dans l'app ; un exécutable nu ne peut pas porter le
# ticket de notarisation, Gatekeeper le vérifie en ligne
CLISTAGE="$WORK/lantern-cli-$VERSION"
mkdir -p "$CLISTAGE"
cp "$APP/Contents/Helpers/lantern" "$ROOT/LICENSE" "$CLISTAGE/"
(cd "$WORK" && ditto -c -k --norsrc --noextattr --keepParent "lantern-cli-$VERSION" "$CLI")

notarize() {
    OUT="$(xcrun notarytool submit "$1" --keychain-profile "$PROFILE" --wait 2>&1)" || true
    echo "$OUT"
    if ! echo "$OUT" | grep -q "status: Accepted"; then
        ID="$(echo "$OUT" | sed -n 's/^ *id: \([0-9a-f-]*\).*/\1/p' | head -1)"
        [ -n "$ID" ] && xcrun notarytool log "$ID" --keychain-profile "$PROFILE" || true
        echo "La notarisation de $1 a échoué." >&2
        exit 1
    fi
}

if [ "$NOTARIZE" = 1 ]; then
    echo "== notarisation (peut prendre quelques minutes)"
    notarize "$DMG"
    notarize "$CLI"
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
echo "Prêt : $CLI"
shasum -a 256 "$DMG" "$CLI"

echo "== recettes Homebrew (à copier dans le dépôt dumanhaydar/homebrew-lantern)"
URL="https://github.com/dumanhaydar/cinem-mlv/releases/download/v$VERSION"
BREW="$DIST/homebrew"
mkdir -p "$BREW/Casks" "$BREW/Formula"
cat > "$BREW/Casks/lantern.rb" <<RUBY
cask "lantern" do
  version "$VERSION"
  sha256 "$(shasum -a 256 "$DMG" | cut -d' ' -f1)"

  url "$URL/Lantern-#{version}.dmg"
  name "Lantern"
  desc "Player and ProRes exporter for MLV raw video (Magic Lantern, cinem)"
  homepage "https://github.com/dumanhaydar/cinem-mlv"

  conflicts_with formula: "lantern-cli"
  depends_on arch: :arm64
  depends_on macos: :monterey

  app "Lantern.app"
  binary "#{appdir}/Lantern.app/Contents/Helpers/lantern"
end
RUBY
cat > "$BREW/Formula/lantern-cli.rb" <<RUBY
class LanternCli < Formula
  desc "Export MLV raw video (Magic Lantern, cinem) to Apple ProRes 4444"
  homepage "https://github.com/dumanhaydar/cinem-mlv"
  url "$URL/lantern-cli-$VERSION-macos-arm64.zip"
  version "$VERSION"
  sha256 "$(shasum -a 256 "$CLI" | cut -d' ' -f1)"
  license "GPL-2.0-or-later"

  depends_on arch: :arm64
  depends_on :macos

  def install
    bin.install "lantern"
  end

  test do
    assert_match "ProRes", shell_output("#{bin}/lantern --help")
  end
end
RUBY
echo "Écrit : $BREW"
