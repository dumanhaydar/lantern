import Cocoa
import UniformTypeIdentifiers

/// Export ProRes 4444 : lance l'outil cinem-mlv rangé dans l'app, dans un
/// processus à part, et suit sa progression dans une feuille.
final class Exporter: NSObject {
    private weak var window: NSWindow?
    private let source: URL
    private var process: Process?
    private var sheet: NSWindow?
    private let bar = NSProgressIndicator()
    private let label = NSTextField(labelWithString: "Préparation…")
    private var output: URL?
    private var cancelled = false
    private var lastError = ""
    private var pendingText = ""
    private var onFinish: (() -> Void)?

    private let lookPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let qualityPopup = NSPopUpButton(frame: .zero, pullsDown: false)

    init(source: URL, window: NSWindow) {
        self.source = source
        self.window = window
    }

    static var tool: URL {
        Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/cinem-mlv")
    }

    /// Demande où enregistrer, puis exporte. `look` : 0 = Log, 1 = Rec.709.
    func start(look: Int32, onFinish: @escaping () -> Void) {
        self.onFinish = onFinish
        guard let window = window else { return }
        guard FileManager.default.isExecutableFile(atPath: Exporter.tool.path) else {
            alert("Export impossible", "L'outil d'export est absent de l'application. Reconstruire avec player/build.sh.")
            onFinish()
            return
        }

        let panel = NSSavePanel()
        panel.title = "Exporter en ProRes 4444"
        panel.prompt = "Exporter"
        panel.allowedContentTypes = [.quickTimeMovie]
        panel.canCreateDirectories = true
        panel.nameFieldStringValue = source.deletingPathExtension().lastPathComponent + ".mov"
        panel.directoryURL = FileManager.default.urls(for: .moviesDirectory, in: .userDomainMask).first
        panel.accessoryView = accessory(look: look)
        panel.beginSheetModal(for: window) { [weak self] response in
            guard let self = self else { return }
            guard response == .OK, let url = panel.url else {
                self.onFinish?()
                return
            }
            self.run(to: url)
        }
    }

    private func accessory(look: Int32) -> NSView {
        lookPopup.addItems(withTitles: ["Log (ARRI LogC3, à étalonner)", "Rec.709 (prêt à voir)"])
        lookPopup.selectItem(at: look == 0 ? 0 : 1)
        qualityPopup.addItems(withTitles: ["Maximale (plus lourd)", "Normale", "Légère"])
        qualityPopup.selectItem(at: 1)

        let grid = NSGridView(views: [
            [NSTextField(labelWithString: "Rendu :"), lookPopup],
            [NSTextField(labelWithString: "Qualité :"), qualityPopup],
        ])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowSpacing = 8
        grid.translatesAutoresizingMaskIntoConstraints = false
        let box = NSView(frame: NSRect(x: 0, y: 0, width: 360, height: 76))
        box.addSubview(grid)
        NSLayoutConstraint.activate([
            grid.centerXAnchor.constraint(equalTo: box.centerXAnchor),
            grid.centerYAnchor.constraint(equalTo: box.centerYAnchor),
        ])
        return box
    }

    private func run(to url: URL) {
        output = url
        let look = lookPopup.indexOfSelectedItem == 0 ? "log" : "rec709"
        let quality = ["1", "2", "4"][max(0, qualityPopup.indexOfSelectedItem)]

        let p = Process()
        p.executableURL = Exporter.tool
        // -y : le panneau d'enregistrement a déjà demandé s'il fallait remplacer
        p.arguments = ["export", source.path, "-o", url.path, "--look", look, "--quality", quality, "-y"]
        let err = Pipe()
        p.standardError = err
        p.standardOutput = FileHandle.nullDevice
        err.fileHandleForReading.readabilityHandler = { [weak self] h in
            let data = h.availableData
            guard !data.isEmpty, let text = String(data: data, encoding: .utf8) else { return }
            DispatchQueue.main.async { self?.consume(text) }
        }
        p.terminationHandler = { [weak self] p in
            err.fileHandleForReading.readabilityHandler = nil
            DispatchQueue.main.async { self?.finished(status: p.terminationStatus) }
        }
        showSheet()
        do {
            try p.run()
            process = p
        } catch {
            closeSheet()
            alert("Export impossible", error.localizedDescription)
            onFinish?()
        }
    }

    /// Lit la sortie de cinem-mlv : « 12/124 images, 30.1 i/s » et « erreur : … ».
    private func consume(_ text: String) {
        pendingText += text
        let parts = pendingText.components(separatedBy: CharacterSet(charactersIn: "\r\n"))
        pendingText = parts.last ?? ""
        for line in parts.dropLast() + [pendingText] {
            let t = line.trimmingCharacters(in: .whitespaces)
            if t.hasPrefix("erreur") {
                lastError = t
            }
            let words = t.split(separator: " ")
            if let first = words.first, words.count >= 2, words[1].hasPrefix("images"),
               case let nums = first.split(separator: "/"), nums.count == 2,
               let done = Double(nums[0]), let total = Double(nums[1]), total > 0 {
                bar.doubleValue = done / total
                var status = "\(Int(done)) / \(Int(total)) images"
                if words.count >= 4, let fps = Double(words[2]), fps > 0 {
                    let left = Int(((total - done) / fps).rounded())
                    status += String(format: ", %.0f i/s, ", fps) + (left >= 60 ? "\(left / 60) min \(left % 60) s" : "\(left) s") + " restantes"
                }
                label.stringValue = status
            }
        }
    }

    private func finished(status: Int32) {
        process = nil
        closeSheet()
        defer { onFinish?() }
        guard let out = output else { return }
        if cancelled {
            try? FileManager.default.removeItem(at: out)
            return
        }
        if status != 0 {
            try? FileManager.default.removeItem(at: out)
            alert("L'export a échoué", lastError.isEmpty ? "cinem-mlv s'est arrêté (code \(status))." : lastError)
            return
        }
        let a = NSAlert()
        a.messageText = "Export terminé"
        a.informativeText = out.lastPathComponent
        a.addButton(withTitle: "Afficher dans le Finder")
        a.addButton(withTitle: "OK")
        if a.runModal() == .alertFirstButtonReturn {
            NSWorkspace.shared.activateFileViewerSelecting([out])
        }
    }

    // MARK: feuille de progression

    private func showSheet() {
        guard let window = window else { return }
        let content = NSView(frame: NSRect(x: 0, y: 0, width: 420, height: 130))
        let title = NSTextField(labelWithString: "Export de \(source.lastPathComponent)")
        title.font = .boldSystemFont(ofSize: 13)
        title.frame = NSRect(x: 20, y: 92, width: 380, height: 18)
        bar.frame = NSRect(x: 20, y: 64, width: 380, height: 20)
        bar.style = .bar
        bar.isIndeterminate = false
        bar.minValue = 0
        bar.maxValue = 1
        bar.doubleValue = 0
        label.frame = NSRect(x: 20, y: 40, width: 380, height: 16)
        label.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        label.textColor = .secondaryLabelColor
        let cancel = NSButton(title: "Annuler", target: self, action: #selector(cancel(_:)))
        cancel.keyEquivalent = "\u{1b}"
        cancel.frame = NSRect(x: 310, y: 8, width: 96, height: 28)
        [title, bar, label, cancel].forEach(content.addSubview)
        let s = NSWindow(contentRect: content.frame, styleMask: [.titled], backing: .buffered, defer: false)
        s.contentView = content
        sheet = s
        window.beginSheet(s)
    }

    private func closeSheet() {
        if let s = sheet {
            window?.endSheet(s)
            sheet = nil
        }
    }

    @objc private func cancel(_ sender: Any?) {
        cancelled = true
        label.stringValue = "Annulation…"
        process?.terminate()
    }

    private func alert(_ title: String, _ text: String) {
        let a = NSAlert()
        a.messageText = title
        a.informativeText = text
        a.runModal()
    }
}
