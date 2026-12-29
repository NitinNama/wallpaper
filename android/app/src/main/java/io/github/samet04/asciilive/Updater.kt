package io.github.samet04.asciilive

import android.app.Activity
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlin.concurrent.thread

/**
 * Fragt GitHub nach der neuesten Version und spielt sie auf Wunsch ein. Gesendet wird nichts außer der Anfrage selbst.
 * Die geladene Datei muss zu Größe und Prüfsumme passen, die GitHub nennt; danach fragt Android selbst noch einmal nach und
 * lässt nur eine Datei mit derselben Signatur zu.
 */
class Updater(private val act: Activity, private val tell: (JSONObject) -> Unit) {
    private val prefs = act.getSharedPreferences("asciilive", Context.MODE_PRIVATE)
    private class Release(val version: String, val tag: String, val page: String, val url: String?, val size: Long, val sha: String?)
    @Volatile private var found: Release? = null
    @Volatile private var busy = false
    private var receiver: BroadcastReceiver? = null

    /** manual: auf Knopfdruck, also immer fragen und auch „nichts Neues“ melden */
    fun check(manual: Boolean) {
        val now = System.currentTimeMillis()
        if (busy || (!manual && now - prefs.getLong(CHECKED, 0) < 86_400_000L)) return
        busy = true
        thread(name = "update-check") {
            try {
                val r = latest()
                prefs.edit().putLong(CHECKED, now).apply()
                when {
                    r == null || !newer(r.version, BuildConfig.VERSION_NAME) -> if (manual) say("none")
                    !manual && prefs.getString(SKIPPED, null) == r.tag -> Unit
                    else -> { found = r; tell(JSONObject().put("state", "new").put("version", r.version).put("page", r.page)) }
                }
            } catch (e: Exception) {
                Log.w(TAG, "Update-Prüfung", e)
                if (manual) say("fail")
            } finally { busy = false }
        }
    }

    fun skip() { found?.let { prefs.edit().putString(SKIPPED, it.tag).apply() } }

    /** Laden, prüfen, einspielen. Ohne Prüfsumme oder APK im Release bleibt nur die Seite im Browser. */
    fun install() {
        val r = found ?: return
        if (r.url == null || r.sha == null || r.size <= 0) { open(r.page); return }
        if (!act.packageManager.canRequestPackageInstalls()) {
            say("allow")
            try { act.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + act.packageName))) } catch (_: ActivityNotFoundException) { open(r.page) }
            return
        }
        if (busy) return
        busy = true
        thread(name = "update-load") {
            val file = File(act.cacheDir, "update.apk")
            try {
                if (!load(r, file)) { say("broken"); return@thread }
                commit(file)
            } catch (e: Exception) {
                Log.w(TAG, "Update", e)
                say("fail")
            } finally { file.delete(); busy = false }
        }
    }

    fun close() { receiver?.let { try { act.unregisterReceiver(it) } catch (_: IllegalArgumentException) { /* schon weg */ } }; receiver = null }

    // ------------------------------------------------------------
    private fun latest(): Release? {
        val c = connect("https://api.github.com/repos/$REPO/releases/latest")
        try {
            if (c.responseCode == 404) return null
            if (c.responseCode != 200) throw IOException("HTTP ${c.responseCode}")
            val bytes = c.inputStream.use { s -> s.readNBytesCompat(2_000_000) }
            val o = JSONObject(bytes.decodeToString())
            val tag = o.optString("tag_name")
            val version = tag.trimStart('v', 'V').substringBefore('-')
            if (!Regex("""\d{1,4}(\.\d{1,4}){1,3}""").matches(version)) return null
            val page = o.optString("html_url").takeIf { it.startsWith("https://github.com/$REPO/") } ?: "https://github.com/$REPO/releases/latest"
            val assets = o.optJSONArray("assets")
            for (i in 0 until (assets?.length() ?: 0)) {
                val a = assets!!.getJSONObject(i)
                if (a.optString("name") != "AsciiLive-android.apk") continue
                val url = a.optString("browser_download_url").takeIf { it.startsWith("https://github.com/$REPO/releases/download/") }
                val sha = a.optString("digest").takeIf { it.startsWith("sha256:") }?.substring(7)?.lowercase()
                return Release(version, tag, page, url, a.optLong("size"), sha)
            }
            return null // Version ohne Android-Datei: für das Handy gibt es noch nichts Neues
        } finally { c.disconnect() }
    }

    private fun load(r: Release, to: File): Boolean {
        val c = connect(r.url!!)
        try {
            if (c.responseCode != 200) throw IOException("HTTP ${c.responseCode}")
            val sum = MessageDigest.getInstance("SHA-256")
            var n = 0L
            var shown = -1
            c.inputStream.use { input ->
                to.outputStream().use { out ->
                    val buf = ByteArray(65536)
                    while (true) {
                        val k = input.read(buf)
                        if (k < 0) break
                        n += k
                        if (n > r.size) return false
                        sum.update(buf, 0, k); out.write(buf, 0, k)
                        val p = (n * 100 / r.size).toInt()
                        if (p != shown) { shown = p; tell(JSONObject().put("state", "busy").put("percent", p)) }
                    }
                }
            }
            return n == r.size && sum.digest().joinToString("") { "%02x".format(it) } == r.sha
        } finally { c.disconnect() }
    }

    private fun commit(file: File) {
        val installer = act.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(act.packageName); setSize(file.length()) }
        val id = installer.createSession(params)
        installer.openSession(id).use { s ->
            s.openWrite("update", 0, file.length()).use { out -> file.inputStream().use { it.copyTo(out) }; s.fsync(out) }
            listen()
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
            s.commit(PendingIntent.getBroadcast(act, id, Intent(DONE).setPackage(act.packageName), flags).intentSender)
        }
    }

    /** Android meldet sich zurück: erst mit der Nachfrage an den Nutzer, danach mit dem Ergebnis */
    private fun listen() {
        if (receiver != null) return
        val r = object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) {
                when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                    PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                        @Suppress("DEPRECATION") val ask = if (Build.VERSION.SDK_INT >= 33) i.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java) else i.getParcelableExtra(Intent.EXTRA_INTENT)
                        say("ask")
                        try { act.startActivity(ask ?: return) } catch (_: ActivityNotFoundException) { say("fail") }
                    }
                    PackageInstaller.STATUS_SUCCESS -> Unit // die App startet neu
                    PackageInstaller.STATUS_FAILURE_ABORTED -> say("ask")
                    else -> { Log.w(TAG, "Einspielen: " + i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)); say("fail") }
                }
            }
        }
        receiver = r
        if (Build.VERSION.SDK_INT >= 33) act.registerReceiver(r, IntentFilter(DONE), Context.RECEIVER_NOT_EXPORTED)
        else @Suppress("UnspecifiedRegisterReceiverFlag") act.registerReceiver(r, IntentFilter(DONE), INTERNAL, null)
    }

    private fun connect(url: String) = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = 15_000; readTimeout = 20_000; instanceFollowRedirects = true
        setRequestProperty("User-Agent", "AsciiLive-Android/" + BuildConfig.VERSION_NAME)
        if (url.startsWith("https://api.")) setRequestProperty("Accept", "application/vnd.github+json")
    }

    private fun java.io.InputStream.readNBytesCompat(max: Int): ByteArray {
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(16384)
        while (out.size() < max) { val k = read(buf); if (k < 0) break; out.write(buf, 0, k) }
        return out.toByteArray()
    }

    private fun say(state: String) = tell(JSONObject().put("state", state))
    private fun open(url: String) { try { act.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } catch (_: ActivityNotFoundException) { say("fail") } }

    companion object {
        private const val TAG = "AsciiLive"
        private const val REPO = "samet04/AsciiLive"
        private const val CHECKED = "updateChecked"
        private const val SKIPPED = "updateSkipped"
        private const val DONE = "io.github.samet04.asciilive.UPDATE"
        /** eigene Berechtigung mit Signaturschutz: Vor Android 13 kann so keine andere App diese Nachricht fälschen */
        private const val INTERNAL = "io.github.samet04.asciilive.INTERNAL"

        /** 1.10.0 ist neuer als 1.9.2 */
        fun newer(a: String, b: String): Boolean {
            val x = a.split('.').map { it.toIntOrNull() ?: 0 }
            val y = b.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
            for (i in 0 until maxOf(x.size, y.size)) { val d = x.getOrElse(i) { 0 } - y.getOrElse(i) { 0 }; if (d != 0) return d > 0 }
            return false
        }
    }
}
