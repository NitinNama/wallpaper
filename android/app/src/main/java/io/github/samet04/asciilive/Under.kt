package io.github.samet04.asciilive

import android.app.Activity
import android.app.WallpaperManager
import android.graphics.Bitmap
import android.os.Handler
import android.os.Looper
import android.view.PixelCopy
import kotlin.concurrent.thread

/**
 * Manche Startbildschirme (vor allem von Samsung) zeichnen in der App-Übersicht nicht den Live-Hintergrund, sondern das
 * Bild, das im System darunter liegt. Ohne eigenes Bild ist das das Standardbild des Herstellers. Hier wird stattdessen
 * ein Standbild der aktuellen Szene hinterlegt. setBitmap ersetzt den Live-Hintergrund, er muss danach neu gesetzt werden.
 */
object Under {
    fun take(activity: Activity, done: (Boolean) -> Unit) {
        val view = activity.window.decorView; val main = Handler(Looper.getMainLooper())
        if (view.width == 0 || view.height == 0) { done(false); return }
        val shot = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        try {
            PixelCopy.request(activity.window, shot, { result ->
                if (result != PixelCopy.SUCCESS) { done(false); return@request }
                thread {
                    val ok = try { WallpaperManager.getInstance(activity).setBitmap(shot, null, false, WallpaperManager.FLAG_SYSTEM) != 0 } catch (_: Exception) { false }
                    main.post { if (!activity.isDestroyed) done(ok) }
                }
            }, main)
        } catch (_: IllegalArgumentException) { done(false) }
    }
}
