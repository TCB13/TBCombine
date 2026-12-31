//! Application state and background work. Drawing is in `ui`.

use std::num::NonZero;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, ThemePreference};
use image::{ImageFormat, RgbaImage, imageops};
use rust_i18n::t;

use crate::error::Error;
use crate::io;
use crate::language;
use crate::layout::{self, Layout, Size};
use crate::model::Options;
use crate::render::{Background, Source, render, render_preview};
use crate::settings::{self, Locations, Store};
use crate::update::{self, InstallError, Updater};

/// Size of the window when it opens: just high enough for the whole side panel.
pub const WINDOW_SIZE: [f32; 2] = [1535.0, 963.0];

const THUMBNAIL_SIDE: u32 = 128;
const MAX_TILE_SIDE: usize = 2048;
/// Decoding is memory-hungry, so only a few images are loaded at once.
const MAX_LOADERS: usize = 4;

/// An image in the list.
pub(crate) struct Entry {
    pub source: Arc<Source>,
    pub thumbnail: TextureHandle,
}

/// Part of the preview; graphics cards limit the size of a single texture.
pub(crate) struct Tile {
    pub texture: TextureHandle,
    /// Position within the preview, from 0 to 1 on both axes.
    pub area: egui::Rect,
}

pub(crate) struct Preview {
    pub tiles: Vec<Tile>,
    /// Full-resolution canvas size this preview stands for.
    pub canvas: Size,
}

/// Everything that affects the preview; a new one is rendered when it changes.
#[derive(Clone, PartialEq)]
struct PreviewKey {
    images_revision: u64,
    options: Options,
    scale: f64,
}

/// The theme choices as the settings file names them.
const THEMES: [(ThemePreference, &str); 3] =
    [(ThemePreference::System, "system"), (ThemePreference::Light, "light"), (ThemePreference::Dark, "dark")];
/// Following the system, for the theme and the language.
const SYSTEM: &str = "system";
/// The output format when it follows the images.
const AUTOMATIC: &str = "automatic";

/// How the settings file names an output format: `automatic`, or its extension.
fn format_name(format: Option<ImageFormat>) -> &'static str {
    format.map_or(AUTOMATIC, |format| io::format_info(format).1[0])
}

/// The output format a name in the settings file stands for; `None` if it is
/// not one (then the setting is ignored).
fn format_named(name: &str) -> Option<Option<ImageFormat>> {
    if name.eq_ignore_ascii_case(AUTOMATIC) {
        return Some(None);
    }
    io::FORMATS.iter().find(|f| f.2.iter().any(|e| e.eq_ignore_ascii_case(name))).map(|f| Some(f.0))
}

/// Where copied images go: the system clipboard, unless a test replaces it.
type Clipboard = Arc<dyn Fn(RgbaImage) -> Result<(), String> + Send + Sync>;

/// A message shown until the user dismisses it.
pub(crate) struct Notice {
    pub title: String,
    pub lines: Vec<String>,
}

impl Notice {
    fn new(title: impl Into<String>, lines: Vec<String>) -> Self {
        Self { title: title.into(), lines }
    }
}

struct Loaded {
    source: Source,
    thumbnail: ColorImage,
}

struct PreviewImage {
    tiles: Vec<(ColorImage, egui::Rect)>,
    canvas: Size,
}

/// Where updating stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    /// Nothing newer found (yet), or it is installed already.
    None,
    /// The version of a newer release.
    Available(String),
    Installing(String),
}

/// What a check asked for in the settings found, when it has nothing to offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CheckResult {
    UpToDate,
    Failed(String),
}

enum Message {
    Loaded(Vec<(PathBuf, Result<Loaded, String>)>),
    Preview(Result<PreviewImage, String>),
    Saved(PathBuf, Result<(), String>),
    /// The size of the copied image.
    Copied(Result<(u32, u32), String>),
    /// The version of a newer release, if there is one. `asked` in the
    /// settings, not at startup.
    UpdateChecked { found: Result<Option<String>, String>, asked: bool },
    UpdateInstalled(String, Result<(), InstallError>),
}

pub struct App {
    ctx: egui::Context,
    sender: mpsc::Sender<Message>,
    receiver: mpsc::Receiver<Message>,

    pub(crate) entries: Vec<Entry>,
    images_revision: u64,
    pub(crate) selected: Option<usize>,
    pub(crate) options: Options,
    pub(crate) jpeg_quality: u8,
    /// Output format chosen by the user; automatic if `None`.
    pub(crate) chosen_format: Option<ImageFormat>,

    /// Screen pixels per output pixel.
    pub(crate) zoom: f32,
    /// Keep the whole result visible.
    pub(crate) fit: bool,
    pub(crate) preview: Option<Preview>,
    requested: Option<PreviewKey>,
    rendering: bool,

    loading: usize,
    saving: Option<JoinHandle<()>>,
    copying: bool,
    clipboard: Clipboard,
    status: String,
    pub(crate) notice: Option<Notice>,
    /// The file dialog that is open, if any; on macOS it answers in a later frame.
    pub(crate) dialog: Option<crate::ui::Dialog>,

    /// Set by `check_for_updates`, which the program calls at every start.
    updater: Option<Updater>,
    pub(crate) update: UpdateState,
    /// The message offering the newer release is still to be answered.
    pub(crate) offering_update: bool,
    pub(crate) checking: bool,
    pub(crate) check_result: Option<CheckResult>,
    /// Installed while this copy runs; it is used from the next start.
    pub(crate) installed_update: Option<String>,

    pub(crate) settings_open: bool,
    /// Where the theme, language, output format and JPG quality are kept. Set
    /// by `keep_settings`, which the program calls at every start; tests that
    /// don't call it save nothing.
    settings: Option<Store>,
    /// The output format and JPG quality as last read or saved, to tell when
    /// they change.
    saved_output: (Option<ImageFormat>, u8),
    /// The language chosen in the settings; `None` follows the system's.
    pub(crate) language: Option<&'static str>,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        crate::ui::install(ctx);
        let (sender, receiver) = mpsc::channel();
        Self {
            ctx: ctx.clone(),
            sender,
            receiver,
            entries: Vec::new(),
            images_revision: 0,
            selected: None,
            options: Options::default(),
            jpeg_quality: io::DEFAULT_JPEG_QUALITY,
            chosen_format: None,
            zoom: 1.0,
            fit: true,
            preview: None,
            requested: None,
            rendering: false,
            loading: 0,
            saving: None,
            copying: false,
            clipboard: Arc::new(system_clipboard),
            status: String::new(),
            notice: None,
            dialog: None,
            updater: None,
            update: UpdateState::None,
            offering_update: false,
            checking: false,
            check_result: None,
            installed_update: None,
            settings_open: false,
            settings: None,
            saved_output: (None, io::DEFAULT_JPEG_QUALITY),
            language: None,
        }
    }

    /// Uses the theme, language, output format and JPG quality saved in the
    /// settings file, and keeps them there from now on. A file that cannot be
    /// read is left as it is: a notice says so, and nothing is saved this time.
    pub fn keep_settings(&mut self, locations: Locations) {
        let store = match Store::open(locations) {
            Ok(store) => store,
            Err(error) => {
                let lines = vec![error.to_string(), t!("TBCombine uses the default settings and leaves the file as it is.").into_owned()];
                self.notice = Some(Notice::new(t!("Could not read the settings"), lines));
                return;
            }
        };
        let saved_theme = store.get(settings::THEME).and_then(|name| THEMES.iter().find(|(_, known)| *known == name));
        if let Some((theme, _)) = saved_theme {
            self.ctx.set_theme(*theme);
        }
        // Otherwise the system's, which the program has set already.
        if let Some(code) = store.get(settings::LANGUAGE).and_then(language::find) {
            language::set(code);
            self.language = Some(code);
        }
        if let Some(format) = store.get(settings::OUTPUT_FORMAT).and_then(format_named) {
            self.chosen_format = format;
        }
        let quality = store.get(settings::JPG_QUALITY).and_then(|q| q.trim().parse::<u8>().ok());
        if let Some(quality) = quality.filter(|q| (1..=100).contains(q)) {
            self.jpeg_quality = quality;
        }
        self.saved_output = (self.chosen_format, self.jpeg_quality);
        self.settings = Some(store);
    }

    /// Saves the output format and JPG quality when they differ from the
    /// file's, after a change in the side panel or Reset settings. Called every
    /// frame; it waits while a mouse button is down, so dragging the quality
    /// writes the file once, when it is let go.
    pub(crate) fn remember_output(&mut self) {
        if self.settings.is_none() || self.ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let (format, quality) = self.saved_output;
        // Updated first: a save that fails says so once, not every frame.
        self.saved_output = (self.chosen_format, self.jpeg_quality);
        if self.chosen_format != format {
            self.remember(settings::OUTPUT_FORMAT, format_name(self.chosen_format));
        }
        if self.jpeg_quality != quality {
            self.remember(settings::JPG_QUALITY, &self.jpeg_quality.to_string());
        }
    }

    /// System, Light or Dark, from now on and at the next start.
    pub(crate) fn choose_theme(&mut self, theme: ThemePreference) {
        self.ctx.set_theme(theme);
        let name = THEMES.iter().find(|(known, _)| *known == theme).map_or(SYSTEM, |(_, name)| name);
        self.remember(settings::THEME, name);
    }

    /// A language from `language::LANGUAGES`, or `None` for the system's.
    pub(crate) fn choose_language(&mut self, code: Option<&'static str>) {
        match code {
            Some(code) => language::set(code),
            None => language::use_system_language(),
        }
        self.language = code;
        self.remember(settings::LANGUAGE, code.unwrap_or(SYSTEM));
    }

    fn remember(&mut self, key: &str, value: &str) {
        let Some(store) = &mut self.settings else { return };
        if let Err(error) = store.set(key, value) {
            self.notice = Some(Notice::new(t!("Could not save the settings"), vec![error.to_string()]));
        }
    }

    /// The settings file in use, which may not exist yet; `None` when nothing
    /// is saved.
    pub fn settings_file(&self) -> Option<&Path> {
        self.settings.as_ref().map(Store::path)
    }

    pub(crate) fn is_portable(&self) -> bool {
        self.settings.as_ref().is_some_and(Store::is_portable)
    }

    pub(crate) fn portable_available(&self) -> bool {
        self.settings.as_ref().is_some_and(Store::portable_available)
    }

    /// Moves the settings file next to the program, or back.
    pub(crate) fn set_portable(&mut self, portable: bool) {
        let Some(store) = &mut self.settings else { return };
        if let Err(error) = store.set_portable(portable) {
            self.notice = Some(Notice::new(t!("Could not change portable mode"), vec![error.to_string()]));
        }
    }

    /// Looks for a newer release in the background. If there is one, a message
    /// offers it, and a button in the status bar keeps offering it. Failures
    /// are silent: being offline is no reason to bother anyone.
    pub fn check_for_updates(&mut self, updater: Updater) {
        self.updater = Some(updater);
        self.check(false);
    }

    /// Checks again, as asked in the settings, which show what it found.
    pub(crate) fn check_now(&mut self) {
        self.check(true);
    }

    pub(crate) fn can_check(&self) -> bool {
        self.updater.is_some() && !self.checking
    }

    /// A check for updates is running.
    pub fn is_checking(&self) -> bool {
        self.checking
    }

    fn check(&mut self, asked: bool) {
        let Some(updater) = self.updater.clone() else { return };
        if self.checking {
            return;
        }
        self.checking = true;
        self.check_result = None;
        self.spawn(move || {
            let found = match catch_unwind(AssertUnwindSafe(|| updater.check())) {
                Ok(result) => result.map_err(|error| error.to_string()),
                Err(_) => Err(t!("unexpected internal error").into()),
            };
            Message::UpdateChecked { found, asked }
        });
    }

    fn update_checked(&mut self, found: Result<Option<String>, String>, asked: bool) {
        self.checking = false;
        match found {
            // Installed already; the settings say so.
            Ok(Some(version)) if self.installed_update.as_ref() == Some(&version) => {}
            Ok(Some(version)) => {
                if !matches!(self.update, UpdateState::Installing(_)) {
                    self.update = UpdateState::Available(version);
                }
                // Asked for, it is offered in the settings instead.
                if !asked {
                    self.offering_update = true;
                }
            }
            Ok(None) if asked => self.check_result = Some(CheckResult::UpToDate),
            Ok(None) => {}
            Err(error) => {
                eprintln!("Could not check for updates: {error}");
                if asked {
                    self.check_result = Some(CheckResult::Failed(error));
                }
            }
        }
    }

    /// Downloads and installs the newer release in the background. Nothing
    /// restarts: the new version is used the next time TBCombine opens.
    pub(crate) fn start_update(&mut self) {
        let (Some(updater), UpdateState::Available(version)) = (&self.updater, &self.update) else { return };
        let (updater, version) = (updater.clone(), version.clone());
        self.update = UpdateState::Installing(version.clone());
        self.spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| updater.install(&version)))
                .unwrap_or_else(|_| Err(InstallError::Failed(t!("unexpected internal error").into())));
            Message::UpdateInstalled(version, result)
        });
    }

    fn update_installed(&mut self, version: String, result: Result<(), InstallError>) {
        match result {
            Ok(()) => {
                self.update = UpdateState::None;
                self.installed_update = Some(version.clone());
                let line = t!(
                    "TBCombine %{version} is installed. It will be used the next time you open TBCombine.",
                    version = version
                );
                self.notice = Some(Notice::new(t!("Update installed"), vec![line.into()]));
            }
            Err(error) => {
                let mut lines = vec![error.to_string()];
                if matches!(error, InstallError::CannotReplace(_)) {
                    update::open_download_page();
                    lines.push(t!("The download page is now open in your browser.").into());
                }
                // Offered again, to try once more.
                self.update = UpdateState::Available(version);
                self.notice = Some(Notice::new(t!("Not updated"), lines));
            }
        }
    }

    pub fn image_names(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.source.name.as_str()).collect()
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    /// The most common format among the added images.
    pub(crate) fn automatic_format(&self) -> ImageFormat {
        let formats: Vec<_> = self.entries.iter().map(|e| e.source.format).collect();
        io::most_common_format(&formats)
    }

    pub fn output_format(&self) -> ImageFormat {
        self.chosen_format.unwrap_or_else(|| self.automatic_format())
    }

    /// Restores every setting to its default; the images and the zoom stay.
    pub(crate) fn reset_settings(&mut self) {
        self.options = Options::default();
        self.jpeg_quality = io::DEFAULT_JPEG_QUALITY;
        self.chosen_format = None;
    }

    /// Whether empty areas will be transparent in the saved file.
    pub(crate) fn is_transparent(&self) -> bool {
        self.options.keep_png_transparency && self.output_format() == ImageFormat::Png
    }

    /// Whether images are loading, or a preview, save or copy is in progress.
    pub fn is_busy(&self) -> bool {
        self.loading > 0 || self.rendering || self.saving.is_some() || self.copying
    }

    /// Whether the whole result is kept visible.
    pub fn is_fit(&self) -> bool {
        self.fit
    }

    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    pub fn is_copying(&self) -> bool {
        self.copying
    }

    pub fn status(&self) -> String {
        if self.saving.is_some() {
            t!("Saving...").into()
        } else if self.copying {
            t!("Copying...").into()
        } else if self.loading > 0 {
            t!("Loading %{count} image(s)...", count = self.loading).into()
        } else {
            self.status.clone()
        }
    }

    pub(crate) fn layout(&self) -> Option<Layout> {
        let sizes: Vec<_> = self.entries.iter().map(|e| e.source.pixels.dimensions()).collect();
        layout::compute(&sizes, &self.options)
    }

    /// Loads images in the background and appends them in the given order.
    pub fn add_files(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.loading += paths.len();
        self.spawn(move || {
            let results = load_all(&paths);
            Message::Loaded(paths.into_iter().zip(results).collect())
        });
    }

    pub(crate) fn remove_selected(&mut self) {
        if let Some(index) = self.selected {
            self.remove(index);
        }
    }

    /// Removes one image. The selection stays on the same image, or moves to
    /// the next one when the selected image is removed.
    pub(crate) fn remove(&mut self, index: usize) {
        if index >= self.entries.len() {
            return;
        }
        self.entries.remove(index);
        let last = self.entries.len().checked_sub(1);
        self.selected = match self.selected {
            Some(selected) if selected == index => last.map(|last| index.min(last)),
            Some(selected) if selected > index => Some(selected - 1),
            other => other,
        };
        self.images_changed();
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.selected = None;
        self.images_changed();
    }

    /// Moves an image so that it lands before the one currently at `before`.
    pub(crate) fn move_image(&mut self, from: usize, before: usize) {
        if from >= self.entries.len() || before > self.entries.len() {
            return;
        }
        let to = if from < before { before - 1 } else { before };
        if from != to {
            let entry = self.entries.remove(from);
            self.entries.insert(to, entry);
            self.images_changed();
        }
        self.selected = Some(to);
    }

    fn images_changed(&mut self) {
        self.images_revision += 1;
        self.status.clear();
        if self.entries.is_empty() {
            self.preview = None;
            self.requested = None;
        }
    }

    /// Saves in the background. The extension decides the format; a name without
    /// a supported one gets that of the selected output format.
    pub fn save_to(&mut self, path: PathBuf) {
        if self.entries.is_empty() || self.saving.is_some() {
            return;
        }
        let path = if io::output_format(&path).is_some() {
            path
        } else {
            let mut name = path.into_os_string();
            name.push(".");
            name.push(io::format_info(self.output_format()).1[0]);
            let path = PathBuf::from(name);
            // The save dialog asked about the name without the extension.
            if path.exists() {
                let line = t!("%{path} already exists. Choose another name.", path = path.display());
                self.notice = Some(Notice::new(t!("Not saved"), vec![line.into()]));
                return;
            }
            path
        };
        let (sources, options, quality) = (self.sources(), self.options.clone(), self.jpeg_quality);
        self.saving = Some(self.spawn(move || {
            let result = guarded(|| io::save(&path, &sources, &options, quality).map_err(|e| e.to_string()));
            Message::Saved(path, result)
        }));
    }

    /// Puts the combined image, at full size, on the clipboard in the
    /// background. Empty areas are transparent only when they would be in the
    /// saved file.
    pub fn copy_to_clipboard(&mut self) {
        if self.entries.is_empty() || self.copying {
            return;
        }
        self.copying = true;
        let background = if self.is_transparent() { Background::Transparent } else { Background::Color };
        let (sources, options, clipboard) = (self.sources(), self.options.clone(), Arc::clone(&self.clipboard));
        self.spawn(move || {
            Message::Copied(guarded(|| {
                let image = render(&sources, &options, background).map_err(|e| e.to_string())?;
                let size = image.dimensions();
                clipboard(image)?;
                Ok(size)
            }))
        });
    }

    /// Sends copied images somewhere other than the system clipboard (tests).
    pub fn set_clipboard(&mut self, clipboard: impl Fn(RgbaImage) -> Result<(), String> + Send + Sync + 'static) {
        self.clipboard = Arc::new(clipboard);
    }

    /// Starts a preview if something changed. While one is rendering, changes
    /// accumulate and only the latest state is rendered next.
    pub(crate) fn update_preview(&mut self, scale: f64) {
        let mut options = self.options.clone();
        options.keep_png_transparency = self.is_transparent();
        let key = PreviewKey {
            images_revision: self.images_revision,
            options: options.clone(),
            scale,
        };
        if self.rendering || self.entries.is_empty() || self.requested.as_ref() == Some(&key) {
            return;
        }
        self.requested = Some(key);
        self.rendering = true;
        let sources = self.sources();
        let tile_side = self.ctx.input(|i| i.max_texture_side).min(MAX_TILE_SIDE);
        self.spawn(move || Message::Preview(guarded(|| make_preview(&sources, &options, scale, tile_side))));
    }

    /// Applies the results of finished background work.
    pub(crate) fn poll(&mut self) {
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Message::Loaded(results) => self.add_loaded(results),
                Message::Preview(result) => {
                    self.rendering = false;
                    match result {
                        _ if self.entries.is_empty() => {}
                        Ok(image) => self.preview = Some(self.upload(image)),
                        Err(e) => {
                            self.preview = None;
                            self.status = t!("Preview failed: %{error}", error = e).into();
                        }
                    }
                }
                Message::Saved(path, result) => {
                    self.saving = None;
                    match result {
                        Ok(()) => {
                            let name = file_name(&path);
                            self.status = if io::output_format(&path) == Some(ImageFormat::Gif) {
                                t!("Saved %{name} (reduced to 256 colors)", name = name).into()
                            } else {
                                t!("Saved %{name}", name = name).into()
                            };
                        }
                        Err(e) => {
                            let lines = vec![path.display().to_string(), e];
                            self.notice = Some(Notice::new(t!("Could not save"), lines));
                        }
                    }
                }
                Message::Copied(result) => {
                    self.copying = false;
                    match result {
                        Ok((w, h)) => self.status = t!("Copied the %{w} x %{h} image to the clipboard", w = w, h = h).into(),
                        Err(e) => self.notice = Some(Notice::new(t!("Could not copy"), vec![e])),
                    }
                }
                Message::UpdateChecked { found, asked } => self.update_checked(found, asked),
                Message::UpdateInstalled(version, result) => self.update_installed(version, result),
            }
        }
    }

    fn add_loaded(&mut self, results: Vec<(PathBuf, Result<Loaded, String>)>) {
        self.loading -= results.len();
        let mut failed = Vec::new();
        for (path, result) in results {
            match result {
                Ok(loaded) => {
                    let thumbnail = self.ctx.load_texture("thumbnail", loaded.thumbnail, TextureOptions::LINEAR);
                    self.entries.push(Entry { source: Arc::new(loaded.source), thumbnail });
                }
                Err(e) => failed.push(format!("{}: {e}", file_name(&path))),
            }
        }
        self.images_changed();
        if !failed.is_empty() {
            // Keep earlier failures if another batch finished first.
            let notice = self.notice.get_or_insert_with(|| Notice::new(t!("Some files were not added"), Vec::new()));
            notice.lines.append(&mut failed);
        }
    }

    fn upload(&self, image: PreviewImage) -> Preview {
        let tiles = image.tiles.into_iter().map(|(pixels, area)| Tile {
            texture: self.ctx.load_texture("preview", pixels, TextureOptions::LINEAR),
            area,
        });
        Preview { tiles: tiles.collect(), canvas: image.canvas }
    }

    fn sources(&self) -> Vec<Arc<Source>> {
        self.entries.iter().map(|e| Arc::clone(&e.source)).collect()
    }

    fn spawn(&self, work: impl FnOnce() -> Message + Send + 'static) -> JoinHandle<()> {
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        thread::spawn(move || {
            // Sending fails only if the app has closed.
            let _ = sender.send(work());
            ctx.request_repaint();
        })
    }

    /// Lets a save in progress finish before the program exits.
    pub(crate) fn finish_saving(&mut self) {
        if let Some(thread) = self.saving.take() {
            let _ = thread.join();
        }
    }
}

/// Turns a panic into an error, so the app never waits for a lost result.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(t!("unexpected internal error").into()))
}

/// Runs on a background thread, so a large image does not stop the window
/// while it is converted (Windows also gets a PNG copy).
fn system_clipboard(image: RgbaImage) -> Result<(), String> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let image = arboard::ImageData { width, height, bytes: image.into_raw().into() };
    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_image(image)).map_err(|e| e.to_string())
}

fn load_all(paths: &[PathBuf]) -> Vec<Result<Loaded, String>> {
    let next = AtomicUsize::new(0);
    let results: Vec<_> = paths.iter().map(|_| Mutex::new(None)).collect();
    let workers = thread::available_parallelism().map_or(1, NonZero::get).min(MAX_LOADERS).min(paths.len());
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(index) else { break };
                    let result = guarded(|| load_one(path));
                    if let Ok(mut slot) = results[index].lock() {
                        *slot = Some(result);
                    }
                }
            });
        }
    });
    results
        .into_iter()
        .map(|slot| slot.into_inner().ok().flatten().unwrap_or_else(|| Err(t!("could not be loaded").into())))
        .collect()
}

fn load_one(path: &Path) -> Result<Loaded, String> {
    let source = io::load(path).map_err(|e| e.to_string())?;
    let (w, h) = source.pixels.dimensions();
    let scale = (f64::from(THUMBNAIL_SIDE) / f64::from(w.max(h))).min(1.0);
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    let thumbnail = to_color_image(&imageops::thumbnail(&source.pixels, side(w), side(h)));
    Ok(Loaded { source, thumbnail })
}

fn make_preview(
    sources: &[Arc<Source>],
    options: &Options,
    scale: f64,
    tile_side: usize,
) -> Result<PreviewImage, String> {
    let background =
        if options.keep_png_transparency { Background::Transparent } else { Background::Color };
    let sizes: Vec<_> = sources.iter().map(|s| s.pixels.dimensions()).collect();
    let canvas = layout::compute(&sizes, options).ok_or_else(|| Error::NoImages.to_string())?.canvas;
    let image = render_preview(sources, options, background, scale).map_err(|e| e.to_string())?;

    let side = tile_side as u32;
    let (w, h) = image.dimensions();
    let mut tiles = Vec::new();
    for y in (0..h).step_by(tile_side) {
        for x in (0..w).step_by(tile_side) {
            let (tw, th) = (side.min(w - x), side.min(h - y));
            let part = imageops::crop_imm(&image, x, y, tw, th).to_image();
            let at = |x: u32, y: u32| egui::pos2(x as f32 / w as f32, y as f32 / h as f32);
            tiles.push((to_color_image(&part), egui::Rect::from_min_max(at(x, y), at(x + tw, y + th))));
        }
    }
    Ok(PreviewImage { tiles, canvas })
}

fn to_color_image(image: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw())
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
