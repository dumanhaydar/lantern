import Cocoa

/// Un fichier MLV ouvert par le moteur Rust (voir include/cinem_mlv.h).
/// `render` peut être appelée depuis plusieurs fils à la fois.
final class MlvClip {
    let url: URL
    let info: CinemMlvInfo
    private let handle: OpaquePointer
    private let colorSpace: CGColorSpace

    struct OpenError: Error {
        let message: String
    }

    init(url: URL, look: Int32) throws {
        var err = [CChar](repeating: 0, count: 256)
        guard let h = cinem_mlv_open(url.path, look, &err, err.count) else {
            throw OpenError(message: String(cString: err))
        }
        var i = CinemMlvInfo()
        _ = cinem_mlv_info(h, &i)
        self.handle = h
        self.info = i
        self.url = url
        self.colorSpace = CGColorSpace(name: CGColorSpace.itur_709) ?? CGColorSpaceCreateDeviceRGB()
    }

    deinit {
        cinem_mlv_close(handle)
    }

    var frameCount: Int { Int(info.frames) }
    var fps: Double { Double(info.fps_num) / Double(max(info.fps_den, 1)) }

    var camera: String {
        withUnsafeBytes(of: info.camera) { String(cString: $0.bindMemory(to: CChar.self).baseAddress!) }
    }
    var lens: String {
        withUnsafeBytes(of: info.lens) { String(cString: $0.bindMemory(to: CChar.self).baseAddress!) }
    }

    /// look : 0 = Log, 1 = Rec.709.
    func setLook(_ look: Int32, exposure: Float) {
        _ = cinem_mlv_set_look(handle, look, exposure)
    }

    /// Rend une image. `half` : demi-taille, rapide, pour la lecture.
    func render(frame: Int, half: Bool) -> CGImage? {
        let w = Int(info.width) / (half ? 2 : 1)
        let h = Int(info.height) / (half ? 2 : 1)
        let stride = w * 4
        let length = stride * h
        var data = Data(count: length)
        let rc: Int32 = data.withUnsafeMutableBytes { raw in
            cinem_mlv_render(handle, UInt32(frame), half ? 1 : 0,
                             raw.bindMemory(to: UInt8.self).baseAddress, stride, length)
        }
        guard rc == 0, let provider = CGDataProvider(data: data as CFData) else { return nil }
        // octets B, V, R, X
        let bitmap = CGBitmapInfo(rawValue: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.noneSkipFirst.rawValue)
        return CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: stride,
                       space: colorSpace, bitmapInfo: bitmap, provider: provider,
                       decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
}
