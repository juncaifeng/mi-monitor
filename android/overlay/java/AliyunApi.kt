package __PKG__

import android.util.Base64
import org.json.JSONObject
import java.io.BufferedReader
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.UUID
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

private data class CmsState(val ts: Long, val severity: String, val active: Boolean)

/**
 * Minimal Aliyun client for the Android widget: ARMS active alerts,
 * CMS active alarms and the ARMS Prometheus MQ backlog.
 * Mirrors the Rust implementation in src-tauri/src/aliyun.rs.
 */
class AliyunApi(private val ak: String, private val sk: String) {

    private fun pct(value: String): String =
        URLEncoder.encode(value, "UTF-8")
            .replace("+", "%20")
            .replace("*", "%2A")
            .replace("%7E", "~")

    private fun hmacSha1(key: String, data: String): String {
        val mac = Mac.getInstance("HmacSHA1")
        mac.init(SecretKeySpec(key.toByteArray(Charsets.UTF_8), "HmacSHA1"))
        return Base64.encodeToString(mac.doFinal(data.toByteArray(Charsets.UTF_8)), Base64.NO_WRAP)
    }

    private fun utcNow(): String {
        val fmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
        fmt.timeZone = TimeZone.getTimeZone("UTC")
        return fmt.format(Date())
    }

    private fun cstFormat(millis: Long): String {
        val fmt = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US)
        fmt.timeZone = TimeZone.getTimeZone("GMT+8")
        return fmt.format(Date(millis))
    }

    private fun rpc(
        host: String,
        action: String,
        version: String,
        extra: Map<String, String>,
    ): JSONObject {
        val params = sortedMapOf(
            "AccessKeyId" to ak,
            "Action" to action,
            "Format" to "JSON",
            "SignatureMethod" to "HMAC-SHA1",
            "SignatureNonce" to UUID.randomUUID().toString().replace("-", ""),
            "SignatureVersion" to "1.0",
            "Timestamp" to utcNow(),
            "Version" to version,
        )
        params.putAll(extra)
        val query = params.entries.joinToString("&") { "${pct(it.key)}=${pct(it.value)}" }
        val signature = hmacSha1(sk + "&", "GET&%2F&" + pct(query))
        return JSONObject(httpGet("https://$host/?$query&Signature=${pct(signature)}", null))
    }

    private fun httpGet(url: String, bearer: String?): String {
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.requestMethod = "GET"
        conn.connectTimeout = 15000
        conn.readTimeout = 20000
        if (bearer != null) conn.setRequestProperty("Authorization", "Bearer $bearer")
        try {
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val body = stream?.bufferedReader()?.use(BufferedReader::readText) ?: ""
            if (code !in 200..299) throw IllegalStateException("HTTP $code: ${body.take(160)}")
            return body
        } finally {
            conn.disconnect()
        }
    }

    private fun armsActive(region: String): Triple<Int, Int, Int> {
        val now = System.currentTimeMillis()
        val body = rpc(
            "arms.$region.aliyuncs.com",
            "ListAlertEvents",
            "2019-08-08",
            mapOf(
                "Page" to "1",
                "Size" to "100",
                "StartTime" to cstFormat(now - 24 * 3600_000L),
                "EndTime" to cstFormat(now),
            ),
        )
        val events = body.optJSONObject("PageBean")?.optJSONArray("Events")
            ?: return Triple(0, 0, 0)
        val seen = HashSet<String>()
        var p1 = 0
        var p2 = 0
        var p3 = 0
        for (i in 0 until events.length()) {
            val e = events.optJSONObject(i) ?: continue
            if (e.optString("Status") != "Active") continue
            val name = e.optString("AlertName")
            val severity = when (e.optString("Severity")) {
                "critical" -> "P1"
                "error" -> "P2"
                "warning" -> "P3"
                "page" -> "P4"
                else -> "info"
            }
            if (!seen.add("$name|$severity")) continue
            when (severity) {
                "P1" -> p1++
                "P2" -> p2++
                "P3", "P4" -> p3++
            }
        }
        return Triple(p1, p2, p3)
    }

    private fun cmsActive(region: String): Triple<Int, Int, Int> {
        val now = System.currentTimeMillis()
        val body = rpc(
            "metrics.$region.aliyuncs.com",
            "DescribeAlertLogList",
            "2019-01-01",
            mapOf(
                "PageNumber" to "1",
                "PageSize" to "100",
                "StartTime" to (now - 24 * 3600_000L).toString(),
                "EndTime" to now.toString(),
            ),
        )
        val logs = body.optJSONArray("AlertLogList") ?: return Triple(0, 0, 0)
        val latest = HashMap<String, CmsState>()
        for (i in 0 until logs.length()) {
            val l = logs.optJSONObject(i) ?: continue
            val key = listOf(
                l.optString("RuleName"),
                l.optString("InstanceId"),
                l.optString("MetricName"),
            ).joinToString("|")
            val level = l.optString("Level")
            val change = l.optString("LevelChange")
            val millis = when (val raw = l.opt("AlertTime")) {
                is Number -> raw.toLong()
                is String -> raw.toLongOrNull() ?: 0L
                else -> 0L
            }
            val severity = when (level) {
                "P1" -> "P1"
                "P2" -> "P2"
                "P3" -> "P3"
                "P4" -> "P4"
                else -> "info"
            }
            val state = CmsState(millis / 1000, severity, !(level == "OK" || change.endsWith("->OK")))
            val prev = latest[key]
            if (prev == null || state.ts >= prev.ts) latest[key] = state
        }
        var p1 = 0
        var p2 = 0
        var p3 = 0
        for (state in latest.values) {
            if (!state.active) continue
            when (state.severity) {
                "P1" -> p1++
                "P2" -> p2++
                "P3", "P4" -> p3++
            }
        }
        return Triple(p1, p2, p3)
    }

    private fun mqBacklog(cfg: MonitorConfig): Int {
        val token = rpc(
            "arms.${cfg.promRegion}.aliyuncs.com",
            "GetPrometheusApiToken",
            "2019-08-08",
            mapOf("RegionId" to cfg.promRegion),
        ).optString("Token")
        if (token.isEmpty()) return 0
        val base = "http://${cfg.promRegion}.arms.aliyuncs.com:9090/api/v1/prometheus/" +
            "${cfg.promInstanceId}/${cfg.promUid}/${cfg.promProduct}/${cfg.promRegion}/api/v1/query"
        val body = JSONObject(httpGet("$base?query=${pct(cfg.promQuery)}", token))
        val value = body.optJSONObject("data")
            ?.optJSONArray("result")
            ?.optJSONObject(0)
            ?.optJSONArray("value")
            ?.optString(1)
        return value?.toDoubleOrNull()?.toInt() ?: 0
    }

    fun fetch(cfg: MonitorConfig): WidgetData {
        var p1 = 0
        var p2 = 0
        var p3 = 0
        var mq = 0
        var error: String? = null

        if (cfg.ak.isEmpty() || cfg.sk.isEmpty()) {
            return WidgetData(updated = nowLabel(), error = "未配置 AK/SK")
        }

        try {
            if (cfg.enableArms) {
                val (a, b, c) = armsActive(cfg.region)
                p1 += a; p2 += b; p3 += c
            }
        } catch (e: Exception) {
            error = "ARMS: ${e.message}"
        }
        try {
            if (cfg.enableCms) {
                val (a, b, c) = cmsActive(cfg.region)
                p1 += a; p2 += b; p3 += c
            }
        } catch (e: Exception) {
            error = listOfNotNull(error, "CMS: ${e.message}").joinToString("；")
        }
        try {
            if (cfg.enableProm && cfg.promInstanceId.isNotEmpty() && cfg.promUid.isNotEmpty()) {
                mq = mqBacklog(cfg)
            }
        } catch (e: Exception) {
            error = listOfNotNull(error, "MQ: ${e.message}").joinToString("；")
        }

        return WidgetData(p1, p2, p3, mq, nowLabel(), error)
    }

    private fun nowLabel(): String =
        SimpleDateFormat("HH:mm", Locale.US).format(Date())
}
