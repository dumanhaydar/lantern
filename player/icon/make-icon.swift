// Dessine l'icône de Lantern et écrit player/icon/Lantern.icns, ainsi que
// LanternBadge.icns : la lanterne seule, sans fond, que macOS pose sur
// l'icône des fichiers .mlv (UTTypeIcons dans Info.plist).
//   swift player/icon/make-icon.swift
// Une lanterne dont la vitre est une image de film, sur fond nuit.
import AppKit

func draw(_ s: CGFloat, badge: Bool = false) -> NSImage {
    let img = NSImage(size: NSSize(width: s, height: s))
    img.lockFocus()
    let c = NSGraphicsContext.current!.cgContext
    let k = s / 1024
    c.scaleBy(x: k, y: k)

    if badge {
        // la lanterne occupe x 392..632, y 238..822 : on la centre et l'agrandit
        let f: CGFloat = 1024 / 640
        c.translateBy(x: 512, y: 512); c.scaleBy(x: f, y: f); c.translateBy(x: -512, y: -530)
    }
    let rgb = CGColorSpaceCreateDeviceRGB()
    if !badge {
    // fond : carré arrondi macOS, dégradé nuit
    let inset: CGFloat = 100
    let box = CGRect(x: inset, y: inset, width: 1024 - 2 * inset, height: 1024 - 2 * inset)
    let shape = CGPath(roundedRect: box, cornerWidth: 185, cornerHeight: 185, transform: nil)
    c.saveGState()
    c.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: NSColor.black.withAlphaComponent(0.45).cgColor)
    c.addPath(shape); c.setFillColor(NSColor.black.cgColor); c.fillPath()
    c.restoreGState()
    c.saveGState()
    c.addPath(shape); c.clip()
    let night = CGGradient(colorsSpace: rgb, colors: [
        NSColor(red: 0.13, green: 0.12, blue: 0.16, alpha: 1).cgColor,
        NSColor(red: 0.04, green: 0.04, blue: 0.06, alpha: 1).cgColor] as CFArray, locations: [0, 1])!
    c.drawLinearGradient(night, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])
    // halo chaud autour de la flamme
    let glow = CGGradient(colorsSpace: rgb, colors: [
        NSColor(red: 1.0, green: 0.62, blue: 0.18, alpha: 0.55).cgColor,
        NSColor(red: 1.0, green: 0.45, blue: 0.10, alpha: 0.0).cgColor] as CFArray, locations: [0, 1])!
    c.drawRadialGradient(glow, startCenter: CGPoint(x: 512, y: 470), startRadius: 0,
                         endCenter: CGPoint(x: 512, y: 470), endRadius: 420, options: [])
    c.restoreGState()
    }

    // sur la page blanche d'un fichier, le métal clair se verrait mal : bronze foncé
    let metal = (badge ? NSColor(red: 0.36, green: 0.27, blue: 0.20, alpha: 1) : NSColor(red: 0.86, green: 0.80, blue: 0.70, alpha: 1)).cgColor
    c.setStrokeColor(metal); c.setFillColor(metal)

    // anse
    c.setLineWidth(26); c.setLineCap(.round)
    c.addArc(center: CGPoint(x: 512, y: 760), radius: 62, startAngle: 0.15 * .pi, endAngle: 0.85 * .pi, clockwise: false)
    c.strokePath()
    // chapeau
    let cap = CGMutablePath()
    cap.move(to: CGPoint(x: 400, y: 680)); cap.addLine(to: CGPoint(x: 624, y: 680))
    cap.addLine(to: CGPoint(x: 572, y: 745)); cap.addLine(to: CGPoint(x: 452, y: 745)); cap.closeSubpath()
    c.addPath(cap); c.fillPath()
    // socle
    c.addPath(CGPath(roundedRect: CGRect(x: 392, y: 238, width: 240, height: 46), cornerWidth: 14, cornerHeight: 14, transform: nil))
    c.fillPath()

    // vitre : une image de film, perforations de chaque côté
    let glass = CGRect(x: 412, y: 296, width: 200, height: 372)
    c.saveGState()
    c.addPath(CGPath(roundedRect: glass, cornerWidth: 26, cornerHeight: 26, transform: nil)); c.clip()
    let warm = CGGradient(colorsSpace: rgb, colors: [
        NSColor(red: 1.0, green: 0.86, blue: 0.48, alpha: 1).cgColor,
        NSColor(red: 0.98, green: 0.52, blue: 0.14, alpha: 1).cgColor] as CFArray, locations: [0, 1])!
    c.drawLinearGradient(warm, start: CGPoint(x: 512, y: 668), end: CGPoint(x: 512, y: 296), options: [])
    // flamme
    let flame = CGMutablePath()
    flame.move(to: CGPoint(x: 512, y: 590))
    flame.addCurve(to: CGPoint(x: 512, y: 380), control1: CGPoint(x: 610, y: 500), control2: CGPoint(x: 580, y: 380))
    flame.addCurve(to: CGPoint(x: 512, y: 590), control1: CGPoint(x: 444, y: 380), control2: CGPoint(x: 414, y: 500))
    c.addPath(flame); c.setFillColor(NSColor(red: 1, green: 0.98, blue: 0.90, alpha: 1).cgColor); c.fillPath()
    // bandes de perforations
    c.setFillColor(NSColor(red: 0.10, green: 0.08, blue: 0.08, alpha: 1).cgColor)
    c.fill(CGRect(x: 412, y: 296, width: 34, height: 372))
    c.fill(CGRect(x: 578, y: 296, width: 34, height: 372))
    c.setFillColor(NSColor(red: 1.0, green: 0.80, blue: 0.45, alpha: 1).cgColor)
    var y: CGFloat = 312
    while y < 650 {
        c.addPath(CGPath(roundedRect: CGRect(x: 420, y: y, width: 18, height: 24), cornerWidth: 5, cornerHeight: 5, transform: nil))
        c.addPath(CGPath(roundedRect: CGRect(x: 586, y: y, width: 18, height: 24), cornerWidth: 5, cornerHeight: 5, transform: nil))
        y += 44
    }
    c.fillPath()
    c.restoreGState()
    // montants de la cage
    c.setStrokeColor(metal); c.setLineWidth(18)
    c.addPath(CGPath(roundedRect: glass, cornerWidth: 26, cornerHeight: 26, transform: nil)); c.strokePath()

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
