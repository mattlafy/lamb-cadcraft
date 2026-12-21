package org.cadcraft.android

import android.app.Activity
import android.app.AlertDialog
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.core.content.pm.PackageInfoCompat
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.Executors

/** The published `latest.json` (written by LAMB `scripts/deploy.sh --apk`). */
data class Manifest(
    val versionCode: Long,
    val versionName: String,
    val apk: String,
    val sha256: String,
    val size: Long,
)

/**
 * In-app update: on a fresh start, read [MANIFEST_URL]; when it names a higher versionCode than
 * the installed one, download and verify the APK in the background, then offer Install / Later
 * once. Install goes through a PackageInstaller session, so Android always asks the user to confirm.
 */
object Updater {
    const val MANIFEST_URL = "https://bytescope.com/lamb-android/latest.json"
    private const val TAG = "CADCraftWeb"
    private const val TIMEOUT_MS = 10_000
    private const val ACTION_INSTALL_STATUS = "org.cadcraft.android.UPDATE_INSTALL_STATUS"

    // ---- pure parts (JVM-tested) ----

    /** The manifest, or null when the JSON is malformed or any field is missing or invalid. */
    fun parseManifest(json: String): Manifest? = try {
        val o = JSONObject(json)
        val keys = listOf("versionCode", "versionName", "apk", "sha256", "size")
        if (keys.any { !o.has(it) }) {
            null
        } else {
            val m = Manifest(
                versionCode = o.getLong("versionCode"),
                versionName = o.getString("versionName"),
                apk = o.getString("apk"),
                sha256 = o.getString("sha256").lowercase(),
                size = o.getLong("size"),
            )
            val apkOk = m.apk.isNotEmpty() && !m.apk.contains('/') && !m.apk.contains("..")
            val shaOk = m.sha256.length == 64 && m.sha256.all { it in '0'..'9' || it in 'a'..'f' }
            if (apkOk && shaOk && m.size > 0 && m.versionCode > 0) m else null
        }
    } catch (e: Exception) {
        null
    }

    fun isNewer(installed: Long, m: Manifest): Boolean = m.versionCode > installed

    /** The APK's URL: the manifest URL's directory plus the manifest's `apk`. */
    fun apkUrl(manifestUrl: String, m: Manifest): String =
        manifestUrl.substring(0, manifestUrl.lastIndexOf('/') + 1) + m.apk

    fun sha256Hex(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                digest.update(buf, 0, n)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    // ---- Android side ----

    /** Called from MainActivity.onCreate on a fresh start only. */
    fun checkOnStart(activity: Activity) {
        val installed = try {
            PackageInfoCompat.getLongVersionCode(
                activity.packageManager.getPackageInfo(activity.packageName, 0)
            )
        } catch (e: Exception) {
            Log.d(TAG, "Update check skipped: no package info ($e)")
            return
        }
        val cacheDir = activity.cacheDir
        val executor = Executors.newSingleThreadExecutor()
        executor.execute {
            try {
                val m = parseManifest(String(fetch(MANIFEST_URL), Charsets.UTF_8))
                if (m == null) {
                    Log.d(TAG, "Update check: bad manifest")
                    return@execute
                }
                if (!isNewer(installed, m)) {
                    Log.d(TAG, "Update check: installed $installed is current (${m.versionCode})")
                    return@execute
                }
                val dir = File(cacheDir, "update").apply { mkdirs() }
                dir.listFiles()?.filter { it.name != m.apk }?.forEach { it.delete() }
                val apk = File(dir, m.apk)
                if (!(apk.length() == m.size && sha256Hex(apk) == m.sha256)) {
                    download(apkUrl(MANIFEST_URL, m), apk)
                    if (apk.length() != m.size || sha256Hex(apk) != m.sha256) {
                        apk.delete()
                        Log.d(TAG, "Update check: ${m.apk} failed size/sha256 verification")
                        return@execute
                    }
                }
                activity.runOnUiThread { offer(activity, m, apk) }
            } catch (e: Exception) {
                Log.d(TAG, "Update check failed: $e")
            } finally {
                executor.shutdown()
            }
        }
    }

    private fun open(url: String): HttpURLConnection =
        (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = TIMEOUT_MS
            readTimeout = TIMEOUT_MS
            useCaches = false
        }

    private fun fetch(url: String): ByteArray {
        val c = open(url)
        try {
            if (c.responseCode != 200) throw java.io.IOException("HTTP ${c.responseCode} for $url")
            return c.inputStream.use { it.readBytes() }
        } finally {
            c.disconnect()
        }
    }

    private fun download(url: String, to: File) {
        val c = open(url)
        try {
            if (c.responseCode != 200) throw java.io.IOException("HTTP ${c.responseCode} for $url")
            c.inputStream.use { input -> to.outputStream().use { input.copyTo(it) } }
        } finally {
            c.disconnect()
        }
    }

    private fun offer(activity: Activity, m: Manifest, apk: File) {
        if (activity.isFinishing || activity.isDestroyed) return
        AlertDialog.Builder(activity)
            .setTitle("Update available")
            .setMessage("LAMB ${m.versionName} is ready")
            .setPositiveButton("Install") { _, _ -> install(activity, apk) }
            .setNegativeButton("Later", null)
            .show()
    }

    private fun install(activity: Activity, apk: File) {
        if (!activity.packageManager.canRequestPackageInstalls()) {
            // The offer comes back on the next start, once the user has allowed this source.
            activity.startActivity(
                Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:${activity.packageName}")
                )
            )
            return
        }
        try {
            val installer = activity.packageManager.packageInstaller
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
            params.setSize(apk.length())
            val sessionId = installer.createSession(params)
            installer.openSession(sessionId).use { session ->
                apk.inputStream().use { input ->
                    session.openWrite("update.apk", 0, apk.length()).use { out ->
                        input.copyTo(out)
                        session.fsync(out)
                    }
                }
                registerStatusReceiver(activity.applicationContext)
                val intent = Intent(ACTION_INSTALL_STATUS).setPackage(activity.packageName)
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                val pending = PendingIntent.getBroadcast(activity, sessionId, intent, flags)
                session.commit(pending.intentSender)
            }
        } catch (e: Exception) {
            Log.e(TAG, "Update install failed", e)
        }
    }

    private var receiverRegistered = false

    private fun registerStatusReceiver(context: Context) {
        if (receiverRegistered) return
        receiverRegistered = true
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context, intent: Intent) {
                val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
                if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                    @Suppress("DEPRECATION")
                    val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
                    confirm?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    if (confirm != null) ctx.startActivity(confirm)
                } else {
                    Log.d(
                        TAG,
                        "Update install status $status: " +
                            "${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}"
                    )
                }
            }
        }
        val filter = IntentFilter(ACTION_INSTALL_STATUS)
        if (Build.VERSION.SDK_INT >= 33) {
            context.registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(receiver, filter)
        }
    }
}
