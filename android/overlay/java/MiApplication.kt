package __PKG__

import android.app.Application

/**
 * Starts the monitoring foreground service when the app process launches
 * (the app is in the foreground at that point, which is allowed on Android 12+).
 */
class MiApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        MqWidgetProvider.startMonitor(this)
    }
}
