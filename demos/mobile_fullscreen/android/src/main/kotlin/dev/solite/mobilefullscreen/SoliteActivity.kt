package dev.solite.mobilefullscreen

import android.app.NativeActivity
import android.content.res.Configuration
import android.os.Bundle
import android.os.Build
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.view.Choreographer
import android.view.Gravity
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupWindow
import dev.solite.textinput.SoliteInputPurpose
import dev.solite.textinput.SoliteTextInputAdapter
import dev.solite.textinput.SoliteTextInputEvent
import dev.solite.textinput.SoliteTextInputListener
import org.json.JSONObject

class SoliteActivity : NativeActivity(), SoliteTextInputListener {
    private var editor: SoliteTextInputAdapter? = null
    private var session = 0L
    private var request = 0L
    private var transition = 0L
    private var sequence = 0L
    private var previousPhase = 0
    private var lastSnapshot: String? = null
    private var toolbar: LinearLayout? = null
    private var toolbarWindow: PopupWindow? = null
    private var keyboardBottom = 0f
    private var accessibilityHandle = 0L
    private val frameCallback = Choreographer.FrameCallback { syncEditor() }

    external fun soliteMobileImeEdit(session: Long, message: String)
    external fun soliteMobileImeSnapshot(): String
    external fun soliteMobileAccessibilityAttach(view: View): Long
    external fun soliteMobileAccessibilityUpdate(handle: Long)
    external fun soliteMobileAccessibilityDetach(handle: Long)
    external fun soliteMobileKeyboardFrame(x: Float, y: Float, width: Float, height: Float,
        visible: Boolean, docked: Boolean, phase: Int, transition: Long, sample: Long)
    companion object {
        init {
            System.loadLibrary("solite_mobile_fullscreen_demo")
        }
    }

    external fun soliteMobileSetSurface(width: Int, height: Int, scaleFactor: Double)
    external fun soliteMobileSetSafeArea(top: Float, right: Float, bottom: Float, left: Float)
    external fun soliteMobileSetDarkMode(enabled: Boolean)
    external fun soliteMobileSetTextScale(scaleFactor: Float)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            window.insetsController?.let { controller ->
                controller.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                controller.hide(WindowInsets.Type.systemBars())
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility =
                View.SYSTEM_UI_FLAG_FULLSCREEN or
                    View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
                    View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or
                    View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                    View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or
                    View.SYSTEM_UI_FLAG_LAYOUT_STABLE
        }
        window.decorView.setOnApplyWindowInsetsListener { view, insets ->
            publishSurface(view)
            publishInsets(insets)
            insets
        }
        window.decorView.addOnLayoutChangeListener { view, _, _, _, _, _, _, _, _ ->
            publishSurface(view)
            positionToolbar()
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val accessibilityView = View(this).apply {
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            }
            addContentView(accessibilityView,
                FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
            accessibilityHandle = soliteMobileAccessibilityAttach(accessibilityView)
        }
        publishConfiguration(resources.configuration)
    }

    override fun onDestroy() {
        if (accessibilityHandle != 0L) soliteMobileAccessibilityDetach(accessibilityHandle)
        accessibilityHandle = 0L
        super.onDestroy()
    }

    override fun onResume() {
        super.onResume()
        editor = SoliteTextInputAdapter(this, this).also { it.attach() }
        toolbar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            for ((label, action) in listOf("Previous" to "previous", "Next" to "next", "Done" to "done")) {
                addView(Button(this@SoliteActivity).apply {
                    text = label
                    setOnClickListener { sendEdit(action) }
                })
            }
        }
        // NativeActivity renders into the window surface, so its toolbar needs a separate layer.
        toolbarWindow = PopupWindow(toolbar, 0, 0, false).apply {
            inputMethodMode = PopupWindow.INPUT_METHOD_NEEDED
            softInputMode = WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING
        }
        Choreographer.getInstance().postFrameCallback(frameCallback)
    }

    override fun onPause() {
        Choreographer.getInstance().removeFrameCallback(frameCallback)
        session = 0L
        editor?.hideKeyboard()
        editor?.detach()
        editor = null
        toolbarWindow?.dismiss()
        toolbarWindow = null
        toolbar = null
        lastSnapshot = null
        super.onPause()
    }

    private fun syncEditor() {
        val adapter = editor ?: return
        Choreographer.getInstance().postFrameCallback(frameCallback)
        if (accessibilityHandle != 0L) soliteMobileAccessibilityUpdate(accessibilityHandle)
        val raw = soliteMobileImeSnapshot()
        if (lastSnapshot == raw) return
        lastSnapshot = raw
        val state = runCatching { JSONObject(raw) }.getOrNull()
        if (state == null) {
            if (session != 0L) adapter.hideKeyboard()
            session = 0L
            positionToolbar()
            return
        }
        val nextSession = state.getLong("session")
        val nextRequest = state.optLong("request")
        val changed = session != nextSession
        if (changed) {
            session = 0L
            adapter.beginSession()
        }
        session = nextSession
        val purpose = SoliteInputPurpose.entries.firstOrNull { it.wireName == state.optString("purpose") }
            ?: SoliteInputPurpose.Text
        adapter.setState(state.optString("text"), state.optInt("anchor"), state.optInt("focus"), purpose,
            state.optBoolean("multiline"), state.optString("inputMode"), state.optString("enterKeyHint"))
        val density = resources.displayMetrics.density
        state.optJSONArray("caret")?.let { r ->
            if (r.length() == 4) adapter.setCaretRect(
                (r.getDouble(0) * density).toInt(), (r.getDouble(1) * density).toInt(),
                (r.getDouble(2) * density).toInt(), (r.getDouble(3) * density).toInt())
        }
        if (changed || request != nextRequest) adapter.showKeyboard()
        request = nextRequest
    }

    private fun sendEdit(kind: String, text: String? = null, a: Int? = null, b: Int? = null) {
        if (session == 0L) return
        val message = JSONObject().put("kind", kind)
        text?.let { message.put("text", it) }
        a?.let { message.put("a", it) }
        b?.let { message.put("b", it) }
        soliteMobileImeEdit(session, message.toString())
    }

    override fun onTextInputEvent(event: SoliteTextInputEvent) {
        when (event) {
            is SoliteTextInputEvent.Commit -> sendEdit("commit", event.text)
            is SoliteTextInputEvent.Preedit -> sendEdit("preedit", event.text, event.cursor?.first, event.cursor?.second)
            is SoliteTextInputEvent.SetSelection -> sendEdit("selection", a = event.anchor, b = event.focus)
            is SoliteTextInputEvent.DeleteSurrounding -> sendEdit("delete", a = event.before, b = event.after)
            SoliteTextInputEvent.Cancel -> sendEdit("cancel")
        }
    }

    override fun onInputAction(action: String) = sendEdit(action)
    override fun onInputFocusChanged(focused: Boolean) {}
    override fun onKeyboardInsetChanged(bottomPixels: Float) = onKeyboardFrame(bottomPixels, 0)
    override fun onKeyboardFrame(bottomPixels: Float, phase: Int) {
        keyboardBottom = bottomPixels
        positionToolbar()
        val view = window.decorView
        val density = resources.displayMetrics.density
        val width = view.width / density
        val height = view.height / density
        val visible = bottomPixels > 0f
        if (previousPhase == 0 && phase != 0) transition++
        previousPhase = phase
        val accessoryHeight = if (toolbarWindow?.isShowing == true) (toolbar?.measuredHeight ?: 0) / density else 0f
        val overlap = (bottomPixels / density + accessoryHeight).coerceIn(0f, height)
        soliteMobileKeyboardFrame(0f, height - overlap, width, overlap, visible, visible, phase, transition, ++sequence)
    }

    private fun positionToolbar() {
        val popup = toolbarWindow ?: return
        val panel = toolbar ?: return
        val decor = window.decorView
        if (session == 0L || keyboardBottom <= 0f || decor.width == 0 || !decor.isAttachedToWindow) {
            popup.dismiss()
            return
        }
        panel.measure(
            View.MeasureSpec.makeMeasureSpec(decor.width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
        )
        val top = (decor.height - keyboardBottom.toInt() - panel.measuredHeight).coerceAtLeast(0)
        if (popup.isShowing) {
            popup.update(0, top, decor.width, panel.measuredHeight)
        } else {
            popup.width = decor.width
            popup.height = panel.measuredHeight
            popup.showAtLocation(decor, Gravity.TOP or Gravity.LEFT, 0, top)
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        publishConfiguration(newConfig)
        window.decorView.requestApplyInsets()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            window.decorView.requestApplyInsets()
        }
    }

    private fun publishSurface(view: View) {
        if (view.width <= 0 || view.height <= 0) return
        val density = resources.displayMetrics.density.toDouble()
        soliteMobileSetSurface(view.width, view.height, density)
    }

    private fun publishInsets(insets: WindowInsets) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val bars = insets.getInsets(
                WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()
            )
            soliteMobileSetSafeArea(
                bars.top.toFloat(),
                bars.right.toFloat(),
                bars.bottom.toFloat(),
                bars.left.toFloat(),
            )
        } else {
            @Suppress("DEPRECATION")
            soliteMobileSetSafeArea(
                insets.systemWindowInsetTop.toFloat(),
                insets.systemWindowInsetRight.toFloat(),
                insets.systemWindowInsetBottom.toFloat(),
                insets.systemWindowInsetLeft.toFloat(),
            )
        }
    }

    private fun publishConfiguration(configuration: Configuration) {
        val uiModeNight = configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        soliteMobileSetDarkMode(uiModeNight == Configuration.UI_MODE_NIGHT_YES)
        soliteMobileSetTextScale(configuration.fontScale)
    }
}
