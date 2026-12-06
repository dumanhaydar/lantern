import Cocoa
import QuickLookUI

/// Space dans le Finder : une image du film et ses informations.
/// Aperçu « par données » (QLIsDataBasedPreview) : Quick Look dessine lui-même
/// l'image rendue ici. La classe reste un NSViewController, comme l'attend l'hôte.
@objc(PreviewProvider)
final class PreviewProvider: NSViewController, QLPreviewingController {
    override func loadView() {
        view = NSView()
    }

    func providePreview(for request: QLFilePreviewRequest) async throws -> QLPreviewReply {
        let clip = try Poster.clip(request.fileURL)
        guard let image = Poster.image(clip, half: false) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let text = Poster.summary(clip)
        let size = CGSize(width: image.width / 2, height: image.height / 2)
        return QLPreviewReply(contextSize: size, isBitmap: true) { context, _ in
            // le contexte peut être en pixels (Retina) : on travaille dans sa zone réelle
            let area = context.boundingBoxOfClipPath
            let k = area.width / size.width
            context.interpolationQuality = .high
            context.draw(image, in: area)
            // bandeau d'informations en bas
            let band = CGRect(x: area.minX, y: area.minY, width: area.width, height: 30 * k)
            context.setFillColor(NSColor.black.withAlphaComponent(0.55).cgColor)
            context.fill(band)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
            let attrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.monospacedDigitSystemFont(ofSize: 13 * k, weight: .regular),
                .foregroundColor: NSColor.white,
            ]
            (text as NSString).draw(at: CGPoint(x: area.minX + 12 * k, y: area.minY + 7 * k), withAttributes: attrs)
            NSGraphicsContext.restoreGraphicsState()
        }
    }
}
