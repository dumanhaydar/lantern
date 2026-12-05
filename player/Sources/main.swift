// Lantern : lecteur MLV pour macOS. Licence GPL v2 ou ultérieure.
import Cocoa

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
