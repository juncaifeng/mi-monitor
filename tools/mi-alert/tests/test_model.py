import json
import unittest
from datetime import datetime, timezone

from mi_alert.model import (
    parse_arms_event, parse_cms_log, parse_sls_row, parse_time, sls_severity,
    to_cst_str, to_ms, to_s,
)


class TimeTests(unittest.TestCase):
    def test_relative(self):
        now = datetime(2026, 11, 17, 12, 0, tzinfo=timezone.utc)
        self.assertEqual(parse_time("-30m", now), datetime(2026, 11, 17, 11, 30, tzinfo=timezone.utc))
        self.assertEqual(parse_time("-24h", now), datetime(2026, 11, 16, 12, 0, tzinfo=timezone.utc))
        self.assertEqual(parse_time("-7d", now), datetime(2026, 11, 10, 12, 0, tzinfo=timezone.utc))

    def test_naive_is_cst(self):
        dt = parse_time("2026-11-17 10:00:00")
        self.assertEqual(to_cst_str(dt), "2026-11-17 10:00:00")

    def test_round_trip(self):
        dt = parse_time("2026-11-17T10:00:00+08:00")
        self.assertEqual(to_cst_str(dt), "2026-11-17 10:00:00")
        self.assertEqual(to_ms(dt) // 1000, to_s(dt))


class ParserTests(unittest.TestCase):
    def test_arms(self):
        event = {
            "AlertName": "db slow", "Severity": "error", "Status": "Active",
            "StartTime": "2026-11-17 10:00:00", "EndTime": "2026-11-17 10:10:00",
            "IntegrationName": "ARMS-DEFAULT", "Description": "desc",
        }
        alert = parse_arms_event(event)
        self.assertEqual(alert.id, "arms:db slow:2026-11-17 10:00:00:P2")
        self.assertEqual(alert.severity, "P2")
        self.assertEqual(alert.status, "active")
        self.assertGreater(alert.ts, 0)

    def test_cms_numeric_and_string_time(self):
        base = {"RuleName": "r", "InstanceId": "i", "MetricName": "m",
                "Level": "P2", "LevelChange": "P2->P2"}
        a = parse_cms_log({**base, "AlertTime": 1794878280810})
        b = parse_cms_log({**base, "AlertTime": "1794878280810"})
        self.assertEqual(a.ts, b.ts)
        self.assertEqual(a.status, "active")
        resolved = parse_cms_log({**base, "Level": "OK", "LevelChange": "P2->OK",
                                  "AlertTime": "1794878280810"})
        self.assertEqual(resolved.status, "resolved")
        self.assertEqual(resolved.severity, "info")

    def test_sls(self):
        alert = {
            "alert_name": "mq backlog", "alert_instance_id": "abc",
            "status": "firing", "severity": 6, "fire_time": 1794892500,
            "project": "k8s-log-x", "region": "cn-shanghai", "store": "app-file",
        }
        parsed = parse_sls_row({"alert": json.dumps(alert), "__time__": "1794892501"})
        self.assertEqual(parsed.id, "sls:abc")
        self.assertEqual(parsed.severity, "P3")
        self.assertEqual(parsed.status, "firing")
        self.assertEqual(parsed.instance, "k8s-log-x")
        self.assertEqual(parsed.ts, 1794892500)

    def test_sls_severity(self):
        self.assertEqual(sls_severity(2), "P1")
        self.assertEqual(sls_severity(5), "P2")
        self.assertEqual(sls_severity(7), "P3")
        self.assertEqual(sls_severity(9), "P4")
        self.assertEqual(sls_severity(0), "info")


if __name__ == "__main__":
    unittest.main()
