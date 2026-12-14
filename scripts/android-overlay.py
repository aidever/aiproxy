"""Install custom VPN sources into the genuine Tauri Android host."""
from pathlib import Path
import shutil
import os
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
OVERLAY = ROOT / "src-tauri/android-vpn"
ANDROID = ROOT / "src-tauri/gen/android/app/src/main"
NS = "http://schemas.android.com/apk/res/android"
ET.register_namespace("android", NS)
ATTR = "{" + NS + "}"
SERVICE = "cn.jingproxy.vpn.JingVpnService"

for directory in ("java", "kotlin", "res"):
    # Android Gradle's default Kotlin source set includes src/main/java.
    output = "java" if directory == "kotlin" else directory
    shutil.copytree(OVERLAY / directory, ANDROID / output, dirs_exist_ok=True)

path = ANDROID / "AndroidManifest.xml"
tree = ET.parse(path)
root = tree.getroot()
for permission in ("INTERNET", "FOREGROUND_SERVICE", "FOREGROUND_SERVICE_SYSTEM_EXEMPTED"):
    name = f"android.permission.{permission}"
    if not any(item.get(ATTR + "name") == name for item in root.findall("uses-permission")):
        root.insert(0, ET.Element("uses-permission", {ATTR + "name": name}))

app = root.find("application")
if app is None:
    raise RuntimeError("Tauri Android manifest is missing the application")
app.set(ATTR + "allowBackup", "false")
for old in app.findall("service"):
    if old.get(ATTR + "name") == SERVICE:
        app.remove(old)
service = ET.SubElement(app, "service", {
    ATTR + "name": SERVICE,
    ATTR + "exported": "false",
    ATTR + "permission": "android.permission.BIND_VPN_SERVICE",
    ATTR + "foregroundServiceType": "systemExempted",
})
intent = ET.SubElement(service, "intent-filter")
ET.SubElement(intent, "action", {ATTR + "name": "android.net.VpnService"})
ET.SubElement(service, "meta-data", {
    ATTR + "name": "android.net.VpnService.SUPPORTS_ALWAYS_ON", ATTR + "value": "false",
})
ET.indent(tree, space="  ")
tree.write(path, encoding="utf-8", xml_declaration=True)

# Tauri registration and Go JNI resolve these names at runtime, not at Java compile time.
proguard = ANDROID.parents[1] / "proguard-rules.pro"
keep = "\n-keep class cn.jingproxy.vpn.** { *; }\n"
rules = proguard.read_text()
if keep not in rules:
    proguard.write_text(rules + keep)

# buildSrc is an independent Gradle build. Its normal repositories do not
# apply to the Kotlin DSL plugin classpath, which can resolve Kotlin jars
# directly at Maven Central rather than through the plugin portal.
build_src = ANDROID.parents[2] / "buildSrc"
settings = build_src / "settings.gradle.kts"
plugin_settings = """pluginManagement {
    repositories {
        gradlePluginPortal { content { includeGroupByRegex("org[.]gradle.*") } }
        mavenCentral()
    }
}
"""
# This runner may receive 429 for Central. Only use the official Google
# mirror if the workflow verified the pinned Kotlin POM independently.
if os.environ.get("JING_VERIFIED_MAVEN_MIRROR") == "google":
    mirror = 'maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2/") }'
    plugin_settings = plugin_settings.replace("mavenCentral()", mirror + "\n        mavenCentral()")
    for file in (build_src / "build.gradle.kts", ANDROID.parents[2] / "build.gradle.kts"):
        body = file.read_text()
        if mirror not in body:
            if "mavenCentral()" not in body:
                raise RuntimeError("Unexpected Tauri buildscript dependency repositories")
            file.write_text(body.replace("mavenCentral()", mirror + "; mavenCentral()"))

if not (build_src / "build.gradle.kts").is_file():
    raise RuntimeError("Tauri Android template is missing the buildSrc build")
if (build_src / "settings.gradle").exists() or (
    settings.exists() and settings.read_text() != plugin_settings
):
    raise RuntimeError("Unexpected Tauri buildSrc settings; check plugin repositories")
settings.write_text(plugin_settings)

# The pinned Tauri template can lead the public stable SDK repository.
# A CI build may explicitly choose a shipped compile/target pair instead.
import re

sdk_api = os.environ.get("JING_ANDROID_SDK_API")
if sdk_api:
    if sdk_api not in {"36", "37"}:
        raise RuntimeError("JING_ANDROID_SDK_API must be 36 or 37")
    gradle = ANDROID.parents[1] / "build.gradle.kts"
    source = gradle.read_text()
    for property_name in ("compileSdk", "targetSdk"):
        source, count = re.subn(rf"(\b{property_name} = )\d+", rf"\g<1>{sdk_api}", source)
        if count != 1:
            raise RuntimeError(f"Unexpected Tauri Android {property_name} declaration")
    gradle.write_text(source)
