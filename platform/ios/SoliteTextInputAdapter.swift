import UIKit

/// Purpose strings match the Rust TextInputPurpose variants.
public enum SoliteInputPurpose: String {
    case text, email, number, search, password, url, tel, multiline
}

/// Native edit operations forwarded to the host in UTF-8 byte offsets.
public enum SoliteTextInputEvent {
    case preedit(text: String, cursor: (Int, Int)?)
    case commit(String)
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
}

/// A transparent UITextView editor used only as the operating system's native
/// `UITextInput`/IME endpoint. Place it over the Rust-rendered caret, synchronize
/// it with [update], and route its event callbacks to the Rust host.
///
/// The underlying UITextView implementation provides composition, dictation,
/// hardware keyboard support, selection handles, accessibility text services,
/// and proper UTF-16 interaction with the iOS keyboard.
public final class SoliteTextInputAdapter: NSObject, UITextViewDelegate {
    public let textView: UITextView
    private weak var surface: UIView?
    private weak var sink: SoliteTextInputSink?
    private var purpose: SoliteInputPurpose = .text
    private var multiline = false
    private var applyingHostState = false
    private var lastText = ""
    private var keyboardObservers: [NSObjectProtocol] = []

    public init(surface: UIView, sink: SoliteTextInputSink) {
        self.surface = surface
        self.sink = sink
        textView = UITextView(frame: CGRect(x: 0, y: 0, width: 2, height: 28))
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
        installInputAccessory()
        surface.addSubview(textView)
        installKeyboardObservers()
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
        multiline: Bool = false
    ) {
        self.purpose = purpose
        self.multiline = multiline || purpose == .multiline
        textView.isSecureTextEntry = purpose == .password
        textView.textContentType = purpose == .password ? .password : nil
        textView.keyboardType = keyboardType(for: purpose)
        textView.returnKeyType = purpose == .search ? .search : (self.multiline ? .default : .done)
        textView.enablesReturnKeyAutomatically = false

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
                if let start = textView.position(from: textView.beginningOfDocument, offset: a),
                   let end = textView.position(from: textView.beginningOfDocument, offset: f) {
                    textView.selectedTextRange = textView.textRange(from: start, to: end)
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
        }
    }

    public func textViewDidChangeSelection(_ textView: UITextView) {
        guard !applyingHostState, textView.markedTextRange == nil,
              let range = textView.selectedTextRange else { return }
        let a = textView.offset(from: textView.beginningOfDocument, to: range.start)
        let f = textView.offset(from: textView.beginningOfDocument, to: range.end)
        let text = textView.text ?? ""
        sink?.soliteTextInput(.setSelection(anchor: utf8Offset(a, in: text), focus: utf8Offset(f, in: text)))
    }

    public func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText replacement: String) -> Bool {
        if replacement == "\n" && !multiline {
            sink?.soliteTextInputReturnRequested()
            return false
        }
        return true
    }

    @objc private func doneTapped() {
        sink?.soliteTextInputReturnRequested()
        hideKeyboard()
    }

    private func installInputAccessory() {
        let toolbar = UIToolbar()
        toolbar.sizeToFit()
        toolbar.items = [
            UIBarButtonItem(barButtonSystemItem: .flexibleSpace, target: nil, action: nil),
            UIBarButtonItem(title: "Done", style: .done, target: self, action: #selector(doneTapped)),
        ]
        textView.inputAccessoryView = toolbar
    }

    private func emitTextDifference(from old: String, to new: String) {
        let before = Array(old)
        let after = Array(new)
        var prefix = 0
        while prefix < before.count && prefix < after.count && before[prefix] == after[prefix] { prefix += 1 }
        var suffix = 0
        while suffix < before.count - prefix && suffix < after.count - prefix &&
            before[before.count - 1 - suffix] == after[after.count - 1 - suffix] { suffix += 1 }
        let removed = String(before[prefix..<(before.count - suffix)])
        let inserted = String(after[prefix..<(after.count - suffix)])
        if !inserted.isEmpty {
            sink?.soliteTextInput(.commit(inserted))
        } else if !removed.isEmpty {
            let selected = textView.selectedRange.location
            let removedBytes = removed.utf8.count
            let preceding = selected >= prefix
            sink?.soliteTextInput(.deleteSurrounding(before: preceding ? removedBytes : 0,
                                                     after: preceding ? 0 : removedBytes))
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
        let overlap = max(0, surface.bounds.maxY - frame.minY)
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
        let target = string.utf8.index(string.utf8.startIndex, offsetBy: offset.clamped(to: 0...string.utf8.count))
        let boundary = String.Index(target, within: string) ?? string.utf8.index(before: target)
        return string.utf16.distance(from: string.utf16.startIndex, to: boundary.samePosition(in: string.utf16)!)
    }

    private func utf8Offset(_ utf16: Int, in string: String) -> Int {
        let count = string.utf16.count
        let i = string.utf16.index(string.utf16.startIndex, offsetBy: utf16.clamped(to: 0...count))
        let boundary = String.Index(i, within: string) ?? string.utf16.index(before: i)
        return string[..<boundary].utf8.count
    }
}

private extension Int {
    func clamped(to range: ClosedRange<Int>) -> Int { min(max(self, range.lowerBound), range.upperBound) }
}
