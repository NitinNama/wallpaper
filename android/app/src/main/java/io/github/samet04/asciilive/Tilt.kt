package io.github.samet04.asciilive

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.view.Display
import android.view.Surface
import kotlin.math.abs
import kotlin.math.exp

/**
 * Neigung des Handys für die räumliche Tiefe. Das Gyroskop meldet Drehungen; aufsummiert ergeben sie die Neigung,
 * die in ein paar Sekunden von selbst zur Mitte zurückläuft. So passt der Effekt im Sitzen wie im Liegen.
 * Geräte ohne Gyroskop nehmen die Schwerkraft. Werte etwa -1..1; der Sensor läuft nur, solange die Szene zu sehen ist.
 */
class Tilt(private val ctx: Context, private val moved: (Float, Float) -> Unit) : SensorEventListener {
    private val sensors = ctx.getSystemService(SensorManager::class.java)
    private val gyro = sensors?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    private val gravity = sensors?.getDefaultSensor(Sensor.TYPE_GRAVITY) ?: sensors?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
    private var on = false
    private var last = 0L
    private var sent = 0L
    private var ax = 0f
    private var ay = 0f
    private var bx = Float.NaN
    private var by = Float.NaN
    private var outX = 0f
    private var outY = 0f

    fun set(run: Boolean) {
        if (run == on) return
        on = run
        if (!run) { sensors?.unregisterListener(this); return }
        last = 0; bx = Float.NaN
        val s = gyro ?: gravity ?: return
        sensors?.registerListener(this, s, SensorManager.SENSOR_DELAY_GAME, Handler(Looper.getMainLooper()))
    }

    override fun onAccuracyChanged(s: Sensor?, a: Int) = Unit

    override fun onSensorChanged(e: SensorEvent) {
        val dt = if (last == 0L) 0f else ((e.timestamp - last) / 1e9f).coerceIn(0f, .1f)
        last = e.timestamp
        // Achsen des Geräts auf die Lage des Bildschirms drehen
        val (vx, vy) = when (rotation()) {
            Surface.ROTATION_90 -> -e.values[1] to e.values[0]
            Surface.ROTATION_180 -> -e.values[0] to -e.values[1]
            Surface.ROTATION_270 -> e.values[1] to -e.values[0]
            else -> e.values[0] to e.values[1]
        }
        val x: Float
        val y: Float
        if (e.sensor.type == Sensor.TYPE_GYROSCOPE) {
            val fade = exp(-dt / 4f)
            ax = ((ax + vx * dt) * fade).coerceIn(-LIMIT, LIMIT)
            ay = ((ay + vy * dt) * fade).coerceIn(-LIMIT, LIMIT)
            x = -ay / LIMIT; y = -ax / LIMIT
        } else {
            if (bx.isNaN()) { bx = vx; by = vy }
            val k = 1 - exp(-dt / 5f)
            bx += (vx - bx) * k; by += (vy - by) * k
            x = ((vx - bx) / 3.5f).coerceIn(-1f, 1f); y = (-(vy - by) / 3.5f).coerceIn(-1f, 1f)
        }
        val now = e.timestamp
        if (now - sent < 30_000_000L || abs(x - outX) + abs(y - outY) < .004f) return
        sent = now; outX = x; outY = y
        moved(x, y)
    }

    private fun rotation() = ctx.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)?.rotation ?: Surface.ROTATION_0

    private companion object { const val LIMIT = .45f } // rund 26 Grad bis zum Anschlag
}
