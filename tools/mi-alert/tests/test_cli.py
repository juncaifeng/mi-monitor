import unittest

from mi_alert.cli import _detail_window, _normalize_argv, _sls_query


class CliHelperTests(unittest.TestCase):
    def test_normalize_argv(self):
        self.assertEqual(_normalize_argv(["--start", "-30m", "--end", "now"]),
                         ["--start=-30m", "--end", "now"])
        self.assertEqual(_normalize_argv(["--start=-30m"]), ["--start=-30m"])

    def test_sls_query_default_excludes_inactive(self):
        self.assertEqual(_sls_query(None, None), 'not "alert.status": \'inactive\'')
        self.assertEqual(_sls_query("x", None),
                         'not "alert.status": \'inactive\' and "alert.alert_name": \'x\'')
        self.assertEqual(_sls_query(None, "firing"), '"alert.status": \'firing\'')

    def test_detail_window_arms(self):
        source, start, end, needle = _detail_window(
            "arms:db slow:2026-11-17 10:00:00:P2")
        self.assertEqual(source, "arms")
        self.assertEqual(needle, "db slow")
        self.assertLess(start, end)

    def test_detail_window_cms(self):
        source, _, _, _ = _detail_window(
            "cms:r|i|m:1794878280810:P2")
        self.assertEqual(source, "cms")

    def test_detail_window_sls(self):
        source, _, _, needle = _detail_window("sls:abc123")
        self.assertEqual(source, "sls")
        self.assertEqual(needle, "")


if __name__ == "__main__":
    unittest.main()
