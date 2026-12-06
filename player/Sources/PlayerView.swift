import AVFoundation
import Cocoa

/// La fenêtre du lecteur : l'image, une barre de défilement, le temps.
///
/// Lecture : les images sont décodées en avance, en demi-taille, sur plusieurs
/// fils. À l'arrêt, l'image affichée est refaite en pleine taille.
/// Tout l'état est tenu sur le fil principal.
final class PlayerView: NSView {
    private let imageView = NSView()
    private let hud = NSVisualEffectView()
    private let playButton = NSButton()
    private var tracking: NSTrackingArea?
    private var hideTimer: Timer?
    private var controlsVisible = false
    private let slider = NSSlider(value: 0, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let timeLabel = NSTextField(labelWithString: "")
    private let infoLabel = NSTextField(wrappingLabelWithString: "")
    private let hintLabel = NSTextField(labelWithString: "Déposez un fichier MLV ici, ou Fichier > Ouvrir")

    private var clip: MlvClip?
    private var sound: AVAudioPlayer?       // son de la prise, calé sur l'image affichée
    private var look: Int32 = 1          // 0 = Log, 1 = Rec.709
    private var generation = 0           // change à chaque fois que les images en attente ne valent plus rien
    private var current = 0              // image affichée

    // lecture
    private var playing = false
    private var timer: Timer?
    private var clockStart: CFTimeInterval = 0
    private var clockFrame = 0
    private var shown = -1
    private var cache: [Int: CGImage] = [:]
    private var inflight = Set<Int>()
    private let lookahead = 16
    private let maxJobs = max(2, ProcessInfo.processInfo.activeProcessorCount - 2)
    private let decodeQueue = DispatchQueue(label: "cinem.decode", qos: .userInitiated, attributes: .concurrent)

    // image arrêtée
    private var stillWanted = -1
    private var stillBusy = false

    override init(frame: NSRect) {
        super.init(frame: frame)
        setup()
    }

    required init?(coder: NSCoder) {
        super.init(coder: coder)
        setup()
    }

    private func setup() {
        wantsLayer = true
        layer?.backgroundColor = NSColor.black.cgColor

        let host = CALayer()
        host.contentsGravity = .resizeAspect
        host.backgroundColor = NSColor.black.cgColor
        host.minificationFilter = .trilinear
        imageView.layer = host
        imageView.wantsLayer = true
        addSubview(imageView)

        // commandes flottantes, en bas, comme QuickTime
        hud.material = .hudWindow
        hud.blendingMode = .withinWindow
        hud.state = .active
        hud.wantsLayer = true
        hud.layer?.cornerRadius = 12
        hud.layer?.masksToBounds = true
        addSubview(hud)

        playButton.bezelStyle = .regularSquare
        playButton.isBordered = false
        playButton.imagePosition = .imageOnly
        playButton.contentTintColor = .white
        playButton.target = self
        playButton.action = #selector(playButtonPressed(_:))
        playButton.refusesFirstResponder = true
        hud.addSubview(playButton)

        slider.target = self
        slider.action = #selector(sliderMoved(_:))
        slider.isContinuous = true
        slider.refusesFirstResponder = true
        slider.isEnabled = false
        slider.controlSize = .small
        hud.addSubview(slider)

        timeLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        timeLabel.textColor = .white
        timeLabel.alignment = .right
        timeLabel.lineBreakMode = .byClipping
        hud.addSubview(timeLabel)

        infoLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        infoLabel.textColor = .white
        infoLabel.drawsBackground = true
        infoLabel.backgroundColor = NSColor.black.withAlphaComponent(0.6)
        infoLabel.isHidden = true
        addSubview(infoLabel)

        hintLabel.textColor = .gray
        hintLabel.alignment = .center
        addSubview(hintLabel)

        updatePlayButton()
        hud.isHidden = true
        registerForDraggedTypes([.fileURL])
    }

    override var acceptsFirstResponder: Bool { true }
    override var mouseDownCanMoveWindow: Bool { true }

    override func layout() {
        super.layout()
        imageView.frame = bounds
        let hudWidth = min(640, max(260, bounds.width - 40))
        let hudHeight: CGFloat = 40
        hud.frame = NSRect(x: (bounds.width - hudWidth) / 2, y: 16, width: hudWidth, height: hudHeight)
        let labelWidth: CGFloat = 190
        playButton.frame = NSRect(x: 10, y: 6, width: 28, height: 28)
        slider.frame = NSRect(x: 44, y: 10, width: max(40, hudWidth - 44 - labelWidth - 18), height: 20)
        timeLabel.frame = NSRect(x: hudWidth - labelWidth - 12, y: 12, width: labelWidth, height: 16)
        hintLabel.frame = NSRect(x: 0, y: bounds.midY - 10, width: bounds.width, height: 20)
        let size = infoLabel.sizeThatFits(NSSize(width: 420, height: 400))
        // sous les boutons de la fenêtre
        infoLabel.frame = NSRect(x: 12, y: bounds.height - size.height - 40, width: size.width + 8, height: size.height)
    }

    // MARK: commandes flottantes

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let t = tracking { removeTrackingArea(t) }
        let t = NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                               owner: self, userInfo: nil)
        addTrackingArea(t)
        tracking = t
    }

    override func mouseMoved(with event: NSEvent) { revealControls() }
    override func mouseEntered(with event: NSEvent) { revealControls() }
    override func mouseExited(with event: NSEvent) {
        if playing { setControls(visible: false) }
    }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 {
            window?.toggleFullScreen(nil)
        } else {
            super.mouseDown(with: event)
        }
    }

    /// Montre les commandes, puis les cache après un moment sans bouger la souris
    /// pendant la lecture.
    private func revealControls() {
        setControls(visible: true)
        scheduleHide()
    }

    private func scheduleHide() {
        hideTimer?.invalidate()
        hideTimer = nil
        guard playing else { return }
        hideTimer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: false) { [weak self] _ in
            guard let self = self, self.playing else { return }
            self.setControls(visible: false)
        }
    }

    private func setControls(visible: Bool) {
        let show = visible && clip != nil
        guard show != controlsVisible else { return }
        controlsVisible = show
        if show { hud.isHidden = false }
        let alpha: CGFloat = show ? 1 : 0
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = show ? 0.15 : 0.4
            hud.animator().alphaValue = alpha
            for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                window?.standardWindowButton(kind)?.animator().alphaValue = alpha
            }
        }, completionHandler: { [weak self] in
            guard let self = self, !self.controlsVisible else { return }
            self.hud.isHidden = true
        })
        if !show, window?.styleMask.contains(.fullScreen) == true {
            NSCursor.setHiddenUntilMouseMoves(true)
        }
    }

    private func updatePlayButton() {
        let name = playing ? "pause.fill" : "play.fill"
        let config = NSImage.SymbolConfiguration(pointSize: 16, weight: .regular)
        playButton.image = NSImage(systemSymbolName: name, accessibilityDescription: playing ? "Pause" : "Lecture")?
            .withSymbolConfiguration(config)
    }

    @objc private func playButtonPressed(_ sender: Any?) {
        togglePlay()
    }

    /// Donne à la fenêtre les proportions de l'image, en tenant dans l'écran.
    private func fitWindow(to clip: MlvClip) {
        guard let window = window, !window.styleMask.contains(.fullScreen),
              clip.info.width > 0, clip.info.height > 0 else { return }
        let aspect = NSSize(width: CGFloat(clip.info.width), height: CGFloat(clip.info.height))
        let screen = (window.screen ?? NSScreen.main)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        var width = min(max(window.frame.width, 640), screen.width * 0.9)
        var height = width * aspect.height / aspect.width
        if height > screen.height * 0.9 {
            height = screen.height * 0.9
            width = height * aspect.width / aspect.height
        }
        window.contentAspectRatio = aspect
        var frame = window.frame
        let center = NSPoint(x: frame.midX, y: frame.midY)
        frame.size = window.frameRect(forContentRect: NSRect(x: 0, y: 0, width: width, height: height)).size
        frame.origin = NSPoint(x: center.x - frame.width / 2, y: center.y - frame.height / 2)
        window.setFrame(window.constrainFrameRect(frame, to: window.screen), display: true, animate: false)
    }

    // MARK: ouverture

    func open(_ url: URL) {
        stop()
        do {
            let c = try MlvClip(url: url, look: look)
            guard c.frameCount > 0 else {
                throw MlvClip.OpenError(message: "le fichier ne contient aucune image")
            }
            generation += 1
            cache.removeAll()
            inflight.removeAll()
            clip = c
            sound = c.audioWAV().flatMap { try? AVAudioPlayer(data: $0) }
            sound?.prepareToPlay()
            current = 0
            hintLabel.isHidden = true
            slider.isEnabled = true
            slider.minValue = 0
            slider.maxValue = Double(max(c.frameCount - 1, 1))
            window?.title = url.lastPathComponent
            window?.representedURL = url
            updateInfo()
            fitWindow(to: c)
            revealControls()
            showStill(0)
        } catch let e as MlvClip.OpenError {
            alert("Impossible d'ouvrir \(url.lastPathComponent)", e.message)
        } catch {
            alert("Impossible d'ouvrir \(url.lastPathComponent)", "\(error)")
        }
    }

    private func alert(_ title: String, _ text: String) {
        let a = NSAlert()
        a.messageText = title
        a.informativeText = text
        a.runModal()
    }

    // MARK: affichage

    private func show(_ image: CGImage) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        imageView.layer?.contents = image
        CATransaction.commit()
    }

    private func updateBar() {
        guard let clip = clip else {
            timeLabel.stringValue = ""
            return
        }
        slider.doubleValue = Double(current)
        let base = max(1, Int(clip.fps.rounded()))
        let s = current / base
        let tc = String(format: "%02d:%02d:%02d", s / 60, s % 60, current % base)
        timeLabel.stringValue = "\(tc)   \(current + 1) / \(clip.frameCount)   \(look == 0 ? "Log" : "Rec.709")"
    }

    private func updateInfo() {
        guard let clip = clip else { return }
        let i = clip.info
        var lines = [clip.url.lastPathComponent]
        lines.append("\(i.width) x \(i.height), \(String(format: "%.3f", clip.fps)) i/s, \(i.frames) images")
        lines.append("\(i.bits_per_pixel) bits" + (i.compressed != 0 ? ", compression sans perte" : ", non compressé"))
        var expo = "ISO \(i.iso)"
        if i.shutter_us > 0 {
            expo += String(format: ", 1/%.0f s", 1_000_000.0 / Double(i.shutter_us))
        }
        if i.kelvin > 0 {
            expo += ", \(i.kelvin) K"
        }
        lines.append(expo)
        if let f = sound?.format {
            lines.append("son : \(f.channelCount == 1 ? "mono" : "\(f.channelCount) voies"), \(Int(f.sampleRate)) Hz")
        }
        let cam = clip.camera
        if !cam.isEmpty { lines.append(cam) }
        let lens = clip.lens
        if !lens.isEmpty { lines.append(lens) }
        infoLabel.stringValue = lines.joined(separator: "\n")
        needsLayout = true
    }

    // MARK: commandes

    /// Le fichier affiché et son rendu, pour l'export.
    var currentURL: URL? { clip?.url }
    var currentLook: Int32 { look }

    func pause() { stop() }

    func togglePlay() {
        if playing { stop() } else { play() }
    }

    func toggleLook() {
        look = (look == 0) ? 1 : 0
        guard let clip = clip else { return }
        clip.setLook(look, exposure: 0)
        generation += 1
        cache.removeAll()
        inflight.removeAll()
        updateBar()
        if !playing {
            showStill(current)
        }
    }

    func toggleInfo() {
        infoLabel.isHidden.toggle()
        needsLayout = true
    }

    private func step(_ delta: Int) {
        guard let clip = clip else { return }
        stop()
        showStill(min(max(current + delta, 0), clip.frameCount - 1))
    }

    @objc private func sliderMoved(_ sender: NSSlider) {
        guard clip != nil else { return }
        stop()
        showStill(Int(sender.doubleValue.rounded()))
    }

    override func keyDown(with event: NSEvent) {
        if event.modifierFlags.contains(.command) {
            super.keyDown(with: event)
            return
        }
        switch event.keyCode {
        case 49: togglePlay()                                   // espace
        case 123: step(event.modifierFlags.contains(.shift) ? -10 : -1)   // flèche gauche
        case 124: step(event.modifierFlags.contains(.shift) ? 10 : 1)     // flèche droite
        case 115: step(-1_000_000)                              // début
        case 119: step(1_000_000)                               // fin
        default:
            switch event.charactersIgnoringModifiers?.lowercased() {
            case "l": toggleLook()
            case "i": toggleInfo()
            case "f": window?.toggleFullScreen(nil)
            default: super.keyDown(with: event)
            }
        }
    }

    // MARK: lecture

    private func play() {
        guard let clip = clip, !playing else { return }
        playing = true
        generation += 1
        cache.removeAll()
        inflight.removeAll()
        if current >= clip.frameCount - 1 {
            current = 0
        }
        shown = current - 1
        clockFrame = current
        clockStart = CACurrentMediaTime()
        startSound(at: current)
        prefetch(from: current)
        updatePlayButton()
        scheduleHide()
        let t = Timer(timeInterval: 1.0 / 120.0, repeats: true) { [weak self] _ in
            self?.tick()
        }
        RunLoop.main.add(t, forMode: .common)
        timer = t
    }

    /// Lance le son à l'instant de l'image `frame`.
    private func startSound(at frame: Int) {
        guard let sound = sound, let clip = clip else { return }
        sound.currentTime = Double(frame) / clip.fps
        if !sound.isPlaying { sound.play() }
    }

    private func stop() {
        guard playing else { return }
        playing = false
        timer?.invalidate()
        timer = nil
        sound?.pause()
        updatePlayButton()
        hideTimer?.invalidate()
        setControls(visible: true)
        generation += 1
        cache.removeAll()
        inflight.removeAll()
        showStill(current)
    }

    private func tick() {
        guard playing, let clip = clip else { return }
        let n = clip.frameCount
        let now = CACurrentMediaTime()
        var want = clockFrame + Int((now - clockStart) * clip.fps)
        if want >= n {
            // fin du fichier : on reprend au début
            want = 0
            clockFrame = 0
            clockStart = now
            shown = -1
            startSound(at: 0)
        }
        if want > shown + 1 && (cache[shown + 1] == nil || cache[want] == nil) {
            // le décodage est en retard : on attend l'image suivante plutôt que d'en sauter
            want = shown + 1
            clockFrame = want
            clockStart = now
            startSound(at: want)
        }
        if want != shown, let image = cache[want] {
            show(image)
            shown = want
            current = want
            updateBar()
        }
        prefetch(from: max(want, 0))
    }

    private func prefetch(from first: Int) {
        guard let clip = clip else { return }
        let n = clip.frameCount
        let span = min(lookahead, n)
        // on ne garde que la fenêtre devant l'image courante
        for key in Array(cache.keys) where ((key - first + n) % n) >= span && key != shown {
            cache.removeValue(forKey: key)
        }
        for k in 0..<span {
            if inflight.count >= maxJobs { break }
            let index = (first + k) % n
            if cache[index] != nil || inflight.contains(index) { continue }
            inflight.insert(index)
            let gen = generation
            decodeQueue.async { [weak self] in
                let image = clip.render(frame: index, half: true)
                DispatchQueue.main.async {
                    guard let self = self, self.generation == gen else { return }
                    self.inflight.remove(index)
                    if let image = image, self.playing {
                        self.cache[index] = image
                    }
                }
            }
        }
    }

    // MARK: image arrêtée

    /// Affiche l'image `frame` : d'abord en demi-taille, tout de suite, puis en
    /// pleine taille si on ne bouge plus.
    private func showStill(_ frame: Int) {
        current = frame
        stillWanted = frame
        updateBar()
        pumpStill()
    }

    private func pumpStill() {
        guard !stillBusy, !playing, let clip = clip, stillWanted >= 0 else { return }
        let frame = stillWanted
        let gen = generation
        stillBusy = true
        decodeQueue.async { [weak self] in
            let half = clip.render(frame: frame, half: true)
            DispatchQueue.main.async {
                guard let self = self else { return }
                let valid = self.generation == gen && !self.playing
                if valid, let half = half {
                    self.show(half)
                }
                if !valid || self.stillWanted != frame {
                    self.stillBusy = false
                    self.pumpStill()
                    return
                }
                self.decodeQueue.async {
                    let full = clip.render(frame: frame, half: false)
                    DispatchQueue.main.async {
                        self.stillBusy = false
                        if self.generation == gen, !self.playing, self.stillWanted == frame {
                            if let full = full {
                                self.show(full)
                            }
                        } else {
                            self.pumpStill()
                        }
                    }
                }
            }
        }
    }

    // MARK: glisser-déposer

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        .copy
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let options: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]
        guard let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: options) as? [URL],
              let url = urls.first else { return false }
        open(url)
        return true
    }
}
