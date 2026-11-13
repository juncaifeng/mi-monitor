package __PKG__

import android.content.Context
import android.os.Build
import org.json.JSONObject
import java.io.File

data class MonitorConfig(
    val ak: String,
    val sk: String,
    val region: String,
    val enableArms: Boolean,
    val enableCms: Boolean,
    val enableProm: Boolean,
    val promRegion: String,
    val promInstanceId: String,
    val promUid: String,
    val promProduct: String,
    val promQuery: String,
    val intervalSecs: Long,
    val mqThreshold: Int,
    val p1Threshold: Int,
)

/**
 * Reads the settings.json written by the Tauri app (serde snake_case schema).
 * Tauri's app config dir maps to the app files dir on Android; check the
 * common variants to stay robust across Tauri versions.
 */
object ConfigReader {
    fun read(context: Context): MonitorConfig? {
        // Tauri's app_config_dir on Android resolves to activity.dataDir
        // (e.g. /data/user/0/<package>/settings.json), not filesDir.
        val dataDir = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            context.dataDir
        } else {
            File(context.applicationInfo.dataDir)
        }
        val candidates = listOf(
            File(dataDir, "settings.json"),
            File(context.filesDir, "settings.json"),
            File(File(context.filesDir, "files"), "settings.json"),
            File(context.getExternalFilesDir(null), "settings.json"),
        )
        val file = candidates.firstOrNull { it.exists() } ?: return null
        return try {
            val o = JSONObject(file.readText())
            var mq = 100
            var p1 = 1
            val thresholds = o.optJSONArray("thresholds")
            if (thresholds != null) {
                for (i in 0 until thresholds.length()) {
                    val r = thresholds.getJSONObject(i)
                    when (r.optString("metric")) {
                        "mq_backlog" -> mq = r.optInt("value", 100)
                        "active_p1" -> p1 = r.optInt("value", 1)
                    }
                }
            }
            MonitorConfig(
                ak = o.optString("ak"),
                sk = o.optString("sk"),
                region = o.optString("region", "cn-hangzhou"),
                enableArms = o.optBoolean("enable_arms", true),
                enableCms = o.optBoolean("enable_cms", true),
                enableProm = o.optBoolean("enable_prom", true),
                promRegion = o.optString("prom_region", "cn-shanghai"),
                promInstanceId = o.optString("prom_instance_id", ""),
                promUid = o.optString("prom_uid", ""),
                promProduct = o.optString("prom_product", "cloud-product-amqp"),
                promQuery = o.optString("prom_query", "sum(rabbitmq_queue_messages_ready)"),
                intervalSecs = o.optLong("interval_secs", 60).coerceIn(15L, 3600L),
                mqThreshold = mq,
                p1Threshold = p1,
            )
        } catch (_: Exception) {
            null
        }
    }
}
