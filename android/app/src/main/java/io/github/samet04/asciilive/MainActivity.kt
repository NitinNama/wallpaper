package io.github.samet04.asciilive

import android.annotation.SuppressLint
import android.app.Activity
import android.app.WallpaperManager
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Intent
import android.content.pm.ActivityInfo
import android.graphics.Color
import android.graphics.drawable.Animatable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.Gravity
import android.view.View
import android.view.ViewTreeObserver
import android.view.WindowInsets
import android.view.WindowManager
import android.view.animation.PathInterpolator
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.widget.FrameLayout
import android.widget.ImageView
import android.window.BackEvent
import android.window.OnBackAnimationCallback
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import org.json.JSONException
import org.json.JSONObject
import java.time.Duration
import java.time.Instant

/** Die Galerie: eine einzige WebView mit der Oberfläche aus assets/app. */
class MainActivity : Activity() {
    private lateinit var store: Store
    private lateinit var root: FrameLayout
    private var web: WebView? = null
    private var ready = false
    private var crashes = 0
    private var bars = "0,0"
    private var loaded = false // Galerie ist gezeichnet, die Startanimation darf enden
    private var opened = false // Galerie ist hereingekommen
    private var backCallback: Any? = null
    private var link: String? = null // Inhalt eines Verbindungslinks, bis die Galerie bereit ist
    private val tilt by lazy { Tilt(this) { x, y -> js("App.tilt($x,$y)") } }
    private val updater by lazy { Updater(this) { o -> runOnUiThread { js("App.update($o)") } } }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        store = Store(this)
        if (state == null) readLink(intent)
        root = FrameLayout(this)
        setContentView(root)
        edgeToEdge()
        root.setOnApplyWindowInsetsListener { v, i -> insets(v, i); i }
        if (state != null) opened = true else splash()
        // Vor Android 12 erst das Logo zeichnen, dann laden: Die WebView zu erzeugen hält die Oberfläche kurz an
        if (state == null && Build.VERSION.SDK_INT < 31) root.postDelayed({ if (!isDestroyed) build() }, 80) else build()
    }

    override fun onNewIntent(i: Intent) { super.onNewIntent(i); readLink(i); passLink() }

    /** „Handy und PC verbinden“: asciilive://connect?d=… oder die Projektseite mit …#… Die Galerie prüft den Inhalt und fragt nach. */
    private fun readLink(i: Intent?) {
        val u = i?.data ?: return
        if (i.action != Intent.ACTION_VIEW) return
        val code = (if (u.scheme == "asciilive") u.getQueryParameter("d") else u.fragment) ?: return
        if (CODE.matches(code)) link = code
    }
    private fun passLink() { val c = link ?: return; if (!ready || !loaded) return; link = null; js("App.connect('$c')") }

    private fun build() {
        ready = false
        web?.let { root.removeView(it); it.destroy() }
        web = newWebView(this, object : AssetClient(this@MainActivity) {
            override fun onPageFinished(view: WebView, url: String) { ready = true; js("App.insets($bars)") }
            override fun gone() { ready = false; if (crashes++ < 5) root.postDelayed({ if (!isDestroyed) build() }, 800L * crashes) }
        }).also {
            it.setBackgroundColor(getColor(R.color.bg))
            it.addJavascriptInterface(Bridge(), "Native")
            root.addView(it, 0, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT)) // unter dem Startbild
            it.loadUrl("$ORIGIN/app/index.html")
        }
    }

    // ------------------------------------------------------------ Start
    /**
     * Startanimation: Im Logo zeichnen sich die beiden Schrägstriche, dann blendet es in die Galerie über.
     * Ab Android 12 zeigt sie das System beim Antippen des Symbols, davor übernimmt das die App selbst.
     */
    private fun splash() {
        if (Build.VERSION.SDK_INT >= 31) {
            splashScreen.setOnExitAnimationListener { v ->
                opened = true
                val left = v.iconAnimationStart?.let { a -> v.iconAnimationDuration?.let { d -> Duration.between(Instant.now(), a.plus(d)).toMillis() } } ?: 0
                v.postDelayed({ leave(v, v.iconView) { v.remove() } }, left.coerceIn(0, 1000))
            }
            // Das Startbild bleibt stehen, bis die Galerie fertig ist – aber nie länger als vier Sekunden
            val until = SystemClock.uptimeMillis() + 4000
            root.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
                override fun onPreDraw(): Boolean {
                    if (!loaded && SystemClock.uptimeMillis() < until) { root.postInvalidateDelayed(16); return false }
                    root.viewTreeObserver.removeOnPreDrawListener(this)
                    return true
                }
            })
        } else {
            val size = (288 * resources.displayMetrics.density).toInt()
            val logo = ImageView(this).apply { setImageResource(R.drawable.splash) }
            val cover = FrameLayout(this).apply { setBackgroundColor(getColor(R.color.bg)); addView(logo, FrameLayout.LayoutParams(size, size, Gravity.CENTER)) }
            root.addView(cover, FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT)
            cover.post { (logo.drawable as? Animatable)?.start() }
            val started = SystemClock.uptimeMillis()
            cover.postDelayed(object : Runnable {
                override fun run() {
                    if (!loaded && SystemClock.uptimeMillis() - started < 15000) { cover.postDelayed(this, 40); return }
                    opened = true
                    leave(cover, logo) { root.removeView(cover) }
                }
            }, 750)
        }
    }

    private fun leave(cover: View, logo: View?, done: () -> Unit) {
        js("App.enter()")
        val ease = PathInterpolator(.2f, 0f, 0f, 1f)
        logo?.animate()?.scaleX(.86f)?.scaleY(.86f)?.alpha(0f)?.setDuration(220)?.setInterpolator(ease)?.start()
        cover.animate().alpha(0f).setStartDelay(60).setDuration(260).setInterpolator(ease).withEndAction(done).start()
    }

    @Suppress("DEPRECATION")
    private fun edgeToEdge() {
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= 28) window.attributes = window.attributes.apply { layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES }
        if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
        if (Build.VERSION.SDK_INT >= 30) window.setDecorFitsSystemWindows(false)
        else window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
    }

    @Suppress("DEPRECATION")
    private fun insets(v: View, i: WindowInsets) {
        val d = resources.displayMetrics.density
        var top = i.systemWindowInsetTop
        var bottom = i.systemWindowInsetBottom
        if (Build.VERSION.SDK_INT >= 30) {
            val b = i.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            val ime = i.getInsets(WindowInsets.Type.ime()).bottom
            top = b.top; bottom = if (ime > 0) 0 else b.bottom
            v.setPadding(b.left, 0, b.right, ime) // Tastatur: Seite darüber zusammenschieben
        }
        bars = "${top / d},${bottom / d}"
        js("App.insets($bars)")
    }

    private fun js(code: String, result: ((String) -> Unit)? = null) { if (ready) web?.evaluateJavascript(code) { result?.invoke(it) } else result?.invoke("false") }

    /**
     * Zurück-Geste ab Android 13. Angemeldet ist sie nur, solange in der Galerie etwas zu schließen ist;
     * sonst zeigt Android selbst die Animation zurück zum Startbildschirm. Ab Android 14 folgt die Ansicht dem Finger.
     */
    private fun catchBack(on: Boolean) {
        if (Build.VERSION.SDK_INT < 33 || on == (backCallback != null)) return
        val old = backCallback as? OnBackInvokedCallback
        if (old != null) { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(old); backCallback = null; return }
        val new = if (Build.VERSION.SDK_INT >= 34) object : OnBackAnimationCallback {
            override fun onBackProgressed(e: BackEvent) = js("App.dragBack(${e.progress})")
            override fun onBackCancelled() = js("App.dropBack()")
            override fun onBackInvoked() = back()
        } else OnBackInvokedCallback { back() }
        onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, new)
        backCallback = new
    }

    /** Zurück: erst Ansichten in der Galerie schließen, dann die App */
    private fun back() = js("App.back()") { if (it != "true") finish() }

    /** bis Android 12; danach meldet sich der OnBackInvokedDispatcher (siehe onCreate) */
    @Deprecated("nur für ältere Versionen")
    @SuppressLint("GestureBackNavigation")
    @Suppress("OVERRIDE_DEPRECATION")
    override fun onBackPressed() = back()

    override fun onResume() { super.onResume(); web?.onResume(); js("App.resume()") }
    override fun onPause() { tilt.set(false); js("App.pause()"); web?.onPause(); super.onPause() }
    override fun onDestroy() { tilt.set(false); updater.close(); root.removeAllViews(); web?.destroy(); web = null; super.onDestroy() }

    private val component get() = ComponentName(this, WallService::class.java)

    private fun active(): Boolean {
        val m = WallpaperManager.getInstance(this)
        if (m.wallpaperInfo?.component == component) return true
        return Build.VERSION.SDK_INT >= 34 && m.getWallpaperInfo(WallpaperManager.FLAG_LOCK)?.component == component
    }

    /** Systemdialog „Hintergrund festlegen“; ältere oder angepasste Systeme zeigen stattdessen die Liste aller Live-Hintergründe */
    private fun picker(): String {
        val direct = Intent(WallpaperManager.ACTION_CHANGE_LIVE_WALLPAPER).putExtra(WallpaperManager.EXTRA_LIVE_WALLPAPER_COMPONENT, component)
        for (i in listOf(direct, Intent(WallpaperManager.ACTION_LIVE_WALLPAPER_CHOOSER))) {
            try { startActivity(i); return "picker" } catch (_: ActivityNotFoundException) { /* nächster Versuch */ } catch (_: SecurityException) { /* gesperrt */ }
        }
        return "none"
    }

    /** Aufrufe aus der Galerie. In dieser WebView läuft nur Code aus der App. */
    @Suppress("unused")
    private inner class Bridge {
        @SuppressLint("WebViewApiAvailability")
        @JavascriptInterface fun load(): String = JSONObject()
            .put("current", store.current).put("active", active()).put("data", store.data).put("lang", store.lang())
            .put("version", BuildConfig.VERSION_NAME).put("sdk", Build.VERSION.SDK_INT)
            .put("webview", WebView.getCurrentWebViewPackage()?.versionName ?: "").toString()

        /** Die Galerie steht samt der ersten Vorschaubilder */
        @JavascriptInterface fun ready() = runOnUiThread {
            ready = true; loaded = true
            js("App.insets($bars)")
            root.invalidate()
            passLink()
            if (opened) js("App.enter()") else root.postDelayed({ if (!opened) { opened = true; js("App.enter()") } }, 1500) // falls das System keine Startanimation zeigt
        }
        @JavascriptInterface fun tilt(on: Boolean) = runOnUiThread { tilt.set(on && store.depth() > 0) }
        @JavascriptInterface fun checkUpdate(manual: Boolean) = updater.check(manual)
        @JavascriptInterface fun installUpdate() = runOnUiThread { updater.install() }
        @JavascriptInterface fun skipUpdate() = updater.skip()
        @JavascriptInterface fun copy(text: String) = runOnUiThread { getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("ascii live", text)) }
        @JavascriptInterface fun share(text: String) = runOnUiThread { startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), null)) }
        @JavascriptInterface fun canBack(on: Boolean) = runOnUiThread { catchBack(on) }
        @JavascriptInterface fun save(json: String) { try { store.data = JSONObject(json) } catch (_: JSONException) { /* nichts speichern */ } }
        @JavascriptInterface fun url(id: String): String = store.url(id)
        @JavascriptInterface fun apply(id: String): String { store.current = id; return if (active()) "ok" else picker() }
        @JavascriptInterface fun picker(): String = this@MainActivity.picker()
        /** Legt das gerade sichtbare Bild als Standbild unter den Live-Hintergrund; danach muss ascii live neu bestätigt werden */
        @JavascriptInterface fun under() = runOnUiThread { Under.take(this@MainActivity) { ok -> js("App.under($ok)"); if (ok) this@MainActivity.picker() } }
        @JavascriptInterface fun open(url: String) {
            if (!url.startsWith("https://github.com/samet04/") && !url.startsWith("https://samet04.github.io/")) return
            try { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } catch (_: ActivityNotFoundException) { /* kein Browser */ }
        }
        /** Vollbild-Vorschau bleibt im Hochformat, damit sie dem Startbildschirm entspricht */
        @JavascriptInterface fun portrait(on: Boolean) = runOnUiThread { requestedOrientation = if (on) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
    }

    private companion object { val CODE = Regex("[01][\\w-]{8,20000}") }
}
