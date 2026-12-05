import Cocoa

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow!
    private var playerView: PlayerView!
    private var pending: [URL] = []
    private var exporter: Exporter?

    func applicationDidFinishLaunching(_ notification: Notification) {
        buildMenu()
        let rect = NSRect(x: 0, y: 0, width: 1260, height: 540)
        playerView = PlayerView(frame: rect)
        window = NSWindow(contentRect: rect,
                          styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                          backing: .buffered, defer: false)
        window.title = "Lantern"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isMovableByWindowBackground = true
        window.backgroundColor = .black
        window.contentView = playerView
        window.contentMinSize = NSSize(width: 480, height: 270)
        window.isReleasedWhenClosed = false
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(playerView)
        NSApp.activate(ignoringOtherApps: true)

        if let first = pending.first {
            playerView.open(first)
        } else if let arg = CommandLine.arguments.dropFirst().first(where: { !$0.hasPrefix("-") }),
                  FileManager.default.fileExists(atPath: arg) {
            playerView.open(URL(fileURLWithPath: arg))
        }
        pending = []
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        guard let first = urls.first else { return }
        if playerView == nil {
            pending = urls
        } else {
            playerView.open(first)
            window.makeKeyAndOrderFront(nil)
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    @objc func openDocument(_ sender: Any?) {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.message = "Choisir un fichier MLV"
        if panel.runModal() == .OK, let url = panel.url {
            playerView.open(url)
        }
    }

    @objc func exportMovie(_ sender: Any?) {
        guard exporter == nil, let url = playerView.currentURL else { return }
        playerView.pause()
        let e = Exporter(source: url, window: window)
        exporter = e
        e.start(look: playerView.currentLook) { [weak self] in
            self?.exporter = nil
        }
    }

    @objc func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(exportMovie(_:)) {
            return exporter == nil && playerView?.currentURL != nil
        }
        return true
    }

    @objc func togglePlay(_ sender: Any?) { playerView.togglePlay() }
    @objc func toggleLook(_ sender: Any?) { playerView.toggleLook() }
    @objc func toggleInfo(_ sender: Any?) { playerView.toggleInfo() }

    private func buildMenu() {
        let main = NSMenu()

        let appItem = NSMenuItem()
        let appMenu = NSMenu()
        appMenu.addItem(withTitle: "Masquer Lantern", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(withTitle: "Quitter Lantern", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu
        main.addItem(appItem)

        let fileItem = NSMenuItem()
        let fileMenu = NSMenu(title: "Fichier")
        fileMenu.addItem(withTitle: "Ouvrir…", action: #selector(openDocument(_:)), keyEquivalent: "o")
        fileMenu.addItem(withTitle: "Exporter en ProRes 4444…", action: #selector(exportMovie(_:)), keyEquivalent: "e")
        fileMenu.addItem(NSMenuItem.separator())
        fileMenu.addItem(withTitle: "Fermer", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        fileItem.submenu = fileMenu
        main.addItem(fileItem)

        let viewItem = NSMenuItem()
        let viewMenu = NSMenu(title: "Lecture")
        viewMenu.addItem(withTitle: "Lecture / pause (espace)", action: #selector(togglePlay(_:)), keyEquivalent: "")
        viewMenu.addItem(withTitle: "Log / Rec.709 (L)", action: #selector(toggleLook(_:)), keyEquivalent: "")
        viewMenu.addItem(withTitle: "Informations (I)", action: #selector(toggleInfo(_:)), keyEquivalent: "")
        viewMenu.addItem(NSMenuItem.separator())
        let full = viewMenu.addItem(withTitle: "Plein écran", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f")
        full.keyEquivalentModifierMask = [.command, .control]
        viewItem.submenu = viewMenu
        main.addItem(viewItem)

        NSApp.mainMenu = main
    }
}
