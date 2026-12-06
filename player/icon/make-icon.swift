// Dessine l'icône de Lantern et écrit player/icon/Lantern.icns, ainsi que
// LanternBadge.icns : la lanterne seule, sans fond, que macOS pose sur
// l'icône des fichiers .mlv (UTTypeIcons dans Info.plist).
//   swift player/icon/make-icon.swift
// Une lanterne aux jours percés, un diaphragme dans sa vitre, peinte d'un dégradé
// ambre, orange, rose et violet, sur fond blanc. Le badge et le logo : la même, sans fond.
import AppKit

func draw(_ s: CGFloat, badge: Bool = false) -> NSImage {
    let img = NSImage(size: NSSize(width: s, height: s))
    img.lockFocus()
    let c = NSGraphicsContext.current!.cgContext
    let k = s / 1024
    c.scaleBy(x: k, y: k)

    let orange = NSColor(red: 0.97, green: 0.52, blue: 0.11, alpha: 1).cgColor
    if badge {
        // la lanterne occupe x 392..632, y 250..820 : on la centre et l'agrandit
        let f: CGFloat = 1024 / 640
        c.translateBy(x: 512, y: 512); c.scaleBy(x: f, y: f); c.translateBy(x: -512, y: -535)
    } else {
        // fond : carré arrondi macOS, orange uni
        let inset: CGFloat = 100
        let box = CGRect(x: inset, y: inset, width: 1024 - 2 * inset, height: 1024 - 2 * inset)
        let shape = CGPath(roundedRect: box, cornerWidth: 185, cornerHeight: 185, transform: nil)
        c.saveGState()
        c.setShadow(offset: CGSize(width: 0, height: -10), blur: 24, color: NSColor.black.withAlphaComponent(0.30).cgColor)
        c.addPath(shape); c.setFillColor(NSColor.white.cgColor); c.fillPath()
        c.restoreGState()
        // la lanterne remplit la tuile, à une petite marge près
        let f: CGFloat = 1.12
        c.translateBy(x: 512, y: 512); c.scaleBy(x: f, y: f); c.translateBy(x: -512, y: -535)
    }

    // la lanterne, d'une seule couleur, ses jours percés jusqu'au fond
    c.beginTransparencyLayer(auxiliaryInfo: nil)
    c.setFillColor(orange)
    c.setStrokeColor(orange)
    func rr(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: CGFloat) {
        c.addPath(CGPath(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerWidth: r, cornerHeight: r, transform: nil))
        c.fillPath()
    }
    // anneau, chapeau, toit
    c.setLineWidth(24)
    c.strokeEllipse(in: CGRect(x: 482, y: 762, width: 60, height: 60))
    rr(462, 722, 100, 46, 12)
    let roof = CGMutablePath()
    roof.move(to: CGPoint(x: 384, y: 680)); roof.addLine(to: CGPoint(x: 640, y: 680))
    roof.addLine(to: CGPoint(x: 560, y: 732)); roof.addLine(to: CGPoint(x: 464, y: 732)); roof.closeSubpath()
    c.addPath(roof); c.fillPath()
    // corps, col, socle
    rr(392, 330, 240, 366, 60)
    c.fill(CGRect(x: 452, y: 290, width: 120, height: 50))
    rr(384, 250, 256, 46, 16)

    // vitre percée, diaphragme au milieu
    c.setBlendMode(.clear)
    rr(434, 374, 156, 278, 40)
    c.setBlendMode(.normal)
    let center = CGPoint(x: 512, y: 513)
    let R: CGFloat = 64
    c.fillEllipse(in: CGRect(x: center.x - R, y: center.y - R, width: 2 * R, height: 2 * R))
    c.setBlendMode(.clear)
    let r: CGFloat = 24
    let hex = (0..<6).map { i -> CGPoint in
        let t = CGFloat(i) * .pi / 3 + .pi / 6
        return CGPoint(x: center.x + r * cos(t), y: center.y + r * sin(t))
    }
    c.addLines(between: hex); c.closePath(); c.fillPath()
    c.setLineWidth(9); c.setLineCap(.butt)
    c.saveGState()
    c.addEllipse(in: CGRect(x: center.x - R, y: center.y - R, width: 2 * R, height: 2 * R)); c.clip()
    for i in 0..<6 {
        let p0 = hex[i], p1 = hex[(i + 1) % 6]
        let n = hypot(p1.x - p0.x, p1.y - p0.y)
        let ux = (p1.x - p0.x) / n, uy = (p1.y - p0.y) / n
        c.move(to: p0); c.addLine(to: CGPoint(x: p0.x + ux * (R + 30), y: p0.y + uy * (R + 30)))
    }
    c.strokePath()
    c.restoreGState()
    // peinture : taches de couleur fondues les unes dans les autres, comme les icônes de Google,
    // posées seulement sur la lanterne
    c.setBlendMode(.sourceAtop)
    let rgb = CGColorSpaceCreateDeviceRGB()
    func blob(_ col: (CGFloat, CGFloat, CGFloat), _ x: CGFloat, _ y: CGFloat, _ radius: CGFloat) {
        let g = CGGradient(colorsSpace: rgb, colors: [
            NSColor(red: col.0, green: col.1, blue: col.2, alpha: 1).cgColor,
            NSColor(red: col.0, green: col.1, blue: col.2, alpha: 0).cgColor] as CFArray, locations: [0, 1])!
        c.drawRadialGradient(g, startCenter: CGPoint(x: x, y: y), startRadius: 0,
                             endCenter: CGPoint(x: x, y: y), endRadius: radius, options: [])
    }
    let orangeTone = (CGFloat(1.0), CGFloat(0.47), CGFloat(0.16))
    c.setFillColor(NSColor(red: orangeTone.0, green: orangeTone.1, blue: orangeTone.2, alpha: 1).cgColor)
    c.fill(CGRect(x: 0, y: 0, width: 1024, height: 1024))
    blob((1.0, 0.80, 0.20), 520, 820, 330)    // jaune ambré en haut, comme la flamme
    blob((1.0, 0.30, 0.50), 340, 470, 280)    // rose à gauche
    blob((0.46, 0.30, 1.0), 520, 220, 330)    // violet en bas
    blob(orangeTone, 690, 520, 220)           // orange à droite
    c.setBlendMode(.normal)
    c.endTransparencyLayer()

    img.unlockFocus()
    return img
}

func png(_ img: NSImage, _ px: Int, _ url: URL, badge: Bool = false) {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                               bytesPerRow: 0, bitsPerPixel: 0)!
    rep.size = NSSize(width: px, height: px)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    draw(CGFloat(px), badge: badge).draw(in: NSRect(x: 0, y: 0, width: px, height: px))
    NSGraphicsContext.restoreGraphicsState()
    try! rep.representation(using: .png, properties: [:])!.write(to: url)
}

let here = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()

func icns(_ name: String, badge: Bool) {
    let set = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("\(name).iconset")
    try? FileManager.default.removeItem(at: set)
    try! FileManager.default.createDirectory(at: set, withIntermediateDirectories: true)
    for base in [16, 32, 128, 256, 512] {
        png(NSImage(), base, set.appendingPathComponent("icon_\(base)x\(base).png"), badge: badge)
        png(NSImage(), base * 2, set.appendingPathComponent("icon_\(base)x\(base)@2x.png"), badge: badge)
    }
    let p = Process()
    p.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
    p.arguments = ["-c", "icns", set.path, "-o", here.appendingPathComponent("\(name).icns").path]
    try! p.run(); p.waitUntilExit()
    print(p.terminationStatus == 0 ? "écrit : \(here.path)/\(name).icns" : "iconutil a échoué pour \(name)")
}

png(NSImage(), 1024, here.appendingPathComponent("Lantern-1024.png"))
png(NSImage(), 1024, here.appendingPathComponent("LanternBadge-1024.png"), badge: true)
png(NSImage(), 512, here.appendingPathComponent("Lantern-logo.png"), badge: true)
icns("Lantern", badge: false)
icns("LanternBadge", badge: true)
