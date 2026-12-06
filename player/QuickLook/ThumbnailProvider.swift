import Cocoa
import QuickLookThumbnailing

/// Icône du fichier dans le Finder : une image du film.
@objc(ThumbnailProvider)
final class ThumbnailProvider: QLThumbnailProvider {
    override func provideThumbnail(for request: QLFileThumbnailRequest,
                                   _ handler: @escaping (QLThumbnailReply?, Error?) -> Void) {
        do {
            let clip = try Poster.clip(request.fileURL)
            guard let image = Poster.image(clip, half: true) else {
                handler(nil, CocoaError(.fileReadCorruptFile))
                return
            }
            let max = request.maximumSize
            let scale = min(max.width / CGFloat(image.width), max.height / CGFloat(image.height))
            let size = CGSize(width: (CGFloat(image.width) * scale).rounded(), height: (CGFloat(image.height) * scale).rounded())
            handler(QLThumbnailReply(contextSize: size) { context in
                // le contexte peut être en pixels (Retina) : on remplit sa zone réelle
                context.interpolationQuality = .high
                context.draw(image, in: context.boundingBoxOfClipPath)
                return true
            }, nil)
        } catch {
            handler(nil, error)
        }
    }
}
