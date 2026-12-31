#!/usr/bin/env python3
"""Apply the native Android widget/service overlay to Tauri's generated project.

Run after `npx tauri android init --ci` and before `npx tauri android build`.
The generated project (src-tauri/gen/android) is not committed, so all native
customizations live in android/overlay and are applied deterministically here.
"""
import json
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OVERLAY = ROOT / "android" / "overlay"
GEN_MAIN = ROOT / "src-tauri" / "gen" / "android" / "app" / "src" / "main"
MANIFEST = GEN_MAIN / "AndroidManifest.xml"

PERMISSIONS = [
    "android.permission.INTERNET",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_SPECIAL_USE",
    "android.permission.POST_NOTIFICATIONS",
    "android.permission.CAMERA",
]

COMPONENTS = """
        <!-- mi-monitor: foreground polling service + home-screen widget -->
        <service
            android:name=".MonitorService"
            android:exported="false"
            android:foregroundServiceType="specialUse">
            <property
                android:name="android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE"
                android:value="continuous infrastructure alert monitoring" />
        </service>
        <receiver
            android:name=".MqWidgetProvider"
            android:exported="true"
            android:label="mi-monitor">
            <intent-filter>
                <action android:name="android.appwidget.action.APPWIDGET_UPDATE" />
            </intent-filter>
            <meta-data
                android:name="android.appwidget.provider"
                android:resource="@xml/mq_widget_info" />
        </receiver>
"""


def main() -> int:
    if not GEN_MAIN.exists():
        print(f"ERROR: {GEN_MAIN} not found; run `npx tauri android init --ci` first.", file=sys.stderr)
        return 1

    conf = json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
    identifier = conf["identifier"]
    if "-" in identifier:
        print(f"ERROR: identifier '{identifier}' contains '-' (invalid Android package).", file=sys.stderr)
        return 1
    pkg_dir = GEN_MAIN / "java" / Path(*identifier.split("."))
    pkg_dir.mkdir(parents=True, exist_ok=True)

    # 1) Kotlin sources (package placeholder -> identifier)
    for src in sorted((OVERLAY / "java").glob("*.kt")):
        text = src.read_text(encoding="utf-8").replace("__PKG__", identifier)
        (pkg_dir / src.name).write_text(text, encoding="utf-8")
        print(f"  kotlin  {src.name}")

    # 2) resources
    for src in sorted((OVERLAY / "res").rglob("*")):
        if src.is_file():
            rel = src.relative_to(OVERLAY / "res")
            dst = GEN_MAIN / "res" / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dst)
            print(f"  res     {rel.as_posix()}")

    # 3) manifest
    manifest = MANIFEST.read_text(encoding="utf-8")
    changed = False

    for perm in PERMISSIONS:
        if perm not in manifest:
            manifest = manifest.replace(
                "<application",
                f'    <uses-permission android:name="{perm}" />\n    <application',
                1,
            )
            changed = True

    if "android.hardware.camera" not in manifest:
        manifest = manifest.replace(
            "<application",
            '    <uses-feature android:name="android.hardware.camera" android:required="false" />\n    <application',
            1,
        )
        changed = True

    if "networkSecurityConfig" not in manifest:
        manifest = manifest.replace(
            "<application",
            '<application\n        android:networkSecurityConfig="@xml/network_security_config"',
            1,
        )
        changed = True

    if 'android:name=".MiApplication"' not in manifest:
        if "android:name=" in manifest.split("<application", 1)[1].split(">", 1)[0]:
            print("  WARN: <application> already has android:name; not overriding MiApplication.")
        else:
            manifest = manifest.replace(
                "<application",
                '<application\n        android:name=".MiApplication"',
                1,
            )
            changed = True

    if "MqWidgetProvider" not in manifest:
        manifest = manifest.replace("    </application>", COMPONENTS + "    </application>", 1)
        changed = True

    if changed:
        MANIFEST.write_text(manifest, encoding="utf-8")
        print("  manifest patched")
    else:
        print("  manifest already patched")

    print(f"Android overlay applied for {identifier}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
