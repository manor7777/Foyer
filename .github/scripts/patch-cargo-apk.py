#!/usr/bin/env python3
"""Teach cargo-apk's manifest writer `supports_picture_in_picture`, `allow_backup` and `service`.

cargo-apk 0.10 cannot emit android:supportsPictureInPicture, which Android requires before an
activity may enter picture-in-picture. Usage: patch-cargo-apk.py <ndk-build source dir> <cargo-apk source dir>
"""
import sys, pathlib

ndk, apk = map(pathlib.Path, sys.argv[1:3])
m = ndk / "src" / "manifest.rs"
s = m.read_text()
field = '''    #[serde(rename(serialize = "android:alwaysRetainTaskState"))]
    pub always_retain_task_state: Option<bool>,
'''
assert field in s, "ndk-build manifest layout changed"
s = s.replace(field, field + '''    #[serde(rename(serialize = "android:supportsPictureInPicture"))]
    pub supports_picture_in_picture: Option<bool>,
''', 1)
dflt = "            always_retain_task_state: None,\n"
assert dflt in s, "ndk-build Activity::default changed"
s = s.replace(dflt, dflt + "            supports_picture_in_picture: None,\n", 1)
# And `allow_backup` on the application, so the saved sign-in token stays out of Android's cloud backups.
cleartext = '''    #[serde(rename(serialize = "android:usesCleartextTraffic"))]
    pub uses_cleartext_traffic: Option<bool>,
'''
assert cleartext in s, "ndk-build Application changed"
s = s.replace(cleartext, cleartext + '''    #[serde(rename(serialize = "android:allowBackup"))]
    pub allow_backup: Option<bool>,
''', 1)
m.write_text(s)

# And services, for the job that checks for notifications while Foyer is closed.
service_field = '''    #[serde(default)]
    pub activity: Activity,
}
'''
assert service_field in s, "ndk-build Application end changed"
s = s.replace(service_field, '''    #[serde(default)]
    pub activity: Activity,
    #[serde(default)]
    pub service: Vec<Service>,
}

/// Android service element.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Service {
    #[serde(rename(serialize = "android:name"))]
    pub name: String,
    #[serde(rename(serialize = "android:permission"))]
    pub permission: Option<String>,
    #[serde(rename(serialize = "android:exported"))]
    pub exported: Option<bool>,
}
''', 1)
m.write_text(s)

# Ship the helper classes as a normal classes.dex inside the APK (FOYER_CLASSES_DEX points at it), so
# Android loads them like any app's code. Loading a dex blob at runtime is a Play Protect red flag.
a = ndk / "src" / "apk.rs"
s = a.read_text()
anchor = "        for lib_path_unix in self.pending_libs {\n"
assert anchor in s, "ndk-build apk.rs layout changed"
s = s.replace(anchor, '''        if let Ok(dex) = std::env::var("FOYER_CLASSES_DEX") {
            std::fs::copy(dex, self.config.build_dir.join("classes.dex"))?;
            aapt.arg("classes.dex");
        }
''' + anchor, 1)
a.write_text(s)

t = apk / "Cargo.toml"
t.write_text(t.read_text() + f'\n[patch.crates-io]\nndk-build = {{ path = "{ndk.resolve()}" }}\n')
print("patched", m)
