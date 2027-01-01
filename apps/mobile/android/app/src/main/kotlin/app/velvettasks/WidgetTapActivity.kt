package app.velvettasks

import android.app.Activity
import android.appwidget.AppWidgetManager
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.work.ExistingWorkPolicy
import app.velvettasks.android.VelvetAndroidPlugin
import app.velvettasks.android.WidgetTaps

/**
 * Where every tap on a widget goes; it shows nothing itself. An activity and
 * not a receiver: the rows of a widget share one kind of target, some of them
 * open the app, and Android doesn't let a receiver do that.
 */
class WidgetTapActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        intent.data?.let { handle(it) }
        finish()
    }

    private fun handle(link: Uri) {
        when (link.host) {
            "complete" -> link.getQueryParameter("key")?.let { complete(it) }
            "choose" -> startActivity(
                Intent(this, WidgetListActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
                    .putExtra(
                        AppWidgetManager.EXTRA_APPWIDGET_ID,
                        link.getQueryParameter("widget")?.toIntOrNull()
                            ?: AppWidgetManager.INVALID_APPWIDGET_ID,
                    ),
            )
            else -> startActivity(
                Intent(this, MainActivity::class.java)
                    .setAction(MainActivity.ACTION_WIDGET)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    .setData(link),
            )
        }
    }

    /**
     * Recorded first, so the tap survives whatever happens to the process and
     * a second one is ignored; the work then completes the task in Dart. That
     * takes seconds on a phone, so the row goes without waiting for it.
     */
    private fun complete(key: String) {
        val app = applicationContext
        if (!WidgetTaps.add(app, key)) {
            // The launcher has just unticked the box; the task is still being completed.
            VelvetAndroidPlugin.refreshWidgets(app)
            return
        }
        VelvetAndroidPlugin.refreshWidgets(app)
        // A little late, so that the row's time is up for certain.
        Handler(Looper.getMainLooper())
            .postDelayed({ VelvetAndroidPlugin.refreshWidgets(app) }, WidgetTaps.HOLD_MS + 20)
        DartWork.enqueue(
            applicationContext, "velvet.tap", ExistingWorkPolicy.APPEND_OR_REPLACE,
            mapOf("payload" to key),
        )
    }
}
