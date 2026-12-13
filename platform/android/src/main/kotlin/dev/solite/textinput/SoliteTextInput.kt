package dev.solite.textinput

import android.app.Activity
import android.content.Context
import android.os.Build
import android.graphics.Rect
import android.text.Editable
import android.text.InputType
import android.text.SpannableStringBuilder
import android.text.Selection
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.WindowInsets
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout

/** Purpose names match Rust TextInputPurpose serialization. */
enum class SoliteInputPurpose(val wireName: String) {
    Text("text"), Email("email"), Number("number"), Search("search"),
    Password("password"), Url("url"), Telephone("tel"), Multiline("multiline")
}

/** Events are already expressed in Rust-compatible UTF-8 byte offsets. */
sealed interface SoliteTextInputEvent {
    data class Preedit(val text: String, val cursor: Pair<Int, Int>?) : SoliteTextInputEvent
    data class Commit(val text: String) : SoliteTextInputEvent
    data class SetSelection(val anchor: Int, val focus: Int) : SoliteTextInputEvent
    data object Cancel : SoliteTextInputEvent
    data class DeleteSurrounding(val before: Int, val after: Int) : SoliteTextInputEvent
}

/** Host callback. Insets are physical pixels, matching mobile viewport feeds. */
interface SoliteTextInputListener {
    fun onTextInputEvent(event: SoliteTextInputEvent)
    fun onKeyboardInsetChanged(bottomPixels: Float)
    fun onInputFocusChanged(focused: Boolean)
    fun onInputAction(action: String)
}

/**
 * A transparent, focusable Android editor that receives the platform IME's
 * real InputConnection and forwards composing/commit/selection operations to
 * the host. Add it to the Activity decor view with [attach], update it from
 * Rust with [setState], and position its caret anchor with [setCaretRect].
 *
 * Do not set this view's text from every render frame: [setState] ignores
 * unchanged snapshots and preserves active composition when possible.
 */
class SoliteTextInputAdapter(
    private val activity: Activity,
    private val listener: SoliteTextInputListener,
) : View(activity) {
    private val editable = SpannableStringBuilder()
    private var purpose = SoliteInputPurpose.Text
    private var multiline = false
    private var redacted = false
    private var suppressCallbacks = false
    private var attached = false
    private var lastKeyboardInset = 0f
    private var legacyImeListener: ViewTreeObserver.OnGlobalLayoutListener? = null

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        alpha = 0f
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        contentDescription = "Text input"
        setBackgroundColor(android.graphics.Color.TRANSPARENT)
    }

    fun attach() {
        if (attached) return
        val decor = activity.window.decorView as? ViewGroup ?: return
        val anchorSize = (activity.resources.displayMetrics.density * 2f).toInt().coerceAtLeast(1)
        decor.addView(this, FrameLayout.LayoutParams(anchorSize, anchorSize, Gravity.TOP or Gravity.LEFT))
        attached = true
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            setOnApplyWindowInsetsListener { _, insets ->
                val bottom = insets.getInsets(WindowInsets.Type.ime()).bottom.toFloat()
                publishInset(bottom)
                insets
            }
            requestApplyInsets()
        } else {
            val listener = ViewTreeObserver.OnGlobalLayoutListener {
                val visible = Rect()
                decor.getWindowVisibleDisplayFrame(visible)
                val rootHeight = decor.rootView.height
                val obscured = (rootHeight - visible.bottom).coerceAtLeast(0)
                // Pre-30 Android has no IME inset type. The visible-frame
                // difference includes system bars, so ignore small changes.
                publishInset(if (obscured > (rootHeight * 0.15f).toInt()) obscured.toFloat() else 0f)
            }
            legacyImeListener = listener
            decor.viewTreeObserver.addOnGlobalLayoutListener(listener)
        }
    }

    fun detach() {
        if (!attached) return
        legacyImeListener?.let { listener ->
            activity.window.decorView.viewTreeObserver.takeIf { it.isAlive }
                ?.removeOnGlobalLayoutListener(listener)
        }
        legacyImeListener = null
        (parent as? ViewGroup)?.removeView(this)
        attached = false
        publishInset(0f)
        listener.onInputFocusChanged(false)
    }

    /** Synchronize the editor mirror. Indices are UTF-8 byte offsets. */
    fun setState(
        text: String,
        anchor: Int,
        focus: Int,
        purpose: SoliteInputPurpose,
        multiline: Boolean = false,
    ) {
        val password = purpose == SoliteInputPurpose.Password
        this.purpose = purpose
        this.multiline = multiline
        redacted = password
        suppressCallbacks = true
        try {
            if (!password && editable.toString() != text) {
                editable.replace(0, editable.length, text)
                clearComposingText()
            }
            if (!password) {
                val a = utf8ToUtf16(text, anchor).coerceIn(0, editable.length)
                val f = utf8ToUtf16(text, focus).coerceIn(0, editable.length)
                Selection.setSelection(editable, a, f)
            }
        } finally {
            suppressCallbacks = false
        }
        inputMethodManager()?.updateSelection(
            this,
            Selection.getSelectionStart(editable),
            Selection.getSelectionEnd(editable),
            composingStart,
            composingEnd,
        )
    }

    /** Seed an existing password value from the host's secure source. This is
     * deliberately separate from TextInputState, whose surrounding text is
     * redacted. The value is kept only in the native IME mirror. */
    fun setSecureTextSnapshot(text: String, anchor: Int, focus: Int) {
        redacted = true
        suppressCallbacks = true
        try {
            editable.replace(0, editable.length, text)
            clearComposingText()
            Selection.setSelection(
                editable,
                utf8ToUtf16(text, anchor).coerceIn(0, editable.length),
                utf8ToUtf16(text, focus).coerceIn(0, editable.length),
            )
        } finally {
            suppressCallbacks = false
        }
    }

    /** Place the tiny IME anchor in surface-local physical pixels. */
    fun setCaretRect(leftPixels: Int, topPixels: Int, widthPixels: Int = 2, heightPixels: Int = 32) {
        val lp = layoutParams as? ViewGroup.MarginLayoutParams ?: return
        lp.width = widthPixels.coerceAtLeast(1)
        lp.height = heightPixels.coerceAtLeast(1)
        lp.leftMargin = leftPixels
        lp.topMargin = topPixels
        layoutParams = lp
        requestLayout()
    }

    fun showKeyboard() {
        attach()
        requestFocus()
        post { inputMethodManager()?.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT) }
    }

    fun hideKeyboard() {
        inputMethodManager()?.hideSoftInputFromWindow(windowToken, 0)
        clearFocus()
    }

    fun cancelComposition() = onCancel()

    override fun onFocusChanged(gainFocus: Boolean, direction: Int, previouslyFocusedRect: android.graphics.Rect?) {
        super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
        listener.onInputFocusChanged(gainFocus)
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = when (purpose) {
            SoliteInputPurpose.Email -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            SoliteInputPurpose.Number -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
            SoliteInputPurpose.Password -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            SoliteInputPurpose.Url -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            SoliteInputPurpose.Telephone -> InputType.TYPE_CLASS_PHONE
            else -> InputType.TYPE_CLASS_TEXT or (if (multiline) InputType.TYPE_TEXT_FLAG_MULTI_LINE else InputType.TYPE_TEXT_VARIATION_NORMAL)
        }
        val action = when {
            multiline -> EditorInfo.IME_ACTION_NONE
            purpose == SoliteInputPurpose.Search -> EditorInfo.IME_ACTION_SEARCH
            else -> EditorInfo.IME_ACTION_DONE
        }
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or action
        outAttrs.initialSelStart = selectionStart
        outAttrs.initialSelEnd = selectionEnd
        return SoliteTextInputConnection(this, editable)
    }

    internal fun onPreedit() {
        if (suppressCallbacks) return
        val start = composingStart
        val end = composingEnd
        if (start < 0 || end < start) return
        val text = editable.subSequence(start, end).toString()
        val cursor = Pair(
            utf16ToUtf8(text, (selectionStart - start).coerceIn(0, text.length)),
            utf16ToUtf8(text, (selectionEnd - start).coerceIn(0, text.length)),
        )
        listener.onTextInputEvent(SoliteTextInputEvent.Preedit(text, cursor))
    }

    internal fun onCommit(text: CharSequence) {
        if (!suppressCallbacks) listener.onTextInputEvent(SoliteTextInputEvent.Commit(text.toString()))
    }

    internal fun onSelectionChanged() {
        if (suppressCallbacks) return
        val text = editable.toString()
        listener.onTextInputEvent(SoliteTextInputEvent.SetSelection(
            utf16ToUtf8(text, selectionStart.coerceAtLeast(0)),
            utf16ToUtf8(text, selectionEnd.coerceAtLeast(0)),
        ))
    }

    internal fun onDelete(beforeUtf16: Int, afterUtf16: Int) {
        if (suppressCallbacks) return
        val start = selectionStart.coerceAtLeast(0)
        val end = selectionEnd.coerceAtLeast(start)
        val before = editable.subSequence((start - beforeUtf16).coerceAtLeast(0), start).toString()
        val after = editable.subSequence(end, (end + afterUtf16).coerceAtMost(editable.length)).toString()
        listener.onTextInputEvent(SoliteTextInputEvent.DeleteSurrounding(before.toByteArray(Charsets.UTF_8).size, after.toByteArray(Charsets.UTF_8).size))
    }

    internal fun onCancel() {
        clearComposingText()
        listener.onTextInputEvent(SoliteTextInputEvent.Cancel)
    }

    internal fun currentEditable(): Editable = editable
    internal fun isRedacted() = redacted
    internal fun publishSelection() = onSelectionChanged()
    internal fun publishInset(bottom: Float) {
        if (bottom == lastKeyboardInset) return
        lastKeyboardInset = bottom
        listener.onKeyboardInsetChanged(bottom)
    }

    private val composingStart get() = BaseInputConnection.getComposingSpanStart(editable)
    private val composingEnd get() = BaseInputConnection.getComposingSpanEnd(editable)
    private val selectionStart get() = Selection.getSelectionStart(editable)
    private val selectionEnd get() = Selection.getSelectionEnd(editable)
    private fun inputMethodManager() = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager

    private fun clearComposingText() {
        BaseInputConnection.removeComposingSpans(editable)
    }

    private fun utf8ToUtf16(text: String, bytes: Int): Int {
        val target = bytes.coerceIn(0, text.toByteArray(Charsets.UTF_8).size)
        var usedBytes = 0
        var usedChars = 0
        while (usedChars < text.length) {
            val codePoint = text.codePointAt(usedChars)
            val chars = Character.charCount(codePoint)
            val len = String(Character.toChars(codePoint)).toByteArray(Charsets.UTF_8).size
            if (usedBytes + len > target) break
            usedBytes += len
            usedChars += chars
        }
        return usedChars
    }

    private fun utf16ToUtf8(text: String, utf16: Int): Int {
        var end = utf16.coerceIn(0, text.length)
        if (end > 0 && end < text.length && Character.isLowSurrogate(text[end])) end--
        return text.substring(0, end).toByteArray(Charsets.UTF_8).size
    }

    private inner class SoliteTextInputConnection(
        private val view: SoliteTextInputAdapter,
        private val text: Editable,
    ) : BaseInputConnection(view, true) {
        override fun getEditable(): Editable = text

        override fun commitText(value: CharSequence?, newCursorPosition: Int): Boolean {
            val committed = value ?: ""
            super.commitText(committed, newCursorPosition)
            view.onCommit(committed)
            view.publishSelection()
            return true
        }

        override fun setComposingText(value: CharSequence?, newCursorPosition: Int): Boolean {
            super.setComposingText(value ?: "", newCursorPosition)
            view.onPreedit()
            return true
        }

        override fun setComposingRegion(start: Int, end: Int): Boolean {
            val result = super.setComposingRegion(start, end)
            view.onPreedit()
            return result
        }

        override fun finishComposingText(): Boolean {
            val start = BaseInputConnection.getComposingSpanStart(text)
            val end = BaseInputConnection.getComposingSpanEnd(text)
            val committed = if (start >= 0 && end >= start) text.subSequence(start, end).toString() else ""
            val result = super.finishComposingText()
            if (committed.isNotEmpty()) view.onCommit(committed)
            return result
        }

        override fun setSelection(start: Int, end: Int): Boolean {
            val result = super.setSelection(start, end)
            view.publishSelection()
            return result
        }

        override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
            view.onDelete(beforeLength, afterLength)
            return super.deleteSurroundingText(beforeLength, afterLength)
        }

        override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean {
            val start = Selection.getSelectionStart(text).coerceAtLeast(0)
            val end = Selection.getSelectionEnd(text).coerceAtLeast(start)
            val value = text.toString()
            val beforeCount = value.codePointCount(0, start)
            val afterCount = value.codePointCount(end, value.length)
            val beforeStart = value.offsetByCodePoints(start, -beforeLength.coerceIn(0, beforeCount))
            val afterEnd = value.offsetByCodePoints(end, afterLength.coerceIn(0, afterCount))
            view.onDelete(start - beforeStart, afterEnd - end)
            return super.deleteSurroundingTextInCodePoints(beforeLength, afterLength)
        }

        override fun performEditorAction(actionCode: Int): Boolean {
            if (actionCode == EditorInfo.IME_ACTION_DONE || actionCode == EditorInfo.IME_ACTION_GO || actionCode == EditorInfo.IME_ACTION_SEARCH) {
                view.listener.onInputAction(if (actionCode == EditorInfo.IME_ACTION_SEARCH) "search" else "submit")
                view.hideKeyboard()
                return true
            }
            return super.performEditorAction(actionCode)
        }
    }
}
