// Dessine l'icône de Lantern et écrit player/icon/Lantern.icns, ainsi que
// LanternBadge.icns : la lanterne seule, sans fond, que macOS pose sur
// l'icône des fichiers .mlv (UTTypeIcons dans Info.plist).
//   swift player/icon/make-icon.swift
// Une lanterne anthracite, un diaphragme d'objectif dans sa vitre, sur fond orange.
import AppKit

func draw(_ s: CGFloat, badge: Bool = false) -> NSImage {
    let img = NSImage(size: NSSize(width: s, height: s))
    img.lockFocus()
    let c = NSGraphicsContext.current!.cgContext
    let k = s / 1024
    c.scaleBy(x: k, y: k)

    if badge {
        // la lanterne occupe x 325..699, y 206..833 : on la centre et l'agrandit
        let f: CGFloat = 1024 / 700
        c.translateBy(x: 512, y: 512); c.scaleBy(x: f, y: f); c.translateBy(x: -512, y: -520)
    }
    let rgb = CGColorSpaceCreateDeviceRGB()
    // gris anthracite des pièces de la lanterne, et la lumière de la vitre
    let ink = NSColor(red: 0.20, green: 0.19, blue: 0.18, alpha: 1).cgColor
    let light = NSColor(red: 1.0, green: 0.93, blue: 0.76, alpha: 1).cgColor
    let orange = NSColor(red: 0.98, green: 0.55, blue: 0.13, alpha: 1).cgColor

    if !badge {
        // fond : carré arrondi macOS, orange, avec un léger grain de papier
        let inset: CGFloat = 100
        let box = CGRect(x: inset, y: inset, width: 1024 - 2 * inset, height: 1024 - 2 * inset)
        let shape = CGPath(roundedRect: box, cornerWidth: 185, cornerHeight: 185, transform: nil)
        c.saveGState()
        c.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: NSColor.black.withAlphaComponent(0.35).cgColor)
        c.addPath(shape); c.setFillColor(orange); c.fillPath()
        c.restoreGState()
        c.saveGState()
        c.addPath(shape); c.clip()
        let warm = CGGradient(colorsSpace: rgb, colors: [
            NSColor(red: 1.0, green: 0.66, blue: 0.22, alpha: 1).cgColor,
            NSColor(red: 0.93, green: 0.42, blue: 0.08, alpha: 1).cgColor] as CFArray, locations: [0, 1])!
        c.drawLinearGradient(warm, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])
        var seed: UInt64 = 7
        func rnd() -> CGFloat {
            seed = seed &* 6364136223846793005 &+ 1442695040888963407
            return CGFloat(seed >> 33) / CGFloat(1 << 31)
        }
        for _ in 0..<2500 {
            let dark = rnd() < 0.5
            c.setFillColor((dark ? NSColor.black : NSColor.white).withAlphaComponent(0.05 + 0.05 * rnd()).cgColor)
            let r = 1.5 + 3 * rnd()
            c.fillEllipse(in: CGRect(x: 100 + 824 * rnd(), y: 100 + 824 * rnd(), width: r, height: r))
        }
        c.restoreGState()
    }

    c.setFillColor(ink); c.setStrokeColor(ink)
    c.setLineCap(.round); c.setLineJoin(.round)

    // anneau de suspension, chapeau
    c.setLineWidth(18)
    c.strokeEllipse(in: CGRect(x: 484, y: 768, width: 56, height: 56))
    c.addPath(CGPath(roundedRect: CGRect(x: 464, y: 726, width: 96, height: 46), cornerWidth: 10, cornerHeight: 10, transform: nil))
    c.fillPath()
    let shoulder = CGMutablePath()
    shoulder.move(to: CGPoint(x: 398, y: 690)); shoulder.addLine(to: CGPoint(x: 626, y: 690))
    shoulder.addLine(to: CGPoint(x: 566, y: 734)); shoulder.addLine(to: CGPoint(x: 458, y: 734)); shoulder.closeSubpath()
    c.addPath(shoulder); c.fillPath()

    // vitre éclairée, dans son cadre
    let glass = CGRect(x: 404, y: 344, width: 216, height: 340)
    let glassPath = CGPath(roundedRect: glass, cornerWidth: 44, cornerHeight: 44, transform: nil)
    c.addPath(glassPath); c.setFillColor(light); c.fillPath()
    c.setFillColor(ink)
    c.setLineWidth(30); c.addPath(glassPath); c.strokePath()

    // garde de chaque côté
    c.setLineWidth(22)
    for side: CGFloat in [-1, 1] {
        let g = CGMutablePath()
        g.move(to: CGPoint(x: 512 + side * 128, y: 640))
        g.addCurve(to: CGPoint(x: 512 + side * 176, y: 560), control1: CGPoint(x: 512 + side * 168, y: 630), control2: CGPoint(x: 512 + side * 176, y: 600))
        g.addLine(to: CGPoint(x: 512 + side * 176, y: 450))
        g.addCurve(to: CGPoint(x: 512 + side * 128, y: 380), control1: CGPoint(x: 512 + side * 176, y: 410), control2: CGPoint(x: 512 + side * 168, y: 388))
        c.addPath(g)
    }
    c.strokePath()

    // diaphragme d'objectif au centre de la vitre
    let center = CGPoint(x: 512, y: 514)
    let R: CGFloat = 82
    c.fillEllipse(in: CGRect(x: center.x - R, y: center.y - R, width: 2 * R, height: 2 * R))
    // ouverture hexagonale, lamelles en courbes douces jusqu'au bord
    let r: CGFloat = 34
    let hex = (0..<6).map { i -> CGPoint in
        let t = CGFloat(i) * .pi / 3 + .pi / 6
        return CGPoint(x: center.x + r * cos(t), y: center.y + r * sin(t))
    }
    c.saveGState()
    c.addEllipse(in: CGRect(x: center.x - R + 5, y: center.y - R + 5, width: 2 * R - 10, height: 2 * R - 10)); c.clip()
    c.setFillColor(light)
    c.addLines(between: hex); c.closePath(); c.fillPath()
    c.setStrokeColor(light); c.setLineWidth(6); c.setLineCap(.round)
    for i in 0..<6 {
        let p0 = hex[i], p1 = hex[(i + 1) % 6]
        let d = CGPoint(x: p1.x - p0.x, y: p1.y - p0.y)
        let n = hypot(d.x, d.y)
        let ux = d.x / n, uy = d.y / n
        // le prolongement du côté, courbé vers l'extérieur, jusqu'au-delà du bord
        let end = CGPoint(x: p0.x + ux * (R + 40), y: p0.y + uy * (R + 40))
        let mid = CGPoint(x: (p0.x + end.x) / 2, y: (p0.y + end.y) / 2)
        let bend: CGFloat = 0.16 * (R + 40)
        let ctrl = CGPoint(x: mid.x + uy * bend, y: mid.y - ux * bend)
        c.move(to: p0); c.addQuadCurve(to: end, control: ctrl)
    }
    c.strokePath()
    c.restoreGState()

    // col, socle et pied
    c.setFillColor(ink)
    c.fill(CGRect(x: 456, y: 300, width: 112, height: 40))
    c.addPath(CGPath(roundedRect: CGRect(x: 400, y: 262, width: 224, height: 42), cornerWidth: 12, cornerHeight: 12, transform: nil))
    c.fillPath()
    c.addPath(CGPath(roundedRect: CGRect(x: 368, y: 206, width: 288, height: 30), cornerWidth: 8, cornerHeight: 8, transform: nil))
    c.fillPath()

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
icns("Lantern", badge: false)
icns("LanternBadge", badge: true)
