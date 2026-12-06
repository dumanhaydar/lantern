import Cocoa

/// L'image affichée par Quick Look pour un MLV : une image du milieu du film,
/// en Rec.709, et une ligne d'informations.
enum Poster {
    static func clip(_ url: URL) throws -> MlvClip {
        try MlvClip(url: url, look: 1)
    }

    /// Image du milieu du film : plus parlante que la première, souvent sombre.
    static func image(_ clip: MlvClip, half: Bool) -> CGImage? {
        clip.render(frame: clip.frameCount / 2, half: half)
    }

    static func summary(_ clip: MlvClip) -> String {
        let i = clip.info
        let seconds = Double(i.frames) / max(clip.fps, 1)
        var parts = ["\(i.width) x \(i.height)", String(format: "%.3f i/s", clip.fps),
                     String(format: "%d:%02d", Int(seconds) / 60, Int(seconds) % 60)]
        if i.iso > 0 { parts.append("ISO \(i.iso)") }
        if !clip.camera.isEmpty { parts.append(clip.camera) }
        return parts.joined(separator: "  ·  ")
    }
}
