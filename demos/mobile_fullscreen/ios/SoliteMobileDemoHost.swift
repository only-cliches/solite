import UIKit

@_silgen_name("start_solite_mobile_fullscreen_demo")
func startSoliteMobileFullscreenDemo()

@_silgen_name("solite_mobile_set_surface")
func soliteMobileSetSurface(_ width: UInt32, _ height: UInt32, _ scaleFactor: Double)

@_silgen_name("solite_mobile_set_safe_area")
func soliteMobileSetSafeArea(_ top: Float, _ right: Float, _ bottom: Float, _ left: Float)

@_silgen_name("solite_mobile_keyboard_frame")
func soliteMobileKeyboardFrame(_ x: Float, _ y: Float, _ width: Float, _ height: Float,
                               _ visible: UInt8, _ docked: UInt8, _ phase: UInt8,
                               _ transition: UInt64, _ sample: UInt64)

@_silgen_name("solite_mobile_ime_edit")
func soliteMobileImeEdit(_ session: UInt64, _ message: UnsafePointer<CChar>) -> UInt64

@_silgen_name("solite_mobile_ime_snapshot")
func soliteMobileImeSnapshot(_ bytes: UnsafeMutablePointer<UInt8>?, _ capacity: Int) -> Int

@_silgen_name("solite_mobile_accessibility_attach")
func soliteMobileAccessibilityAttach(_ view: UnsafeMutableRawPointer) -> OpaquePointer

@_silgen_name("solite_mobile_accessibility_update")
func soliteMobileAccessibilityUpdate(_ handle: OpaquePointer)

@_silgen_name("solite_mobile_accessibility_detach")
func soliteMobileAccessibilityDetach(_ handle: OpaquePointer)

@_silgen_name("solite_mobile_set_dark_mode")
func soliteMobileSetDarkMode(_ enabled: UInt8)

@_silgen_name("solite_mobile_set_text_scale")
func soliteMobileSetTextScale(_ scaleFactor: Float)

@_cdecl("solite_mobile_install_viewport_reporter")
public func soliteMobileInstallViewportReporter() {
    guard
        let window = UIApplication.shared.connectedScenes
            .compactMap({ $0 as? UIWindowScene })
            .flatMap(\.windows)
            .first(where: \.isKeyWindow),
        let root = window.rootViewController,
        !root.children.contains(where: { $0 is SoliteViewportReporter })
    else {
        return
    }

    let reporter = SoliteViewportReporter()
    root.addChild(reporter)
    root.view.addSubview(reporter.view)
    reporter.view.translatesAutoresizingMaskIntoConstraints = false
    NSLayoutConstraint.activate([
        reporter.view.leadingAnchor.constraint(equalTo: root.view.leadingAnchor),
        reporter.view.trailingAnchor.constraint(equalTo: root.view.trailingAnchor),
        reporter.view.topAnchor.constraint(equalTo: root.view.topAnchor),
        reporter.view.bottomAnchor.constraint(equalTo: root.view.bottomAnchor),
    ])
    reporter.didMove(toParent: root)
}

final class SoliteViewportReporter: UIViewController, SoliteTextInputSink {
    private var adapter: SoliteTextInputAdapter?
    private var accessibility: OpaquePointer?
    private var displayLink: CADisplayLink?
    private var probe = UIView()
    private var session: UInt64 = 0
    private var request: UInt64 = 0
    private var lastEdit: UInt64 = 0
    private var keyboardRect = CGRect.null
    private var keyboardDocked = false
    private var sequence: UInt64 = 0
    private var transition: UInt64 = 0
    private var phase: UInt8 = 0
    private var lastChange: CFTimeInterval = 0

    private func installKeyboardReporter() {
        guard displayLink == nil, let surface = view.superview else { return }
        adapter = SoliteTextInputAdapter(surface: surface, sink: self, observeKeyboardInsets: false)
        accessibility = soliteMobileAccessibilityAttach(Unmanaged.passUnretained(surface).toOpaque())
        probe.isUserInteractionEnabled = false
        probe.isAccessibilityElement = false
        probe.translatesAutoresizingMaskIntoConstraints = false
        surface.addSubview(probe)
        let guide = surface.keyboardLayoutGuide
        guide.followsUndockedKeyboard = true
        NSLayoutConstraint.activate([
            probe.topAnchor.constraint(equalTo: guide.topAnchor),
            probe.bottomAnchor.constraint(equalTo: guide.bottomAnchor),
            probe.leadingAnchor.constraint(equalTo: guide.leadingAnchor),
            probe.trailingAnchor.constraint(equalTo: guide.trailingAnchor)
        ])
        let link = CADisplayLink(target: self, selector: #selector(sampleKeyboard))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        displayLink?.invalidate()
        displayLink = nil
        if let accessibility { soliteMobileAccessibilityDetach(accessibility) }
        accessibility = nil
        adapter?.detach()
        adapter = nil
        probe.removeFromSuperview()
        session = 0
        keyboardRect = .null
        keyboardDocked = false
        phase = 0
        sendFrame()
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        view.isUserInteractionEnabled = false
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(keyboardChanged(_:)),
            name: UIResponder.keyboardWillChangeFrameNotification,
            object: nil
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(keyboardChanged(_:)),
            name: UIResponder.keyboardWillHideNotification,
            object: nil
        )
        publishTraits()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        publishSurface()
        publishSafeArea()
        if view.window != nil { installKeyboardReporter() }
    }

    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        publishTraits()
    }

    private func publishSurface() {
        let scale = Double(view.window?.screen.scale ?? UIScreen.main.scale)
        let width = UInt32(max(1, Int((view.bounds.width * CGFloat(scale)).rounded())))
        let height = UInt32(max(1, Int((view.bounds.height * CGFloat(scale)).rounded())))
        soliteMobileSetSurface(width, height, scale)
    }

    private func publishSafeArea() {
        let scale = Float(view.window?.screen.scale ?? UIScreen.main.scale)
        let insets = view.safeAreaInsets
        soliteMobileSetSafeArea(
            Float(insets.top) * scale,
            Float(insets.right) * scale,
            Float(insets.bottom) * scale,
            Float(insets.left) * scale
        )
    }

    private func publishTraits() {
        soliteMobileSetDarkMode(traitCollection.userInterfaceStyle == .dark ? 1 : 0)
        soliteMobileSetTextScale(Float(traitCollection.preferredContentSizeCategory.scaleHint))
    }

    @objc private func keyboardChanged(_ notification: Notification) {
        transition &+= 1
        phase = notification.name == UIResponder.keyboardWillHideNotification ? 2 : 1
        lastChange = CACurrentMediaTime()
    }

    @objc private func sampleKeyboard() {
        guard let surface = view.superview, surface.window != nil else { return }
        let bounds = surface.bounds
        let frame = (probe.layer.presentation()?.frame ?? probe.frame).intersection(bounds)
        let visible = !frame.isNull && frame.width > 0 && frame.height > 0
            && (frame.maxY < bounds.maxY - 0.5 || frame.height > surface.safeAreaInsets.bottom + 0.5)
        let rect = visible ? frame : CGRect.null
        let docked = visible && frame.maxY >= bounds.maxY - 0.5 && frame.width >= bounds.width - 1
        let now = CACurrentMediaTime()
        if rect != keyboardRect || docked != keyboardDocked {
            if phase == 0 {
                transition &+= 1
                phase = 3
            }
            keyboardRect = rect
            keyboardDocked = docked
            lastChange = now
            sendFrame()
        } else if phase != 0 && now - lastChange > 0.12 {
            phase = 0
            sendFrame()
        }
        syncEditor()
        if let accessibility { soliteMobileAccessibilityUpdate(accessibility) }
    }

    private func sendFrame() {
        sequence &+= 1
        let rect = keyboardRect.isNull ? CGRect.zero : keyboardRect
        soliteMobileKeyboardFrame(Float(rect.minX), Float(rect.minY), Float(rect.width), Float(rect.height),
            keyboardRect.isNull ? 0 : 1, keyboardDocked ? 1 : 0, phase, transition, sequence)
    }

    private func syncEditor() {
        guard let adapter else { return }
        let size = soliteMobileImeSnapshot(nil, 0)
        var bytes = [UInt8](repeating: 0, count: size)
        let actual = bytes.withUnsafeMutableBufferPointer {
            soliteMobileImeSnapshot($0.baseAddress, $0.count)
        }
        guard actual <= size else { return }
        guard let snapshot = (try? JSONSerialization.jsonObject(with: Data(bytes.prefix(actual)))) as? [String: Any],
              let nextSession = (snapshot["session"] as? NSNumber)?.uint64Value else {
            if session != 0 { adapter.hideKeyboard() }
            session = 0
            return
        }
        let nextRequest = (snapshot["request"] as? NSNumber)?.uint64Value ?? 0
        let changed = session != nextSession
        if changed {
            // Ignore callbacks from the old editor while clearing its composition.
            session = 0
            lastEdit = 0
            adapter.cancelComposition()
            adapter.setSecureTextSnapshot("", anchor: 0, focus: 0)
        }
        // A snapshot taken before UIKit's latest edit can rewind its caret or text.
        guard (snapshot["consumedEdits"] as? NSNumber)?.uint64Value ?? 0 >= lastEdit else { return }
        session = nextSession
        let purpose = SoliteInputPurpose(rawValue: snapshot["purpose"] as? String ?? "") ?? .text
        adapter.update(text: snapshot["text"] as? String ?? "", anchor: snapshot["anchor"] as? Int ?? 0,
            focus: snapshot["focus"] as? Int ?? 0, purpose: purpose,
            multiline: snapshot["multiline"] as? Bool ?? false,
            inputMode: snapshot["inputMode"] as? String, enterKeyHint: snapshot["enterKeyHint"] as? String)
        if let caret = snapshot["caret"] as? [Double], caret.count == 4 {
            adapter.setCaretRect(CGRect(x: caret[0], y: caret[1], width: caret[2], height: caret[3]))
        }
        if changed || request != nextRequest { adapter.showKeyboard() }
        request = nextRequest
    }

    private func sendEdit(_ edit: [String: Any]) {
        guard session != 0, let bytes = try? JSONSerialization.data(withJSONObject: edit),
              let text = String(data: bytes, encoding: .utf8) else { return }
        lastEdit = text.withCString { soliteMobileImeEdit(session, $0) }
    }

    func soliteTextInput(_ event: SoliteTextInputEvent) {
        switch event {
        case let .preedit(text, cursor):
            var edit: [String: Any] = ["kind": "preedit", "text": text]
            if let cursor { edit["a"] = cursor.0; edit["b"] = cursor.1 }
            sendEdit(edit)
        case let .commit(text): sendEdit(["kind": "commit", "text": text])
        case let .replaceRange(start, end, text): sendEdit(["kind": "replace", "a": start, "b": end, "text": text])
        case let .setSelection(anchor, focus): sendEdit(["kind": "selection", "a": anchor, "b": focus])
        case let .deleteSurrounding(before, after): sendEdit(["kind": "delete", "a": before, "b": after])
        case .cancel: sendEdit(["kind": "cancel"])
        }
    }

    func soliteKeyboardInsetChanged(bottomPixels: Float) {}
    func soliteTextInputFocusChanged(focused: Bool) {}
    func soliteTextInputReturnRequested() { sendEdit(["kind": "submit"]) }
    func soliteTextInputNavigate(previous: Bool) { sendEdit(["kind": previous ? "previous" : "next"]) }
    func soliteTextInputDismissRequested() { sendEdit(["kind": "done"]) }

}

private extension UIContentSizeCategory {
    var scaleHint: CGFloat {
        switch self {
        case .extraSmall: return 0.82
        case .small: return 0.88
        case .medium: return 0.94
        case .large: return 1.0
        case .extraLarge: return 1.12
        case .extraExtraLarge: return 1.23
        case .extraExtraExtraLarge: return 1.35
        case .accessibilityMedium: return 1.64
        case .accessibilityLarge: return 1.95
        case .accessibilityExtraLarge: return 2.35
        case .accessibilityExtraExtraLarge: return 2.76
        case .accessibilityExtraExtraExtraLarge: return 3.12
        default: return 1.0
        }
    }
}
