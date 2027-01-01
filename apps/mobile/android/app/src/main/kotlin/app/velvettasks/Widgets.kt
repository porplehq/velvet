package app.velvettasks

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.view.View
import android.widget.RemoteViews
import android.widget.RemoteViewsService
import app.velvettasks.android.WidgetTaps
import java.time.Instant
import java.time.LocalDate
import java.time.YearMonth

/** The list each placed List widget shows. */
object WidgetPrefs {
    const val DEFAULT = "my"

    private fun prefs(context: Context) =
        context.getSharedPreferences("widgets", Context.MODE_PRIVATE)

    fun list(context: Context, widget: Int): String =
        prefs(context).getString("list_$widget", DEFAULT) ?: DEFAULT

    fun setList(context: Context, widget: Int, list: String) =
        prefs(context).edit().putString("list_$widget", list).apply()

    fun forget(context: Context, widgets: IntArray) {
        val e = prefs(context).edit()
        widgets.forEach { e.remove("list_$it") }
        e.apply()
    }
}

/** The links a widget's tap targets carry to [WidgetTapActivity]. */
object WidgetLinks {
    private fun link(host: String, vararg query: Pair<String, String?>): Uri {
        val b = Uri.Builder().scheme("velvet").authority(host)
        for ((k, v) in query) if (v != null) b.appendQueryParameter(k, v)
        return b.build()
    }

    fun complete(key: String) = link("complete", "key" to key)
    fun task(id: String) = link("task", "id" to id)
    fun add(list: String? = null, day: LocalDate? = null) =
        link("add", "list" to list, "day" to day?.toString())
    fun choose(widget: Int) = link("choose", "widget" to widget.toString())
    fun app() = link("app")

    fun intent(context: Context): Intent = Intent(context, WidgetTapActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
}

/** A widget that is one scrolling list, its header included. */
abstract class RowsWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val data = WidgetData.exists(context)
        for (id in ids) {
            val v = RemoteViews(context.packageName, R.layout.widget_rows)
            v.setRemoteAdapter(
                R.id.rows,
                Intent(context, WidgetRowsService::class.java)
                    .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
                    // Extras don't tell two adapters apart; the link does. A launcher can miss
                    // notifyAppWidgetViewDataChanged, and would keep saying "Open Velvet" after the
                    // first sign-in: a new link has it load the rows again.
                    .setData(Uri.parse("velvet://rows/${javaClass.simpleName}/$id?data=$data")),
            )
            v.setEmptyView(R.id.rows, R.id.empty)
            // A row fills in its link, so this one has to be mutable.
            v.setPendingIntentTemplate(
                R.id.rows,
                PendingIntent.getActivity(
                    context, id, WidgetLinks.intent(context),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
                ),
            )
            v.setOnClickPendingIntent(
                R.id.empty,
                PendingIntent.getActivity(
                    context, 0, WidgetLinks.intent(context).setData(WidgetLinks.app()),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                ),
            )
            manager.updateAppWidget(id, v)
        }
        manager.notifyAppWidgetViewDataChanged(ids, R.id.rows)
        ReplanReceiver.atNewDay(context)
    }
}

class ListWidget : RowsWidget() {
    override fun onDeleted(context: Context, ids: IntArray) = WidgetPrefs.forget(context, ids)
}

class AgendaWidget : RowsWidget()

/** One button that opens the add sheet. */
class NewTaskWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val v = RemoteViews(context.packageName, R.layout.widget_new_task)
        v.setOnClickPendingIntent(
            R.id.add,
            PendingIntent.getActivity(
                context, 0, WidgetLinks.intent(context).setData(WidgetLinks.add()),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            ),
        )
        manager.updateAppWidget(ids, v)
    }
}

class WidgetRowsService : RemoteViewsService() {
    override fun onGetViewFactory(intent: Intent): RemoteViewsFactory {
        val id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, 0)
        return if (intent.data?.pathSegments?.firstOrNull() == AgendaWidget::class.java.simpleName) {
            AgendaRows(applicationContext)
        } else {
            ListRows(applicationContext, id)
        }
    }
}

/** The rows as closures over the data read last, so no index can go stale. */
abstract class Rows(protected val context: Context) : RemoteViewsService.RemoteViewsFactory {
    private var items: List<() -> RemoteViews> = emptyList()
    protected var taps: Set<String> = emptySet()
    protected var gone: Set<String> = emptySet()
    protected var today: LocalDate = LocalDate.now()

    protected abstract fun build(data: WidgetData): List<() -> RemoteViews>

    override fun onDataSetChanged() {
        taps = WidgetTaps.pending(context)
        gone = WidgetTaps.gone(context)
        today = LocalDate.now()
        items = WidgetData.read(context)?.let { build(it) } ?: emptyList()
    }

    protected fun views(layout: Int) = RemoteViews(context.packageName, layout)

    protected fun RemoteViews.tap(view: Int, link: Uri) =
        setOnClickFillInIntent(view, Intent().setData(link))

    protected fun RemoteViews.show(view: Int, shown: Boolean) =
        setViewVisibility(view, if (shown) View.VISIBLE else View.GONE)

    protected fun note(text: String, link: Uri? = null) = {
        views(R.layout.widget_note).apply {
            setTextViewText(R.id.note, text)
            tap(R.id.note, link ?: WidgetLinks.app())
        }
    }

    /** The circle, title, priority, repeat icon, bell and tags, which both kinds of row have. */
    protected fun RemoteViews.task(r: WidgetData.Row) {
        val done = r.key in taps
        setContentDescription(R.id.circle, if (done) "Completed" else "Mark ${r.title} as completed")
        setTextViewText(R.id.title, r.title)
        show(R.id.repeat, r.repeat)
        show(R.id.nag, r.nag)
        priority(r.priority)
        show(R.id.tags, r.tags.isNotEmpty())
        if (r.tags.isNotEmpty()) {
            setTextViewText(R.id.tags, r.tags.joinToString(" ") { "#$it" })
            setContentDescription(R.id.tags, r.tags.joinToString { "Tag $it" })
        }
        val complete = WidgetLinks.complete(r.key)
        // See layout-v31/widget_tick.xml.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            setCompoundButtonChecked(R.id.circle, done)
            setOnCheckedChangeResponse(
                R.id.circle,
                RemoteViews.RemoteResponse.fromFillInIntent(Intent().setData(complete)),
            )
        } else {
            setImageViewResource(R.id.circle, if (done) R.drawable.widget_done else R.drawable.widget_circle)
            tap(R.id.circle, complete)
        }
        tap(R.id.row, WidgetLinks.task(r.id))
    }

    /**
     * One view for each word, as their colours follow the theme (see `when_late`). The flag
     * is read out for both: on a narrow widget the word can be squeezed out.
     */
    private fun RemoteViews.priority(p: String?) {
        val own = p != null && p !in setOf("H", "M", "L")
        show(R.id.flag, p != null)
        show(R.id.priority_high, p == "H")
        show(R.id.priority_medium, p == "M")
        show(R.id.priority_low, p == "L")
        show(R.id.priority_own, own)
        if (p == null) return
        val label = WidgetLabels.priority(p)
        setImageViewResource(
            R.id.flag,
            when (p) {
                "H" -> R.drawable.widget_flag_high
                "M" -> R.drawable.widget_flag_medium
                "L" -> R.drawable.widget_flag_low
                else -> R.drawable.widget_flag_own
            },
        )
        setContentDescription(R.id.flag, "Priority ${if (own) label else label.lowercase()}")
        if (own) setTextViewText(R.id.priority_own, label)
    }

    protected fun color(id: Int) = context.getColor(id)

    override fun getCount() = items.size
    override fun getViewAt(i: Int): RemoteViews =
        items.getOrNull(i)?.invoke() ?: views(R.layout.widget_note)
    override fun getLoadingView(): RemoteViews = views(R.layout.widget_note)
    // A list's: header, heading, row and note, and Android's own for loading.
    override fun getViewTypeCount() = 5
    override fun getItemId(i: Int) = i.toLong()
    override fun hasStableIds() = false
    override fun onCreate() {}
    override fun onDestroy() {}
}

class ListRows(context: Context, private val widget: Int) : Rows(context) {
    override fun build(data: WidgetData): List<() -> RemoteViews> {
        val id = WidgetPrefs.list(context, widget)
        val list = data.lists.find { it.id == id }
        // Renamed or deleted since it was chosen.
            ?: return listOf(header("Choose a list", null), note("This list is gone", WidgetLinks.choose(widget)))
        return buildList {
            add(header(list.name, id))
            var empty = true
            // A heading whose first row is gone goes above the next one.
            var head = false
            var parentGone = false
            list.rows.forEach { r ->
                head = head || r.head
                if (!r.sub) parentGone = r.key in gone
                // Completing a task completes its subtasks.
                if (r.key in gone || r.sub && parentGone) return@forEach
                empty = false
                if (head) add { heading(r.priority) }
                head = false
                add { row(r) }
            }
            if (empty) add(note("No tasks"))
            if (list.more) add(note("Open Velvet to see the rest"))
        }
    }

    private fun header(name: String, list: String?) = {
        views(R.layout.widget_header).apply {
            setTextViewText(R.id.name, name)
            tap(R.id.choose, WidgetLinks.choose(widget))
            show(R.id.add, list != null)
            tap(R.id.add, WidgetLinks.add(list))
        }
    }

    private fun heading(p: String?) = views(R.layout.widget_heading).apply {
        setTextViewText(R.id.heading, WidgetLabels.priority(p))
    }

    private fun row(r: WidgetData.Row) = views(R.layout.widget_row).apply {
        task(r)
        show(R.id.indent, r.sub)
        show(R.id.star, r.star)
        val label = WidgetLabels.whenLabel(r, today)
        val due = r.due?.let { WidgetLabels.due(it, today) }
        val late = if (r.at != null) r.at < Instant.now() else r.day != null && r.day < today
        show(R.id.under, label != null || due != null || r.repeat || r.priority != null || r.tags.isNotEmpty())
        // A colour resource follows the theme by itself; a colour value would not.
        show(R.id.when_label, label != null && !late)
        show(R.id.when_late, label != null && late)
        setTextViewText(R.id.when_label, label)
        setTextViewText(R.id.when_late, label)
        val dueLate = r.due != null && r.due < today
        show(R.id.due_label, due != null && !dueLate)
        show(R.id.due_late, due != null && dueLate)
        setTextViewText(R.id.due_label, due)
        setTextViewText(R.id.due_late, due)
    }
}

class AgendaRows(context: Context) : Rows(context) {
    override fun build(data: WidgetData): List<() -> RemoteViews> {
        val rows = data.agenda.rows.filter { it.on != null && it.key !in gone }
        val past = rows.filter { it.on!! < today }
        val now = rows.filter { it.on == today }
        val later = rows.filter { it.on!! > today }
        return buildList {
            add { month(today, add = true) }
            past.forEachIndexed { i, r -> add { card(r, today, i == 0, past = true) } }
            if (now.isEmpty()) add { nothing() }
            now.forEachIndexed { i, r -> add { card(r, today, i == 0) } }
            var day = today
            for (r in later) {
                val on = r.on!!
                val first = on != day
                if (YearMonth.from(on) != YearMonth.from(day)) add { month(on, add = false) }
                day = on
                add { card(r, on, first) }
            }
            if (data.agenda.more) add(note("Open Velvet to see the rest"))
        }
    }

    private fun month(d: LocalDate, add: Boolean) = views(R.layout.widget_header).apply {
        setTextViewText(R.id.name, WidgetLabels.month(d, today))
        setTextViewCompoundDrawablesRelative(R.id.name, 0, 0, 0, 0)
        tap(R.id.choose, WidgetLinks.app())
        show(R.id.add, add)
        tap(R.id.add, WidgetLinks.add(day = today))
    }

    private fun RemoteViews.day(d: LocalDate, shown: Boolean, past: Boolean) {
        val isToday = d == today
        show(R.id.past, shown && past)
        show(R.id.weekday, shown && !past)
        show(R.id.number_today, shown && !past && isToday)
        show(R.id.number, shown && !past && !isToday)
        setTextViewText(R.id.weekday, WidgetLabels.weekday(d))
        setTextViewText(R.id.number, d.dayOfMonth.toString())
        setTextViewText(R.id.number_today, d.dayOfMonth.toString())
    }

    private fun card(r: WidgetData.Row, d: LocalDate, first: Boolean, past: Boolean = false) =
        views(R.layout.widget_card).apply {
            day(d, first, past)
            // The view may have been "Nothing today" before.
            show(R.id.gap, false)
            show(R.id.circle, true)
            show(R.id.under, true)
            task(r)
            val time = when {
                r.deadline -> if (past) WidgetLabels.due(r.on!!, today) else "Deadline"
                past -> WidgetLabels.whenLabel(r, today)
                else -> r.at?.let { WidgetLabels.time(it) }
            }
            show(R.id.time, time != null)
            setTextViewText(R.id.time, time)
            setTextViewText(R.id.list, if (time != null) " \u00b7 ${r.list}" else r.list)
        }

    private fun nothing() = views(R.layout.widget_card).apply {
        day(today, shown = true, past = false)
        show(R.id.circle, false)
        show(R.id.gap, true)
        setTextViewText(R.id.title, "Nothing today")
        show(R.id.under, false)
        tap(R.id.row, WidgetLinks.app())
    }
}
