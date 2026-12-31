package app.velvettasks.android

import android.content.Context

/**
 * The completions tapped in a widget that Dart has not dealt with yet, each with
 * when. Their rows show as done, then go ([gone]), and tapping one again does
 * nothing. A key is the task and its occurrence (`home_widgets.dart`).
 */
object WidgetTaps {
    /** How long a tapped row shows as done before it goes: the app's `Motion.hold`. */
    const val HOLD_MS = 500L

    /**
     * Dart takes seconds. A completion kept for longer shows its row again, as
     * done, when the widget is next drawn.
     */
    private const val KEPT_MS = 60_000L

    private fun prefs(context: Context) =
        context.getSharedPreferences("widget_taps", Context.MODE_PRIVATE)

    fun pending(context: Context): Set<String> = prefs(context).all.keys.toSet()

    /** The [pending] ones whose rows are gone from the widgets. */
    fun gone(context: Context): Set<String> {
        val now = System.currentTimeMillis()
        // An older version stored `true`.
        return prefs(context).all.filterValues { it is Long && now - it in HOLD_MS..KEPT_MS }.keys
    }

    /** Records [key]; false when it already was. Written before it returns. */
    fun add(context: Context, key: String): Boolean {
        val p = prefs(context)
        if (p.contains(key)) return false
        return p.edit().putLong(key, System.currentTimeMillis()).commit()
    }

    fun done(context: Context, key: String) {
        prefs(context).edit().remove(key).commit()
    }
}
