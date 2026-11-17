import json
import os
import tempfile
import unittest
from pathlib import Path

from app import providers, settings


class ProviderTests(unittest.TestCase):
    def test_unique_ids(self):
        ids = [p["id"] for p in providers.PROVIDERS]
        self.assertEqual(len(ids), len(set(ids)))

    def test_required_fields(self):
        for provider in providers.PROVIDERS:
            self.assertIn(provider["type"], ("openai_compatible", "anthropic"))
            self.assertTrue(provider["name"])
            self.assertIn("models", provider)

    def test_unknown_provider(self):
        with self.assertRaises(ValueError):
            providers.get_provider("nope")


class SettingsTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        os.environ["MI_AGENT_CONFIG"] = str(Path(self.tmp.name) / "config.json")

    def tearDown(self):
        os.environ.pop("MI_AGENT_CONFIG", None)
        self.tmp.cleanup()

    def test_round_trip_and_masking(self):
        cfg = settings.Settings(provider="deepseek", model="deepseek-chat", api_key="sk-secret")
        settings.save(cfg)
        loaded = settings.load()
        self.assertEqual(loaded.provider, "deepseek")
        self.assertEqual(loaded.model, "deepseek-chat")
        public = settings.public(loaded)
        self.assertEqual(public["api_key"], "")
        self.assertTrue(public["api_key_set"])

    def test_defaults(self):
        cfg = settings.load()
        self.assertEqual(cfg.provider, "deepseek")


if __name__ == "__main__":
    unittest.main()
