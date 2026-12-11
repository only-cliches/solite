import UIKit

@_silgen_name("start_solite_mobile_fullscreen_demo")
func startSoliteMobileFullscreenDemo()

@_silgen_name("solite_mobile_set_surface")
func soliteMobileSetSurface(_ width: UInt32, _ height: UInt32, _ scaleFactor: Double)

@_silgen_name("solite_mobile_set_safe_area")
func soliteMobileSetSafeArea(_ top: Float, _ right: Float, _ bottom: Float, _ left: Float)

@_silgen_name("solite_mobile_set_keyboard_inset")
func soliteMobileSetKeyboardInset(_ bottom: Float)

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

final class SoliteViewportReporter: UIViewController {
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
        guard
            notification.name != UIResponder.keyboardWillHideNotification,
            let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect,
            let window = view.window
        else {
            soliteMobileSetKeyboardInset(0)
            return
        }

        let converted = view.convert(frame, from: nil)
        let overlap = max(0, view.bounds.maxY - converted.minY)
        soliteMobileSetKeyboardInset(Float(overlap * window.screen.scale))
    }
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
