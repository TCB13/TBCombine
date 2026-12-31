//! The interface language: the first of the system's preferred languages that
//! TBCombine has, otherwise English. The texts are written in English in the
//! code (`t!("Save / Export")`) and translated in `locales/<language>.yml`.

/// Translations besides English, named as their files in `locales/`. Other
/// regions of these languages use them too (Brazil gets `pt-PT`).
pub const TRANSLATIONS: [&str; 6] = ["de", "el", "es-ES", "fr", "it", "pt-PT"];

/// Every language, English included, each named in itself, as the settings
/// list them.
pub const LANGUAGES: [(&str, &str); 7] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("es-ES", "Español"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("pt-PT", "Português"),
    ("el", "Ελληνικά"),
];

/// The language to use for a list of preferred locales, most preferred first,
/// as the system gives them ("pt-PT", "de_DE.UTF-8", "en-US"...).
pub fn choose<S: AsRef<str>>(preferred: impl IntoIterator<Item = S>) -> &'static str {
    for locale in preferred {
        let language = locale.as_ref().split(['-', '_', '.', '@']).next().unwrap_or_default().to_ascii_lowercase();
        if language == "en" {
            return "en";
        }
        if let Some(found) = TRANSLATIONS.iter().find(|t| t.split('-').next() == Some(language.as_str())) {
            return found;
        }
    }
    "en"
}

/// The system's language, if TBCombine has it, otherwise English.
pub fn system() -> &'static str {
    choose(sys_locale::get_locales())
}

/// Uses the system's language. The program calls this at start, before the
/// saved settings; tests keep English.
pub fn use_system_language() {
    set(system());
}

/// The code in `LANGUAGES` that is `code`, as read from the settings file.
pub fn find(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().map(|(known, _)| *known).find(|known| *known == code)
}

/// Changes the language of every text shown from now on.
pub fn set(language: &str) {
    rust_i18n::set_locale(language);
}

/// The language in use, as named in `LANGUAGES`.
pub fn current() -> &'static str {
    let locale = rust_i18n::locale();
    LANGUAGES.iter().map(|(code, _)| *code).find(|code| *code == &*locale).unwrap_or("en")
}

/// The languages whose files were built into the program.
pub fn built_in() -> Vec<String> {
    rust_i18n::available_locales!().into_iter().map(|l| l.into_owned()).collect()
}
