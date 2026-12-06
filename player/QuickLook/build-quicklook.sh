# Compile les deux extensions Quick Look et les range dans Lantern.app.
# À sourcer depuis build.sh ou release.sh :
#   build_quicklook <Lantern.app> <dossier de libcinem_mlv_core.a> <arch> <signature>
# <signature> : "-" pour une signature locale, ou une identité Developer ID.
build_quicklook() {
    local app="$1" libdir="$2" arch="$3" sign="$4"
    local here="$ROOT/player/QuickLook"
    local version build
    version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$ROOT/player/Info.plist")"
    build="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$ROOT/player/Info.plist")"
    for kind in Preview Thumbnail; do
        local name="Lantern$kind"
        local ext="$app/Contents/PlugIns/$name.appex"
        local framework=QuickLookUI
        [ "$kind" = Thumbnail ] && framework=QuickLookThumbnailing
        rm -rf "$ext"
        mkdir -p "$ext/Contents/MacOS"
        sed -e "s/VERSION/$version/" -e "s/BUILD/$build/" "$here/$name-Info.plist" > "$ext/Contents/Info.plist"
        swiftc -O -swift-version 5 -application-extension -parse-as-library \
            -target "$arch-apple-macos12.0" \
            -import-objc-header "$ROOT/include/cinem_mlv.h" \
            "$ROOT/player/Sources/MlvClip.swift" "$here/Poster.swift" "$here/${kind}Provider.swift" \
            -L "$libdir" -lcinem_mlv_core \
            -framework Cocoa -framework "$framework" -liconv \
            -Xlinker -e -Xlinker _NSExtensionMain \
            -o "$ext/Contents/MacOS/$name"
        if [ "$sign" = "-" ]; then
            codesign --force --sign - --entitlements "$here/QuickLook.entitlements" "$ext"
        else
            codesign --force --timestamp --options runtime --sign "$sign" \
                --entitlements "$here/QuickLook.entitlements" "$ext"
        fi
    done
}
