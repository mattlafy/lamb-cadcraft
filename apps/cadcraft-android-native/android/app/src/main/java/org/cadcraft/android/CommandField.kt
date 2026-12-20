package org.cadcraft.android

import android.annotation.SuppressLint
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import androidx.appcompat.widget.AppCompatEditText
import org.json.JSONObject

/**
 * The hidden text field the on-screen keyboard types into (LAMB T739). The text belongs to the app:
 * `apply` writes what the app sends (`field` messages, src/bridge.rs), and every edit, caret move or
 * key the field does not edit with goes back through `send`. Carets are in UTF-16 units, as Android
 * counts them.
 */
@SuppressLint("ViewConstructor")
class CommandField(context: Context, private val send: (JSONObject) -> Unit) : AppCompatEditText(context) {
    /** The last `rev` applied; edits are stamped with it. */
    private var rev = 0L

    /** Set while the app's text is written, so it is not sent back. */
    private var applying = false

    /**
     * Set once this class's own fields exist: `EditText`'s constructor already moves the selection,
     * before `send` is assigned.
     */
    private var ready = false

    init {
        // No suggestions and no composing on common keyboards: each key reaches the app at once.
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
        imeOptions = EditorInfo.IME_ACTION_SEND or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_FULLSCREEN
        maxLines = 1
        background = null
        setTextColor(Color.TRANSPARENT)
        isCursorVisible = false
        isFocusable = true
        isFocusableInTouchMode = true
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) = sendText()
        })
        setOnEditorActionListener { _, _, _ ->
            send(JSONObject().put("type", "submit"))
            true
        }
        setOnKeyListener { _, keyCode, event -> onKey(keyCode, event) }
        ready = true
    }

    private fun sendText() {
        if (!ready || applying) return
        val text = text?.toString() ?: ""
        send(
            JSONObject().put("type", "text").put("text", text)
                .put("caret", selectionStart.coerceIn(0, text.length)).put("rev", rev),
        )
    }

    /** The arrows move the caret here, and the app follows it. */
    override fun onSelectionChanged(selStart: Int, selEnd: Int) {
        super.onSelectionChanged(selStart, selEnd)
        sendText()
    }

    /** A physical key the field does not edit with goes to the app as a `key`, by egui's name. */
    private fun onKey(keyCode: Int, event: KeyEvent): Boolean {
        val chord = event.isCtrlPressed || event.isAltPressed
        val name = when {
            keyCode == KeyEvent.KEYCODE_ESCAPE -> "Escape"
            keyCode == KeyEvent.KEYCODE_TAB -> "Tab"
            keyCode == KeyEvent.KEYCODE_ENTER || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER -> "Enter"
            keyCode == KeyEvent.KEYCODE_DPAD_UP -> "ArrowUp"
            keyCode == KeyEvent.KEYCODE_DPAD_DOWN -> "ArrowDown"
            keyCode in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> "F${keyCode - KeyEvent.KEYCODE_F1 + 1}"
            chord -> chordName(keyCode, event)
            else -> null
        } ?: return false
        if (event.action == KeyEvent.ACTION_DOWN) {
            send(
                JSONObject().put("type", "key").put("name", name).put("ctrl", event.isCtrlPressed)
                    .put("alt", event.isAltPressed).put("shift", event.isShiftPressed),
            )
        }
        return true
    }

    private fun chordName(keyCode: Int, event: KeyEvent): String? = when (keyCode) {
        in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z -> ('A' + (keyCode - KeyEvent.KEYCODE_A)).toString()
        in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> ('0' + (keyCode - KeyEvent.KEYCODE_0)).toString()
        else -> event.getUnicodeChar(0).takeIf { it > 0 }?.toChar()?.toString()
    }

    /** A `field` message from the app: its text for a new `rev`, and any keyboard or paste request. */
    fun apply(message: JSONObject, keyboard: (Boolean) -> Unit) {
        val newRev = message.optLong("rev")
        if (newRev != rev) {
            val text = message.optString("text")
            applying = true
            setText(text)
            setSelection(message.optInt("caret").coerceIn(0, text.length))
            rev = newRev
            applying = false
        }
        when (message.optString("keyboard")) {
            "show" -> keyboard(true)
            "hide" -> keyboard(false)
        }
        if (message.optBoolean("paste")) {
            val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
            val text = if (clip != null && clip.itemCount > 0) clip.getItemAt(0).coerceToText(context).toString() else ""
            send(JSONObject().put("type", "paste").put("text", text))
        }
    }
}
