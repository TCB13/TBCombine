//! The translations in locales/ and the choice of language.
//! Its own test program: the language is global, and the other UI tests expect
//! English.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use eframe::egui::Rect;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use tbcombine::app::{App, WINDOW_SIZE};
use tbcombine::language::{self, LANGUAGES, TRANSLATIONS, choose};
use tbcombine::settings::{FILE_NAME, Locations};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

/// Every text passed to `t!` in the source. They must be plain string literals.
fn source_texts() -> BTreeSet<String> {
    let mut files = Vec::new();
    rust_files(&root().join("src"), &mut files);
    let mut texts = BTreeSet::new();
    for file in files {
        let code = std::fs::read_to_string(&file).unwrap();
        for (at, _) in code.match_indices("t!(") {
            // Not format!( or concat!(.
            if code[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = code[at + 3..].trim_start();
            let place = format!("{}, byte {at}", file.display());
            let rest = rest.strip_prefix('"').unwrap_or_else(|| panic!("t! needs a string literal: {place}"));
            let text = &rest[..rest.find('"').unwrap()];
            assert!(!text.contains('\\'), "no escapes in translated texts: {place}");
            texts.insert(text.to_owned());
        }
    }
    assert!(texts.len() > 50, "found only {} texts", texts.len());
    texts
}

/// A locale file: `"English": "Translation"` lines, comments and blank lines.
fn read_locale(language: &str) -> BTreeMap<String, String> {
    let path = root().join("locales").join(format!("{language}.yml"));
    let content = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut entries = BTreeMap::new();
    for (number, line) in content.lines().enumerate() {
        let place = format!("{language}.yml line {}", number + 1);
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let pair = line.strip_prefix('"').and_then(|l| l.strip_suffix('"'));
        let (key, value) = pair.and_then(|p| p.split_once("\": \"")).unwrap_or_else(|| panic!("not \"text\": \"text\": {place}"));
        assert!(!key.contains(['"', '\\']) && !value.contains(['"', '\\']), "no quotes or backslashes: {place}");
        assert!(!value.trim().is_empty(), "empty translation: {place}");
        assert!(entries.insert(key.to_owned(), value.to_owned()).is_none(), "twice: {place}");
    }
    entries
}

fn placeholders(text: &str) -> BTreeSet<&str> {
    text.match_indices("%{").map(|(at, _)| &text[at..at + text[at..].find('}').unwrap() + 1]).collect()
}

#[test]
fn every_text_is_translated_in_every_language() {
    let texts = source_texts();
    for language in TRANSLATIONS {
        let entries = read_locale(language);
        let keys: BTreeSet<_> = entries.keys().cloned().collect();
        let missing: Vec<_> = texts.difference(&keys).collect();
        let unused: Vec<_> = keys.difference(&texts).collect();
        assert!(missing.is_empty(), "{language} lacks {missing:#?}");
        assert!(unused.is_empty(), "{language} has texts the program doesn't use: {unused:#?}");
        for (english, translated) in &entries {
            assert_eq!(placeholders(english), placeholders(translated), "{language}: {english}");
        }
    }
}

#[test]
fn every_translation_is_built_into_the_program() {
    let mut expected: Vec<_> = TRANSLATIONS.map(String::from).to_vec();
    expected.sort();
    assert_eq!(language::built_in(), expected);
    let mut files: Vec<_> = std::fs::read_dir(root().join("locales"))
        .unwrap()
        .map(|e| e.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, expected, "one file per language in locales/");
}

#[test]
fn the_first_preferred_language_with_a_translation_is_used() {
    let cases: [(&[&str], &str); 14] = [
        (&["pt-PT"], "pt-PT"),
        (&["pt-BR"], "pt-PT"),
        (&["pt_PT.UTF-8"], "pt-PT"),
        (&["es-ES"], "es-ES"),
        (&["es-MX"], "es-ES"),
        (&["fr-CA"], "fr"),
        (&["it-IT"], "it"),
        (&["de_DE@euro"], "de"),
        (&["el-GR"], "el"),
        (&["FR-fr"], "fr"),
        (&["ja-JP", "de-CH", "fr-FR"], "de"),
        // English first wins, though a translation comes later.
        (&["en-GB", "de-DE"], "en"),
        (&["ja-JP", "C"], "en"),
        (&[], "en"),
    ];
    for (preferred, expected) in cases {
        assert_eq!(choose(preferred.iter()), expected, "{preferred:?}");
    }
}

/// The tests that show the interface, one at a time: they change the language.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn open_in(code: &str) -> Harness<'static, App> {
    language::set(code);
    let mut harness = Harness::builder().with_size(WINDOW_SIZE).build_eframe(|cc| App::new(&cc.egui_ctx));
    // Some sizes come from the previous frame, so let a few settle.
    let start = Instant::now();
    let mut idle = 0;
    while idle < 5 {
        harness.step();
        idle = if harness.state().is_busy() { 0 } else { idle + 1 };
        assert!(start.elapsed() < Duration::from_secs(60), "background work did not finish");
    }
    harness
}

/// Every widget that has a place on screen, with its name.
fn placed(harness: &Harness<'_, App>) -> Vec<(Option<String>, Rect)> {
    harness
        .query_all(by())
        .filter(|node| node.accesskit_node().bounding_box().is_some())
        .map(|node| (node.accesskit_node().label(), node.rect()))
        .collect()
}

#[test]
fn every_language_is_in_the_settings() {
    let codes: BTreeSet<&str> = LANGUAGES.iter().map(|(code, _)| *code).collect();
    let expected: BTreeSet<&str> = TRANSLATIONS.into_iter().chain(["en"]).collect();
    assert_eq!(codes, expected);
    assert_eq!(LANGUAGES[0].0, "en", "English first");
}

#[test]
fn the_language_can_be_changed_in_the_settings() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut harness = open_in("en");
    harness.get_by_label("Settings").click();
    steps(&mut harness);
    harness.get_by_value("System").click();
    steps(&mut harness);
    harness.get_by_label("Deutsch").click();
    steps(&mut harness);
    assert_eq!(language::current(), "de");
    // Everything at once, the settings included.
    harness.get_by_label("Speichern / Exportieren");
    harness.get_by_label("Schließen");
    harness.get_by_value("Deutsch");
    if let Some(dir) = std::env::var_os("TBCOMBINE_SCREENSHOTS") {
        harness.render().expect("render").save(Path::new(&dir).join("language-settings.png")).unwrap();
    }
    harness.get_by_value("Deutsch").click();
    steps(&mut harness);
    harness.get_by_label("English").click();
    steps(&mut harness);
    harness.get_by_label("Save / Export");
    language::set("en");
}

#[test]
fn the_language_is_kept_for_the_next_start() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let root = tempfile::tempdir().unwrap();
    let locations = Locations { local: root.path().join(FILE_NAME), portable: None };
    let saved = || std::fs::read_to_string(&locations.local).unwrap();
    let mut harness = open_in("en");
    harness.state_mut().keep_settings(locations.clone());
    harness.get_by_label("Settings").click();
    steps(&mut harness);
    harness.get_by_value("System").click();
    steps(&mut harness);
    harness.get_by_label("Deutsch").click();
    steps(&mut harness);
    assert!(saved().contains("language=de"), "{}", saved());
    drop(harness);

    // The program starts in the system's language, then reads the file.
    let mut harness = open_in("en");
    harness.state_mut().keep_settings(locations.clone());
    steps(&mut harness);
    assert_eq!(language::current(), "de");
    harness.get_by_label("Speichern / Exportieren");
    harness.get_by_label("Einstellungen").click();
    steps(&mut harness);
    harness.get_by_value("Deutsch").click();
    steps(&mut harness);
    // The list's System, not the theme's.
    harness.get(by().label("System").role(Role::Button)).click();
    steps(&mut harness);
    assert!(saved().contains("language=system"), "{}", saved());
    assert_eq!(language::current(), language::system());
    language::set("en");
}

fn steps(harness: &mut Harness<'_, App>) {
    for _ in 0..3 {
        harness.step();
    }
}

#[test]
fn the_interface_is_shown_in_each_language() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let harness = open_in("en");
    let english = harness.get_by_label("Add").rect();
    let english_right = placed(&harness).iter().map(|(_, rect)| rect.right()).fold(0.0, f32::max);
    drop(harness);
    for code in TRANSLATIONS {
        let entries = read_locale(code);
        let mut harness = open_in(code);
        for text in ["Save / Export", "Copy to Clipboard", "Add", "Output format"] {
            harness.get_by_label(&entries[text]);
        }
        assert!(harness.query_by_label("Save / Export").is_none(), "{code} shows English");
        if let Some(dir) = std::env::var_os("TBCOMBINE_SCREENSHOTS") {
            harness.render().expect("render").save(Path::new(&dir).join(format!("language-{code}.png"))).unwrap();
        }
        // Long names may be cut off, but must not widen the side panel's
        // content, which pushes it out of the window.
        let wider: Vec<_> = placed(&harness).into_iter().filter(|(_, rect)| rect.right() > english_right + 0.5).collect();
        assert!(wider.is_empty(), "{code}: wider than in English: {wider:#?}");
        assert_eq!(harness.get_by_label(&entries["Add"]).rect().left(), english.left(), "{code}: the side panel moved");

        harness.get_by_label(&entries["Settings"]).click();
        steps(&mut harness);
        harness.get_by_label(&entries["Combine several images into one"]);
        harness.get_by_label(&entries["Close"]);
        if let Some(dir) = std::env::var_os("TBCOMBINE_SCREENSHOTS") {
            harness.render().expect("render").save(Path::new(&dir).join(format!("settings-{code}.png"))).unwrap();
        }
    }
    language::set("en");
}
