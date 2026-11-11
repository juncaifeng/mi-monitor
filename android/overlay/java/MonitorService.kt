package __PKG__

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import android.util.Log

/**
 * Foreground service that polls the Aliyun APIs every `interval_secs` and
 * pushes the result to the home-screen widget and the ongoing notification.
 */
class MonitorService : Service() {
    @Volatile private var running = false
    private var worker: Thread? = null

    override fun onCreate() {
        super.onCreate()
        createChannels()
        startForeground(FOREGROUND_ID, buildNotification(WidgetData(), null))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!running) {
            running = true
            worker = Thread {
                while (running) {
                    val cfg = ConfigReader.read(this)
                    val data = if (cfg == null) {
                        WidgetData(updated = "--:--", error = "未找到配置，请打开 App 并保存")
                    } else {
                        try {
                            AliyunApi(cfg.ak, cfg.sk).fetch(cfg)
                        } catch (e: Exception) {
                            WidgetData(updated = "--:--", error = e.message)
                        }
                    }
                    WidgetUpdater.updateAll(this, data)
                    try {
                        getSystemService(NotificationManager::class.java)
                            .notify(FOREGROUND_ID, buildNotification(data, cfg))
                    } catch (e: Exception) {
                        Log.w(TAG, "notify failed: ${e.message}")
                    }
                    maybeAlert(data, cfg)
                    val sleep = (cfg?.intervalSecs ?: 60L) * 1000L
                    try {
                        Thread.sleep(sleep)
                    } catch (_: InterruptedException) {
                    }
                }
            }.also { it.start() }
        }
        return START_STICKY
    }

    private fun maybeAlert(data: WidgetData, cfg: MonitorConfig?) {
        if (cfg == null) return
        val hitP1 = data.p1 >= cfg.p1Threshold
        val hitMq = data.mq >= cfg.mqThreshold
        if (!hitP1 && !hitMq) return
        val prefs = getSharedPreferences("mi_alert", Context.MODE_PRIVATE)
        val now = System.currentTimeMillis()
        if (now - prefs.getLong("last_alert", 0L) < ALERT_COOLDOWN_MS) return
        prefs.edit().putLong("last_alert", now).apply()
        try {
            getSystemService(NotificationManager::class.java)
                .notify(ALERT_ID, buildAlert(data))
        } catch (e: Exception) {
            Log.w(TAG, "alert failed: ${e.message}")
        }
    }

    private fun createChannels() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val nm = getSystemService(NotificationManager::class.java)
        val ongoing = NotificationChannel(
            CHANNEL_ONGOING,
            "监控状态",
            NotificationManager.IMPORTANCE_LOW,
        ).apply { description = "常驻状态通知" }
        nm.createNotificationChannel(ongoing)
        val alerts = NotificationChannel(
            CHANNEL_ALERT,
            "监控告警",
            NotificationManager.IMPORTANCE_HIGH,
        ).apply { description = "阈值触发通知" }
        nm.createNotificationChannel(alerts)
    }

    private fun buildNotification(data: WidgetData, cfg: MonitorConfig?): Notification {
        val text = "P1 ${data.p1} · P2 ${data.p2} · P3+ ${data.p3} · MQ ${data.mq}"
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ONGOING)
        } else {
            Notification.Builder(this)
        }
        return builder
            .setContentTitle("mi-monitor ${data.updated}")
            .setContentText(if (data.error != null) data.error else text)
            .setSmallIcon(android.R.drawable.stat_notify_sync)
            .setOngoing(true)
            .setContentIntent(openAppIntent())
            .build()
    }

    private fun buildAlert(data: WidgetData): Notification {
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ALERT)
        } else {
            Notification.Builder(this)
        }
        return builder
            .setContentTitle("mi-monitor 告警")
            .setContentText("P1 ${data.p1} · MQ 积压 ${data.mq}")
            .setSmallIcon(android.R.drawable.stat_notify_error)
            .setAutoCancel(true)
            .setContentIntent(openAppIntent())
            .build()
    }

    private fun openAppIntent(): PendingIntent {
        val intent = Intent().setClassName(packageName, "$packageName.MainActivity")
        return PendingIntent.getActivity(
            this,
            1,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    override fun onDestroy() {
        running = false
        worker?.interrupt()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val TAG = "MiMonitorService"
        private const val CHANNEL_ONGOING = "mi-monitor-ongoing"
        private const val CHANNEL_ALERT = "mi-monitor-alerts"
        private const val FOREGROUND_ID = 1001
        private const val ALERT_ID = 1002
        private const val ALERT_COOLDOWN_MS = 30 * 60 * 1000L
    }
}
