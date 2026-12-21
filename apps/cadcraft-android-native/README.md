# CADCraft for Android

The Android app: CADCraft's Rust app compiled for Android and drawn with eframe and wgpu on a
GameActivity. Application id `org.cadcraft.android`.

- `src/` — the `cadcraft-android` crate. `app.rs` is the Android entry point (`android_main`); `bridge.rs`,
  `documents.rs` and `clipboard.rs` are plain Rust with host tests; `jni_glue.rs` is the JNI half of the
  one-message-each-way bridge to Kotlin.
- `android/` — the Gradle project: `MainActivity` (insets, Back, the bridge), `CommandField` (the hidden text
  field the keyboard types into), `Documents` (Android's document dialogs and save-back), `Updater` (the
  in-app update from the published `latest.json`).
- `build-android.sh` — builds the library with cargo-ndk and a debug APK around it, and writes `version.json`
  beside the APK (`versionCode` = commits on the branch, `versionName` = `<count>-<short sha>`).

## Build environment

- Rust with the targets `aarch64-linux-android` and `x86_64-linux-android`, and `cargo-ndk`
- Android SDK (platform 36), NDK r28 (`28.2.13676358`), a JDK the Android Gradle plugin accepts
- `JAVA_HOME`, `ANDROID_HOME` and `ANDROID_NDK_HOME` set

```sh
apps/cadcraft-android-native/build-android.sh             # arm64 phones
apps/cadcraft-android-native/build-android.sh --emulator  # and x86_64, for an emulator
apps/cadcraft-android-native/build-android.sh --check     # clippy for arm64, no APK
(cd apps/cadcraft-android-native/android && ./gradlew testDebugUnitTest)  # the Kotlin unit tests
cargo test -p cadcraft-android                            # the Rust host tests
```

The APK is `android/app/build/outputs/apk/debug/app-debug.apk`. It is signed with the machine's default debug
key; published builds must come from the same key, or installed phones cannot take them as an update.
