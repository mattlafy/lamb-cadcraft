package org.cadcraft.android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import android.os.Process
import android.view.KeyEvent
import android.view.WindowManager
import android.widget.FrameLayout
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity
import org.json.JSONObject

/**
 * The window the Rust app draws in. GameActivity loads the library the manifest names
 * (`android.app.lib_name`) and calls its `android_main` (src/app.rs) on a thread of its own.
 *
 * LAMB T739: the activity also holds [CommandField], the text field the keyboard types into, and
 * reports the system bars and the keyboard, which the app keeps clear of. One JSON message each way:
 * [nativeEvent] to the app, [hostCommand] from it (src/bridge.rs has both).
 *
 * LAMB T740: [Documents] shows Android's document dialogs and writes saves back.
 *
 * LAMB T741: `paused` from [onPause] makes the app autosave at once; copies and pastes go through
 * Android's clipboard; and a real destroy ends the process (see [onDestroy]).
 *
 * LAMB T735: a fresh start checks for a newer published build ([Updater]).
 */
class MainActivity : GameActivity() {
    private lateinit var field: CommandField
    private val documents = Documents(this, ::send)
    private var imeShown = false

    /** One message to the app (src/jni_glue.rs). */
    private external fun nativeEvent(json: String)

    private fun send(message: JSONObject) = nativeEvent(message.toString())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The app draws behind the bars and the keyboard and keeps its controls clear of them itself;
        // from targetSdk 35 Android ignores adjustResize anyway.
        WindowCompat.setDecorFitsSystemWindows(window, false)
        // adjustResize still stops Android 8-14 from panning the window up over the keyboard.
        @Suppress("DEPRECATION")
        window.setSoftInputMode(
            WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE or WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN,
        )
        val content = findViewById<FrameLayout>(contentViewId)
        field = CommandField(this, ::send)
        content.addView(field, FrameLayout.LayoutParams(1, 1))
        ViewCompat.setOnApplyWindowInsetsListener(content) { _, insets ->
            val types = WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or
                WindowInsetsCompat.Type.ime()
            val i = insets.getInsets(types)
            send(
                JSONObject().put("type", "insets").put("left", i.left).put("top", i.top)
                    .put("right", i.right).put("bottom", i.bottom),
            )
            val shown = insets.isVisible(WindowInsetsCompat.Type.ime())
            if (shown != imeShown) {
                imeShown = shown
                send(JSONObject().put("type", "shown").put("on", shown))
            }
            // Unconsumed: GameActivity's own listener on the surface sees them too.
            insets
        }
        // Back with the keyboard hidden is Escape; it never closes the app. (The keyboard takes Back
        // itself while it is shown.)
        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() = send(JSONObject().put("type", "escape"))
            },
        )
        if (savedInstanceState == null) Updater.checkOnStart(this)
    }

    /** Android may stop the app any time after this: the app autosaves unsaved drawings now. */
    override fun onPause() {
        send(JSONObject().put("type", "paused"))
        super.onPause()
    }

    /**
     * GameActivity's onDestroy waits for the app's thread to end, and winit never tells it to, so a
     * destroy would hang until Android kills the process. By now `onStop` has had the app save its
     * settings and autosave (eframe saves when the surface goes away), and winit allows one event loop
     * per process, so the process ends here; the next launch starts fresh and offers recovery.
     */
    override fun onDestroy() {
        if (!isChangingConfigurations) Process.killProcess(Process.myPid())
        super.onDestroy()
    }

    /** GameActivity focuses its surface whenever the window gains focus; the field keeps it instead. */
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            mSurfaceView?.let {
                it.isFocusableInTouchMode = false
                it.isFocusable = false
            }
            field.requestFocus()
        }
    }

    // GameActivity hands every key the field does not take to the app, Back included, so Back reaches
    // the dispatcher only from here.
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        if (keyCode == KeyEvent.KEYCODE_BACK) true else super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            if (!event.isCanceled) onBackPressedDispatcher.onBackPressed()
            return true
        }
        return super.onKeyUp(keyCode, event)
    }

    /** One message from the app, on its own thread (src/jni_glue.rs); applied on the UI thread. */
    @Suppress("unused")
    fun hostCommand(json: String) {
        runOnUiThread {
            val message = runCatching { JSONObject(json) }.getOrNull() ?: return@runOnUiThread
            when (message.optString("type")) {
                "field" -> field.apply(message, ::keyboard)
                "clipboardSet" -> clipboard()?.setPrimaryClip(ClipData.newPlainText("CADCraft", message.optString("text")))
                "clipboardGet" -> send(JSONObject().put("type", "clipboard").put("id", message.optLong("id")).put("text", clipboardText()))
                else -> documents.handle(message)
            }
        }
    }

    @Deprecated("Documents uses startActivityForResult: each request code is a request's own id.")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (!documents.onResult(requestCode, resultCode, data)) super.onActivityResult(requestCode, resultCode, data)
    }

    private fun clipboard(): ClipboardManager? = getSystemService(ClipboardManager::class.java)

    /** The clipboard's text; empty when it holds none or Android refuses (the app is not in front). */
    private fun clipboardText(): String = runCatching {
        val clip = clipboard()?.primaryClip
        if (clip != null && clip.itemCount > 0) clip.getItemAt(0).coerceToText(this).toString() else ""
    }.getOrDefault("")

    private fun keyboard(show: Boolean) {
        val controller = WindowInsetsControllerCompat(window, field)
        if (show) {
            field.requestFocus()
            controller.show(WindowInsetsCompat.Type.ime())
        } else {
            controller.hide(WindowInsetsCompat.Type.ime())
        }
    }
}
