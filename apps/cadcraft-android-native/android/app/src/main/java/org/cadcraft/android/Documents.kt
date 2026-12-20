package org.cadcraft.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.MimeTypeMap
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors

/**
 * Android's document dialogs for the app (LAMB T740). The app works with real paths, so a picked
 * document is copied into the folder the request names (`files/docs/<n>`), and a saved file is
 * written back to its document when the app asks (`publish`). Each request and each publish has
 * its own id, answered once: `picked`, `cancelled` or `published` (src/bridge.rs, src/documents.rs).
 *
 * Copies run on one worker thread, never on the UI thread. The idea of copying documents into the
 * app's folder comes from storytold/cadcraft#2068.
 */
class Documents(private val activity: Activity, private val send: (JSONObject) -> Unit) {
    private class Request(val id: Long, val save: Boolean, val dir: String)

    /** The dialogs open, by request code. */
    private val requests = HashMap<Int, Request>()
    private val worker = Executors.newSingleThreadExecutor()

    /** Act on `message` from the app; false when it is not a document message. */
    fun handle(message: JSONObject): Boolean {
        when (message.optString("type")) {
            "pickOpen" -> {
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
                    .addFlags(
                        Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                            Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION,
                    )
                start(intent, Request(message.getLong("id"), false, message.getString("dir")))
            }
            "pickSave" -> {
                val name = safeName(message.getString("name"))
                val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(mimeOf(name)).putExtra(Intent.EXTRA_TITLE, name)
                start(intent, Request(message.getLong("id"), true, message.getString("dir")))
            }
            "publish" -> publish(message.getLong("id"), message.getString("path"), Uri.parse(message.getString("uri")))
            else -> return false
        }
        return true
    }

    private fun start(intent: Intent, request: Request) {
        val code = REQUEST_BASE + (request.id % 0x3FFF).toInt()
        requests[code] = request
        try {
            @Suppress("DEPRECATION")
            activity.startActivityForResult(intent, code)
        } catch (e: ActivityNotFoundException) {
            Log.w(TAG, "no document dialog", e)
            requests.remove(code)
            cancelled(request.id)
        }
    }

    /** A dialog's answer; false when `code` is not one of these dialogs. */
    fun onResult(code: Int, result: Int, data: Intent?): Boolean {
        val request = requests.remove(code) ?: return code in REQUEST_BASE until REQUEST_BASE + 0x4000
        val uri = data?.data
        if (result != Activity.RESULT_OK || uri == null) {
            cancelled(request.id)
            return true
        }
        val granted = data.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        // Kept across restarts where the provider allows it, so Recent Files can still write back.
        runCatching { activity.contentResolver.takePersistableUriPermission(uri, granted) }
            .onFailure { Log.i(TAG, "permission not persisted for $uri: $it") }
        val canWrite = request.save || (granted and Intent.FLAG_GRANT_WRITE_URI_PERMISSION != 0 && supportsWrite(uri))
        worker.execute {
            try {
                val dir = File(request.dir)
                dir.mkdirs()
                val file = File(dir, safeName(displayName(uri) ?: uri.lastPathSegment ?: "document"))
                if (!request.save) {
                    val input = activity.contentResolver.openInputStream(uri) ?: error("the document could not be read")
                    input.use { i -> file.outputStream().use { o -> i.copyTo(o) } }
                }
                send(
                    JSONObject().put("type", "picked").put("id", request.id).put("path", file.path)
                        .put("uri", uri.toString()).put("writable", canWrite),
                )
            } catch (e: Exception) {
                Log.e(TAG, "pick $uri failed", e)
                cancelled(request.id)
            }
        }
        return true
    }

    private fun publish(id: Long, path: String, uri: Uri) {
        worker.execute {
            val answer = JSONObject().put("type", "published").put("id", id)
            try {
                val output = activity.contentResolver.openOutputStream(uri, "wt") ?: error("the document could not be opened for writing")
                File(path).inputStream().use { i -> output.use { o -> i.copyTo(o) } }
                answer.put("ok", true)
            } catch (e: Exception) {
                Log.e(TAG, "publish $path to $uri failed", e)
                answer.put("ok", false).put("error", e.message ?: e.javaClass.simpleName)
            }
            send(answer)
        }
    }

    private fun cancelled(id: Long) = send(JSONObject().put("type", "cancelled").put("id", id))

    private fun displayName(uri: Uri): String? = runCatching {
        activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    }.getOrNull()

    private fun supportsWrite(uri: Uri): Boolean = runCatching {
        activity.contentResolver.query(uri, arrayOf(DocumentsContract.Document.COLUMN_FLAGS), null, null, null)?.use {
            it.moveToFirst() && it.getInt(0) and DocumentsContract.Document.FLAG_SUPPORTS_WRITE != 0
        } ?: false
    }.getOrDefault(false)

    companion object {
        private const val TAG = "CADCraftDocuments"
        private const val REQUEST_BASE = 0x4000
        /** Drawing extensions, which the save dialog must not retype. */
        private val DRAWINGS = setOf("dwg", "dxf", "dwt")

        /** As src/documents.rs `safe_name`: the last path segment, no control characters, never `.` or `..`. */
        fun safeName(name: String): String {
            val last = name.substringAfterLast('/').substringAfterLast('\\')
            val clean = last.filterNot { it.isISOControl() }.trim()
            return if (clean.isEmpty() || clean == "." || clean == "..") "document" else clean
        }

        /** A drawing goes out untyped: the dialog then keeps the extension the user types (`.dwg`
         *  or `.dxf`, which picks the format), where a typed one gets its own extension appended
         *  (`plan.dwg.dxf`). Other files keep their extension's type. */
        private fun mimeOf(name: String): String {
            val ext = name.substringAfterLast('.', "").lowercase()
            if (ext in DRAWINGS) return "application/octet-stream"
            return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
        }
    }
}
