//! LAMB (fork, T739): the two JNI calls between the app and `MainActivity`. The only code here besides
//! `android_main` that is unsafe; the messages themselves are `bridge`'s.

use std::sync::OnceLock;

use jni::objects::{JObject, JString, JValue};
use jni::{EnvUnowned, JavaVM, jni_sig, jni_str};

use crate::bridge;

/// The app's egui context, so that a message from Kotlin wakes the event loop.
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

/// Called once the app has its context.
pub fn set_context(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

/// `MainActivity.nativeEvent(json: String)`: queue one message for the app's next frame. Runs on
/// Android's UI thread.
#[allow(unsafe_code)]
// SAFETY: the JVM finds this by its mangled name, and calls it with the signature `external fun
// nativeEvent(json: String)` declares: an instance method taking one string and returning nothing.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_cadcraft_android_MainActivity_nativeEvent<'caller>(
    mut env: EnvUnowned<'caller>,
    _this: JObject<'caller>,
    json: JString<'caller>,
) {
    let outcome = env.with_env(|env| -> jni::errors::Result<()> {
        bridge::push(json.try_to_string(env)?);
        Ok(())
    });
    outcome.resolve::<jni::errors::LogErrorAndDefault>();
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// `MainActivity.hostCommand(json)`, which posts it to Android's UI thread. `activity` is
/// `AndroidApp::activity_as_ptr()`. A failure is logged.
#[allow(unsafe_code)]
pub fn host_command(activity: *mut std::ffi::c_void, json: &str) {
    let ctx = ndk_context::android_context();
    // SAFETY: android-activity sets `ndk_context` up before `android_main` runs, and the VM it names
    // lives as long as the process; `from_raw` only wraps the pointer.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    let result = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        // SAFETY: `activity_as_ptr()` is a global reference to the running activity, valid while
        // `android_main` runs; `from_raw` borrows it for this JNI frame and never deletes it.
        let activity = unsafe { JObject::from_raw(env, activity.cast()) };
        let json = env.new_string(json)?;
        env.call_method(&activity, jni_str!("hostCommand"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&json)])?;
        Ok(())
    });
    if let Err(error) = result {
        log::error!("CommandField: hostCommand failed: {error:?}");
    }
}
