import UIKit

/// Purpose strings match the Rust TextInputPurpose variants.
public enum SoliteInputPurpose: String {
    case text, email, number, search, password, url, tel, multiline
}

/// Native edit operations forwarded to the host in UTF-8 byte offsets.
public enum SoliteTextInputEvent {
    case preedit(text: String, cursor: (Int, Int)?)
    case commit(String)
    case replaceRange(start: Int, end: Int, text: String)
    case setSelection(anchor: Int, focus: Int)
    case cancel
    case deleteSurrounding(before: Int, after: Int)
}

/// Implement this protocol in the app host and forward events to Solite's
/// synchronous text input API. Keyboard insets are physical pixels.
public protocol SoliteTextInputSink: AnyObject {
    func soliteTextInput(_ event: SoliteTextInputEvent)
    func soliteKeyboardInsetChanged(bottomPixels: Float)
    func soliteTextInputFocusChanged(focused: Bool)
    func soliteTextInputReturnRequested()
    func soliteTextInputNavigate(previous: Bool)
    func soliteTextInputDismissRequested()
}

public extension SoliteTextInputSink {
    func soliteTextInputNavigate(previous: Bool) {}
    func soliteTextInputDismissRequested() {}
}

/// A transparent UITextView editor used only as the operating system's native
/// `UITextInput`/IME endpoint. Place it over the Rust-rendered caret, synchronize
/// it with [update], and route its event callbacks to the Rust host.
///
/// The underlying UITextView implementation provides composition, dictation,
/// hardware keyboard support, selection handles, accessibility text services,
/// and proper UTF-16 interaction with the iOS keyboard.
private final class SoliteIMEView: UITextView {
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool { false }
}

public final class SoliteTextInputAdapter: NSObject, UITextViewDelegate {
    public let textView: UITextView
    private weak var surface: UIView?
    private weak var sink: SoliteTextInputSink?
    private var purpose: SoliteInputPurpose = .text
    private var multiline = false
    private var applyingHostState = false
    private var lastText = ""
    private var keyboardObservers: [NSObjectProtocol] = []
    private var overlay: UIView?

    public init(surface: UIView, sink: SoliteTextInputSink, observeKeyboardInsets: Bool = true) {
        self.surface = surface
        self.sink = sink
        textView = SoliteIMEView(frame: CGRect(x: 0, y: 0, width: 2, height: 28))
        super.init()
        textView.delegate = self
        textView.backgroundColor = .clear
        textView.textColor = .clear
        textView.tintColor = .clear
        textView.alpha = 0.01
        textView.isOpaque = false
        textView.isScrollEnabled = false
        textView.textContainerInset = .zero
        textView.textContainer.lineFragmentPadding = 0
        textView.autocorrectionType = .default
        textView.spellCheckingType = .default
        textView.enablesReturnKeyAutomatically = false
        installInputAccessory()
        surface.addSubview(textView)
        if observeKeyboardInsets { installKeyboardObservers() }
    }

    deinit {
        keyboardObservers.forEach { NotificationCenter.default.removeObserver($0) }
    }

    /// Synchronize content and selection from TextInputState. Offsets are UTF-8
    /// byte indices. For password fields, Rust should pass its redacted state;
    /// this method marks the native editor secure for platform keyboard policy.
    public func update(
        text: String,
        anchor: Int,
        focus: Int,
        purpose: SoliteInputPurpose,
        multiline: Bool = false,
        inputMode: String? = nil,
        enterKeyHint: String? = nil
    ) {
        self.purpose = purpose
        self.multiline = multiline || purpose == .multiline
        let secure = purpose == .password
        if textView.isSecureTextEntry != secure { textView.isSecureTextEntry = secure }
        let contentType: UITextContentType? = secure ? .password : nil
        if textView.textContentType != contentType { textView.textContentType = contentType }
        let keyboardType: UIKeyboardType = switch inputMode {
        case _ where purpose == .password: .default
        case "numeric": .numberPad
        case "decimal": .decimalPad
        case "tel": .phonePad
        case "email": .emailAddress
        case "url": .URL
        case "search": .webSearch
        default: self.keyboardType(for: purpose)
        }
        let returnType: UIReturnKeyType = switch enterKeyHint {
        case "enter": .default
        case "next": .next
        case "done": .done
        case "go": .go
        case "send": .send
        case "search": .search
        default: purpose == .search ? .search : (self.multiline ? .default : .done)
        }
        let traitsChanged = textView.keyboardType != keyboardType || textView.returnKeyType != returnType
        // Reapplying input traits interrupts UIKit's split keyboard transition.
        if traitsChanged {
            textView.keyboardType = keyboardType
            textView.returnKeyType = returnType
            if textView.isFirstResponder { textView.reloadInputViews() }
        }

        // Never destroy a live marked-text range when Rust echoes composition.
        if textView.markedTextRange == nil {
            applyingHostState = true
            if purpose != .password && textView.text != text {
                textView.text = text
                lastText = text
            }
            if purpose != .password {
                let a = position(forUtf8ByteOffset: anchor, in: text)
                let f = position(forUtf8ByteOffset: focus, in: text)
                let selection = NSRange(location: min(a, f), length: abs(f - a))
                if textView.selectedRange != selection {
                    textView.selectedRange = selection
                }
            }
            applyingHostState = false
        }
    }

    /// Position the IME anchor in surface-local UIKit points (logical Solite
    /// coordinates). Use the focused element's caret rectangle.
    public func setCaretRect(_ rect: CGRect) {
        textView.frame = CGRect(
            x: rect.minX,
            y: rect.minY,
            width: max(2, rect.width),
            height: max(24, rect.height)
        )
    }

    /// Seed an existing password from the host's secure source. This is kept
    /// separate from TextInputState, whose surrounding text is redacted.
    public func setSecureTextSnapshot(_ text: String, anchor: Int, focus: Int) {
        applyingHostState = true
        textView.text = text
        lastText = text
        let a = position(forUtf8ByteOffset: anchor, in: text)
        let f = position(forUtf8ByteOffset: focus, in: text)
        if let start = textView.position(from: textView.beginningOfDocument, offset: a),
           let end = textView.position(from: textView.beginningOfDocument, offset: f) {
            textView.selectedTextRange = textView.textRange(from: start, to: end)
        }
        applyingHostState = false
    }

    @discardableResult
    public func showKeyboard() -> Bool {
        let becameFirstResponder = textView.becomeFirstResponder()
        if becameFirstResponder { sink?.soliteTextInputFocusChanged(focused: true) }
        return becameFirstResponder
    }

    public func hideKeyboard() {
        if textView.isFirstResponder {
            textView.resignFirstResponder()
            sink?.soliteTextInputFocusChanged(focused: false)
        }
    }

    public func cancelComposition() {
        textView.unmarkText()
        sink?.soliteTextInput(.cancel)
    }

    public func detach() {
        hideKeyboard()
        textView.removeFromSuperview()
        setOverlayView(nil)
        keyboardObservers.forEach { NotificationCenter.default.removeObserver($0) }
        keyboardObservers.removeAll()
    }

    public func textViewDidChange(_ textView: UITextView) {
        guard !applyingHostState else { return }
        if let marked = textView.markedTextRange {
            let composed = textView.text(in: marked) ?? ""
            let selection = textView.selectedTextRange.map {
                (textView.offset(from: marked.start, to: $0.start),
                 textView.offset(from: marked.start, to: $0.end))
            }
            sink?.soliteTextInput(.preedit(
                text: composed,
                cursor: selection.map { (utf8Offset($0.0, in: composed), utf8Offset($0.1, in: composed)) }
            ))
            return
        }

        let newText = textView.text ?? ""
        if newText != lastText {
            emitTextDifference(from: lastText, to: newText)
            lastText = newText
            textViewDidChangeSelection(textView)
        }
    }

    public func textViewDidChangeSelection(_ textView: UITextView) {
        guard !applyingHostState, purpose != .password, textView.markedTextRange == nil,
              let range = textView.selectedTextRange else { return }
        let a = textView.offset(from: textView.beginningOfDocument, to: range.start)
        let f = textView.offset(from: textView.beginningOfDocument, to: range.end)
        let text = textView.text ?? ""
        guard text == lastText else { return }
        sink?.soliteTextInput(.setSelection(anchor: utf8Offset(a, in: text), focus: utf8Offset(f, in: text)))
    }

    public func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText replacement: String) -> Bool {
        if replacement == "\n" {
            if textView.returnKeyType == .next {
                sink?.soliteTextInputNavigate(previous: false)
                return false
            }
            if !multiline || textView.returnKeyType != .default {
                sink?.soliteTextInputReturnRequested()
                return false
            }
        }
        return true
    }

    @objc private func doneTapped() {
        sink?.soliteTextInputDismissRequested()
        hideKeyboard()
    }

    @objc private func previousTapped() {
        sink?.soliteTextInputNavigate(previous: true)
    }

    @objc private func nextTapped() {
        sink?.soliteTextInputNavigate(previous: false)
    }

    /// The host can supply its own UIKit accessory view.
    public func setAccessoryView(_ view: UIView?) {
        guard textView.inputAccessoryView !== view else { return }
        textView.inputAccessoryView = view
        if textView.isFirstResponder { textView.reloadInputViews() }
    }

    /// Present non-editor content in the app window above the keyboard.
    public func setOverlayView(_ view: UIView?) {
        guard overlay !== view else { return }
        overlay?.removeFromSuperview()
        overlay = view
        guard let surface, let view else { return }
        view.translatesAutoresizingMaskIntoConstraints = false
        surface.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: surface.safeAreaLayoutGuide.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: surface.safeAreaLayoutGuide.trailingAnchor),
            view.bottomAnchor.constraint(equalTo: surface.keyboardLayoutGuide.topAnchor)
        ])
    }

    private func installInputAccessory() {
        let toolbar = UIToolbar()
        toolbar.sizeToFit()
        toolbar.items = [
            UIBarButtonItem(barButtonSystemItem: .flexibleSpace, target: nil, action: nil),
            UIBarButtonItem(title: "Done", style: .done, target: self, action: #selector(doneTapped)),
        ]
        toolbar.items?.insert(contentsOf: [
            UIBarButtonItem(title: "Previous", style: .plain, target: self, action: #selector(previousTapped)),
            UIBarButtonItem(title: "Next", style: .plain, target: self, action: #selector(nextTapped))
        ], at: 0)
        setAccessoryView(toolbar)
    }

    private func emitTextDifference(from old: String, to new: String) {
        let before = Array(old)
        let after = Array(new)
        var prefix = 0
        while prefix < before.count && prefix < after.count && before[prefix] == after[prefix] { prefix += 1 }
        var suffix = 0
        while suffix < before.count - prefix && suffix < after.count - prefix &&
            before[before.count - 1 - suffix] == after[after.count - 1 - suffix] { suffix += 1 }
        let inserted = String(after[prefix..<(after.count - suffix)])
        if purpose == .password {
            if !inserted.isEmpty {
                sink?.soliteTextInput(.commit(inserted))
            } else {
                let removed = String(before[prefix..<(before.count - suffix)])
                if !removed.isEmpty {
                    sink?.soliteTextInput(.deleteSurrounding(before: removed.utf8.count, after: 0))
                }
            }
        } else {
            let start = String(before.prefix(prefix)).utf8.count
            let end = String(before.prefix(before.count - suffix)).utf8.count
            sink?.soliteTextInput(.replaceRange(start: start, end: end, text: inserted))
        }
    }

    private func installKeyboardObservers() {
        let center = NotificationCenter.default
        keyboardObservers = [
            center.addObserver(forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main) { [weak self] note in
                self?.publishKeyboardInset(note)
            },
            center.addObserver(forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main) { [weak self] note in
                self?.publishKeyboardInset(note)
            },
        ]
    }

    private func publishKeyboardInset(_ notification: Notification) {
        guard let surface, let window = surface.window,
              notification.name != UIResponder.keyboardWillHideNotification,
              let screenFrame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else {
            sink?.soliteKeyboardInsetChanged(bottomPixels: 0)
            return
        }
        let frame = surface.convert(screenFrame, from: nil)
        let intersection = surface.bounds.intersection(frame)
        let overlap = !intersection.isNull && intersection.maxY >= surface.bounds.maxY - 0.5
            && intersection.width >= surface.bounds.width - 1 ? intersection.height : 0
        sink?.soliteKeyboardInsetChanged(bottomPixels: Float(overlap * window.screen.scale))
    }

    private func keyboardType(for purpose: SoliteInputPurpose) -> UIKeyboardType {
        switch purpose {
        case .email: return .emailAddress
        case .number: return .decimalPad
        case .search: return .webSearch
        case .url: return .URL
        case .tel: return .phonePad
        default: return .default
        }
    }

    private func position(forUtf8ByteOffset offset: Int, in string: String) -> Int {
        var target = string.utf8.index(string.utf8.startIndex, offsetBy: offset.clamped(to: 0...string.utf8.count))
        while target.samePosition(in: string.utf16) == nil {
            target = string.utf8.index(before: target)
        }
        guard let boundary = target.samePosition(in: string.utf16) else { return 0 }
        return string.utf16.distance(from: string.utf16.startIndex, to: boundary)
    }

    private func utf8Offset(_ utf16: Int, in string: String) -> Int {
        let count = string.utf16.count
        var index = string.utf16.index(string.utf16.startIndex, offsetBy: utf16.clamped(to: 0...count))
        while index.samePosition(in: string.utf8) == nil {
            index = string.utf16.index(before: index)
        }
        guard let boundary = index.samePosition(in: string.utf8) else { return 0 }
        return string.utf8.distance(from: string.utf8.startIndex, to: boundary)
    }
}

private extension Int {
    func clamped(to range: ClosedRange<Int>) -> Int { Swift.min(Swift.max(self, range.lowerBound), range.upperBound) }
}
