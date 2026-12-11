package dev.solite.mobilefullscreen

import android.app.NativeActivity
import android.content.res.Configuration
import android.os.Bundle
import android.view.View
import android.view.WindowInsets
import android.view.WindowManager

class SoliteActivity : NativeActivity() {
    companion object {
        init {
            System.loadLibrary("solite_mobile_fullscreen_demo")
        }
    }

    external fun soliteMobileSetSurface(width: Int, height: Int, scaleFactor: Double)
    external fun soliteMobileSetSafeArea(top: Float, right: Float, bottom: Float, left: Float)
    external fun soliteMobileSetKeyboardInset(bottom: Float)
    external fun soliteMobileSetDarkMode(enabled: Boolean)
    external fun soliteMobileSetTextScale(scaleFactor: Float)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.decorView.systemUiVisibility =
            View.SYSTEM_UI_FLAG_FULLSCREEN or
                View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_LAYOUT_STABLE
        window.decorView.setOnApplyWindowInsetsListener { view, insets ->
            publishSurface(view)
            publishInsets(insets)
            insets
        }
        window.decorView.addOnLayoutChangeListener { view, _, _, _, _, _, _, _, _ ->
            publishSurface(view)
        }
        publishConfiguration(resources.configuration)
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
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
            val bars = insets.getInsets(
                WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()
            )
            val ime = insets.getInsets(WindowInsets.Type.ime())
            soliteMobileSetSafeArea(
                bars.top.toFloat(),
                bars.right.toFloat(),
                bars.bottom.toFloat(),
                bars.left.toFloat(),
            )
            soliteMobileSetKeyboardInset(ime.bottom.toFloat())
        } else {
            @Suppress("DEPRECATION")
            soliteMobileSetSafeArea(
                insets.systemWindowInsetTop.toFloat(),
                insets.systemWindowInsetRight.toFloat(),
                insets.systemWindowInsetBottom.toFloat(),
                insets.systemWindowInsetLeft.toFloat(),
            )
            soliteMobileSetKeyboardInset(0f)
        }
    }

    private fun publishConfiguration(configuration: Configuration) {
        val uiModeNight = configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        soliteMobileSetDarkMode(uiModeNight == Configuration.UI_MODE_NIGHT_YES)
        soliteMobileSetTextScale(configuration.fontScale)
    }
}
