//! CADCraft as a native Android app.
//!
//! Runs the same [`cadcraft_ui_egui::CadApp`] as the desktop and web apps through eframe and wgpu, in
//! the phone layout, on Android's GameActivity. `android/` is the Gradle project around it, and
//! `build-android.sh` builds both. The shell follows the one in storytold/cadcraft#2068 by tzhazuma.
//!
//! Only `android_main` and what it calls need Android. The rest of the crate builds and is tested on
//! any machine, and there the library holds nothing else.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[cfg(target_os = "android")]
mod app;
#[cfg(any(target_os = "android", test))]
mod bridge;
#[cfg(any(target_os = "android", test))]
mod clipboard;
#[cfg(any(target_os = "android", test))]
mod documents;
#[cfg(target_os = "android")]
mod jni_glue;

/// The interface language Android is set to, as CADCraft's language setting reads it: `en-CA` from
/// the configuration's language and country, or the language alone. Empty when Android names none.
#[cfg(any(target_os = "android", test))]
fn system_languages(language: Option<String>, country: Option<String>) -> Vec<String> {
    let given = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
    match (given(language), given(country)) {
        (Some(language), Some(country)) => vec![format!("{language}-{country}")],
        (Some(language), None) => vec![language],
        (None, _) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::system_languages;

    #[test]
    fn the_locale_is_a_language_tag() {
        let tag = |l: &str, c: &str| system_languages(Some(l.into()), Some(c.into()));
        assert_eq!(tag("zh", "CN"), ["zh-CN"]);
        assert_eq!(tag("fr", ""), ["fr"], "a language with no country");
        assert!(tag("", "CA").is_empty(), "a country alone says nothing about the language");
        assert!(system_languages(None, None).is_empty());
    }
}
