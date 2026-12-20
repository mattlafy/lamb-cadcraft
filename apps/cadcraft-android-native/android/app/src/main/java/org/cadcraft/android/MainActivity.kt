package org.cadcraft.android

import com.google.androidgamesdk.GameActivity

/**
 * The window the Rust app draws in. GameActivity loads the library the manifest names
 * (`android.app.lib_name`) and calls its `android_main` (src/lib.rs) on a thread of its own.
 */
class MainActivity : GameActivity()
