package __PKG__

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log

class MqWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val data = WidgetUpdater.loadCache(context) ?: WidgetData()
        WidgetUpdater.updateAll(context, data)
        startMonitor(context)
    }

    override fun onEnabled(context: Context) {
        startMonitor(context)
    }

    override fun onDisabled(context: Context) {
        context.stopService(Intent(context, MonitorService::class.java))
    }

    companion object {
        private const val TAG = "MiWidget"

        fun startMonitor(context: Context) {
            val intent = Intent(context, MonitorService::class.java)
            try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    context.startForegroundService(intent)
                } else {
                    context.startService(intent)
                }
            } catch (e: Exception) {
                // Background FGS start may be blocked; the service is also
                // started when the app process comes to the foreground.
                Log.w(TAG, "startForegroundService failed: ${e.message}")
            }
        }
    }
}
