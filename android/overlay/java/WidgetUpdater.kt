package __PKG__

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews

object WidgetUpdater {
    private const val PREFS = "mi_widget_cache"

    fun updateAll(context: Context, data: WidgetData) {
        saveCache(context, data)
        val mgr = AppWidgetManager.getInstance(context)
        val ids = mgr.getAppWidgetIds(ComponentName(context, MqWidgetProvider::class.java))
        if (ids == null || ids.isEmpty()) return
        val views = RemoteViews(context.packageName, R.layout.mq_widget)
        views.setTextViewText(R.id.w_p1, "P1 ${data.p1}")
        views.setTextViewText(R.id.w_p2, "P2 ${data.p2}")
        views.setTextViewText(R.id.w_p3, "P3+ ${data.p3}")
        views.setTextViewText(R.id.w_mq, "MQ ${data.mq}")
        views.setTextViewText(R.id.w_time, data.updated)
        views.setTextViewText(R.id.w_status, if (data.error != null) "!" else "")
        val intent = Intent().setClassName(context.packageName, "${context.packageName}.MainActivity")
        val pending = PendingIntent.getActivity(
            context,
            0,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        views.setOnClickPendingIntent(R.id.w_root, pending)
        for (id in ids) mgr.updateAppWidget(id, views)
    }

    fun saveCache(context: Context, data: WidgetData) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putInt("p1", data.p1)
            .putInt("p2", data.p2)
            .putInt("p3", data.p3)
            .putInt("mq", data.mq)
            .putString("updated", data.updated)
            .putString("error", data.error)
            .apply()
    }

    fun loadCache(context: Context): WidgetData? {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (!p.contains("updated")) return null
        return WidgetData(
            p.getInt("p1", 0),
            p.getInt("p2", 0),
            p.getInt("p3", 0),
            p.getInt("mq", 0),
            p.getString("updated", "--:--") ?: "--:--",
            p.getString("error", null),
        )
    }
}
