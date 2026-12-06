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

    /// Son de la prise en fichier WAV, en mémoire ; nil si la prise n'en a pas.
    func audioWAV() -> Data? {
        var a = CinemMlvAudio()
        guard cinem_mlv_audio_info(handle, &a) == 0, a.bytes > 0, a.bytes < UInt64(UInt32.max) - 44 else { return nil }
        let n = Int(a.bytes)
        var pcm = Data(count: n)
        let rc: Int32 = pcm.withUnsafeMutableBytes { raw in
            cinem_mlv_audio_read(handle, raw.bindMemory(to: UInt8.self).baseAddress, n)
        }
        guard rc == 0 else { return nil }
        var wav = Data()
        func u32(_ v: UInt32) { withUnsafeBytes(of: v.littleEndian) { wav.append(contentsOf: $0) } }
        func u16(_ v: UInt16) { withUnsafeBytes(of: v.littleEndian) { wav.append(contentsOf: $0) } }
        let align = a.channels * a.bits_per_sample / 8
        wav.append(contentsOf: Array("RIFF".utf8)); u32(UInt32(36 + n))
        wav.append(contentsOf: Array("WAVEfmt ".utf8)); u32(16)
        u16(1); u16(UInt16(a.channels)); u32(a.sample_rate); u32(a.sample_rate * align)
        u16(UInt16(align)); u16(UInt16(a.bits_per_sample))
        wav.append(contentsOf: Array("data".utf8)); u32(UInt32(n))
        wav.append(pcm)
        return wav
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
