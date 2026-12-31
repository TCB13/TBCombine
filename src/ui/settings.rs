//! The settings window, opened from the gear at the right of the status bar:
//! the app's name, then theme, language, where they are kept (portable mode)
//! and updates. The theme and language are kept for the next start
//! (`crate::settings`).

use std::borrow::Cow;
use std::f32::consts::TAU;

use eframe::egui::{
    self, Color32, ColorImage, FontId, Grid, Label, Pos2, Sense, Shape, Stroke, StrokeKind, TextureHandle,
    TextureOptions, ThemePreference, Ui, Vec2, WidgetInfo,
};
use elegance::{Accent, Button, Checkbox, Modal, SegmentedControl, Select, Theme};
use rust_i18n::t;

use crate::VERSION;
use crate::app::{App, CheckResult, UpdateState};
use crate::language::LANGUAGES;

/// Drawn from `assets/icon.svg` by `tools/icons`.
const LOGO: &[u8] = include_bytes!("../../assets/icon-256.png");
const LOGO_SIZE: f32 = 44.0;
const NAME_SIZE: f32 = 30.0;
const WIDTH: f32 = 440.0;
/// The column of names.
const LABEL_WIDTH: f32 = 90.0;
const FIELD_WIDTH: f32 = 240.0;
/// Fits the slim status bar.
const GEAR_RADIUS: f32 = 7.5;

fn themes() -> [(ThemePreference, Cow<'static, str>); 3] {
    [(ThemePreference::System, t!("System")), (ThemePreference::Light, t!("Light")), (ThemePreference::Dark, t!("Dark"))]
}

impl App {
    pub(crate) fn show_settings(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let mut close = false;
        Modal::new("settings", &mut open)
            .max_width(WIDTH)
            .footer(|ui| close = ui.add(Button::new(t!("Close")).outline().min_width(80.0)).clicked())
            .show(ctx, |ui| {
                // As wide as the window allows, so the header is centered in it.
                ui.set_min_width(ui.available_width());
                header(ui);
                ui.add_space(14.0);
                Grid::new("settings").num_columns(2).min_col_width(LABEL_WIDTH).spacing([12.0, 12.0]).show(ui, |ui| {
                    self.theme_choice(ui);
                    self.language_choice(ui);
                    self.settings_file_choice(ui);
                    self.updates(ui);
                });
            });
        self.settings_open = open && !close;
    }

    fn updates(&mut self, ui: &mut Ui) {
        ui.label(t!("Updates"));
        ui.vertical(|ui| {
            let (button, line) = match &self.update {
                UpdateState::Available(version) => (
                    Button::new(t!("Update Now")).accent(Accent::Blue),
                    t!("TBCombine %{version} is available. You have %{current}.", version = version, current = VERSION),
                ),
                UpdateState::Installing(version) => (
                    Button::new(t!("Updating...")).outline().enabled(false),
                    t!("TBCombine %{version} is available. You have %{current}.", version = version, current = VERSION),
                ),
                UpdateState::None => {
                    let line = match (&self.installed_update, &self.check_result) {
                        (Some(version), _) => t!(
                            "TBCombine %{version} is installed. It will be used the next time you open TBCombine.",
                            version = version
                        ),
                        (None, Some(CheckResult::UpToDate)) => {
                            t!("TBCombine %{version} is the latest version.", version = VERSION)
                        }
                        (None, Some(CheckResult::Failed(reason))) => {
                            t!("Could not check for updates: %{reason}", reason = reason)
                        }
                        (None, None) => t!("Version %{version}", version = VERSION),
                    };
                    let name = if self.checking { t!("Checking...") } else { t!("Check for Updates") };
                    (Button::new(name).outline().enabled(self.can_check()), line)
                }
            };
            if ui.add(button).clicked() {
                if matches!(self.update, UpdateState::Available(_)) {
                    self.start_update();
                } else {
                    self.check_now();
                }
            }
            ui.add(Label::new(line).wrap());
        });
        ui.end_row();
    }
}

/// The logo and the name, centered, and what the app does below them.
fn header(ui: &mut Ui) {
    let theme = Theme::current(ui.ctx());
    let name = ui.painter().layout_no_wrap("TBCombine".into(), FontId::proportional(NAME_SIZE), theme.palette.text);
    let spacing = ui.spacing().item_spacing.x;
    let width = LOGO_SIZE + spacing + name.size().x;
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
        let logo = logo(ui);
        ui.add(egui::Image::new((logo.id(), egui::Vec2::splat(LOGO_SIZE))));
        ui.add(Label::new(name).selectable(false));
    });
    ui.vertical_centered(|ui| ui.label(theme.muted_text(t!("Combine several images into one"))));
}

/// The icon, scaled once to the screen's pixels so it stays sharp.
fn logo(ui: &Ui) -> TextureHandle {
    let pixels = (LOGO_SIZE * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
    let id = egui::Id::unique(("logo", pixels));
    if let Some(texture) = ui.data(|d| d.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let icon = image::load_from_memory(LOGO).expect("the built-in icon is a valid PNG").into_rgba8();
    let scaled = image::imageops::resize(&icon, pixels, pixels, image::imageops::FilterType::Lanczos3);
    let image = ColorImage::from_rgba_unmultiplied([pixels as usize; 2], scaled.as_raw());
    let texture = ui.ctx().load_texture("logo", image, TextureOptions::LINEAR);
    ui.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

impl App {
    /// System (the default) follows the operating system's light or dark mode.
    fn theme_choice(&mut self, ui: &mut Ui) {
        let label = ui.label(t!("Theme"));
        let themes = themes();
        let current = ui.ctx().options(|o| o.theme_preference);
        let mut index = themes.iter().position(|(theme, _)| *theme == current).unwrap_or(0);
        let names = themes.iter().map(|(_, name)| name.clone());
        // `fill` would reach the window's edge and widen it.
        let changed = ui.scope(|ui| {
            ui.set_max_width(FIELD_WIDTH);
            ui.add(SegmentedControl::new(&mut index, names).fill()).labelled_by(label.id).changed()
        });
        if changed.inner {
            self.choose_theme(themes[index].0);
        }
        ui.end_row();
    }

    /// System (the default) uses the system's language, if TBCombine has it.
    /// Applies at once, to every text drawn from then on.
    fn language_choice(&mut self, ui: &mut Ui) {
        let label = ui.label(t!("Language"));
        let mut choice = self.language;
        let languages = LANGUAGES.iter().map(|(code, name)| (Some(*code), Cow::Borrowed(*name)));
        let options = std::iter::once((None, t!("System"))).chain(languages);
        let list = Select::new("language", &mut choice).options(options).width(FIELD_WIDTH);
        let changed = ui.scope(|ui| {
            super::steady_select(ui);
            ui.add(list).labelled_by(label.id).changed()
        });
        if changed.inner {
            self.choose_language(choice);
        }
        ui.end_row();
    }

    /// Portable mode. The file's path is not shown.
    fn settings_file_choice(&mut self, ui: &mut Ui) {
        ui.label(t!("Settings"));
        ui.vertical(|ui| {
            let mut portable = self.is_portable();
            let checkbox = Checkbox::new(&mut portable, t!("Portable mode"));
            let mut response = ui.add_enabled(self.portable_available(), checkbox);
            response = response.on_hover_text(t!("Keeps the settings in a file next to the program, so they go wherever it goes."));
            if self.settings_file().is_some() {
                response = response.on_disabled_hover_text(t!("Not available when TBCombine is installed in Applications"));
            }
            if response.changed() {
                self.set_portable(portable);
            }
            // Says why Portable mode is greyed out.
            if self.settings_file().is_none() {
                ui.add(Label::new(Theme::current(ui.ctx()).muted_text(t!("Settings are not saved."))).wrap());
            }
        });
        ui.end_row();
    }
}

/// The gear at the right end of the status bar, as high as the bar's other
/// controls, framed like egui's buttons when pointed at. Drawn, not a glyph:
/// elegance's `glyphs::SETTINGS` is a private-use character that egui's own
/// icon font, ahead of elegance's, draws as something else, and no installed
/// font has U+2699.
pub(crate) fn settings_button(ui: &mut Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(ui.spacing().interact_size.y), Sense::click());
    let name = t!("Settings");
    response.widget_info(|| WidgetInfo::labeled(egui::accesskit::Role::Button, ui.is_enabled(), &name));
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect(rect, visuals.corner_radius, visuals.weak_bg_fill, visuals.bg_stroke, StrokeKind::Inside);
    }
    paint_gear(ui.painter(), rect.center(), GEAR_RADIUS, visuals.text_color());
    response.on_hover_text(name).clicked()
}

/// Six teeth around a ring; more would blur together at this size.
fn paint_gear(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let ring = radius * 0.5;
    painter.circle_stroke(center, ring, Stroke::new(radius * 0.34, color));
    for tooth in 0..6 {
        let angle = tooth as f32 * TAU / 6.0;
        let (out, side) = (Vec2::angled(angle), Vec2::angled(angle + TAU / 4.0));
        let (base, tip) = (radius * 0.24, radius * 0.17);
        let points = vec![
            center + out * ring - side * base,
            center + out * radius - side * tip,
            center + out * radius + side * tip,
            center + out * ring + side * base,
        ];
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }
}
