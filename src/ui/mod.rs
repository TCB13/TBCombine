//! Draws the window and handles input.

mod options;
mod preview;
mod settings;
mod thumbnails;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{self, Poll, Wake, Waker};

use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use eframe::egui::style::ScrollStyle;
use eframe::egui::{self, Align2, Color32, FontData, FontFamily, FontId, Key, KeyboardShortcut, Modifiers, vec2};
use elegance::{Accent, Button, Theme};
use rust_i18n::t;

use crate::VERSION;
use crate::app::{App, UpdateState};
use crate::io::format_info;

const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const IMAGE_EXTENSIONS: [&str; 8] = ["jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp"];
const SIDE_PANEL_WIDTH: f32 = 422.0;
/// Space between Save / Export and the bottom of the panel.
const SAVE_GAP: f32 = 10.0;
/// Inter, under the SIL Open Font Licence (`assets/fonts/Inter-OFL.txt`).
const INTER: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");

fn preview_tips() -> std::borrow::Cow<'static, str> {
    // Translated whole: the key is named differently in some languages.
    if cfg!(target_os = "macos") {
        t!("Cmd+Scroll to Zoom and Drag to Pan")
    } else {
        t!("Ctrl+Scroll to Zoom and Drag to Pan")
    }
}

// On macOS a blocking dialog runs a nested event loop inside winit's event
// handler. If something runs the default run loop mode meanwhile (Default
// Folder X does), an event winit postponed runs inside it and winit aborts the
// app: "tried to handle event while another event is currently being handled".
// So there the dialog is a sheet, and its answer comes in a later frame.
// Elsewhere the dialog blocks and the answer is ready at once.
#[cfg(target_os = "macos")]
type FileDialog = rfd::AsyncFileDialog;
#[cfg(not(target_os = "macos"))]
type FileDialog = rfd::FileDialog;

/// The paths chosen in a file dialog; none if it was cancelled.
type Answer = Pin<Box<dyn Future<Output = Vec<PathBuf>>>>;

/// An open file dialog, by what its answer is for.
pub(crate) enum Dialog {
    Add(Answer),
    Save(Answer),
}

fn pick_files(dialog: FileDialog) -> Answer {
    // Opens it now, not when first polled.
    let chosen = dialog.pick_files();
    #[cfg(target_os = "macos")]
    let answer = async move { chosen.await.unwrap_or_default().into_iter().map(PathBuf::from).collect() };
    #[cfg(not(target_os = "macos"))]
    let answer = std::future::ready(chosen.unwrap_or_default());
    Box::pin(answer)
}

fn save_file(dialog: FileDialog) -> Answer {
    let chosen = dialog.save_file();
    #[cfg(target_os = "macos")]
    let answer = async move { chosen.await.map(PathBuf::from).into_iter().collect() };
    #[cfg(not(target_os = "macos"))]
    let answer = std::future::ready(chosen.into_iter().collect());
    Box::pin(answer)
}

/// Draws a frame when a dialog answers, so the answer is acted on.
struct Repaint(egui::Context);

impl Wake for Repaint {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

/// Sets the font, and makes the window follow the system's light or dark mode.
pub(crate) fn install(ctx: &egui::Context) {
    // Then, for what Inter lacks (CJK, Arabic, symbols...), egui's own fonts.
    ctx.add_font(FontInsert::new(
        "Inter",
        FontData::from_static(INTER),
        vec![InsertFontFamily { family: FontFamily::Proportional, priority: FontPriority::Highest }],
    ));
    ctx.set_theme(egui::ThemePreference::System);
    follow_system(ctx);
}

/// Installs Slate (dark) or Frost (light), whichever matches the system now.
/// They share their shapes, so switching moves nothing. Costs nothing when
/// the mode has not changed.
fn follow_system(ctx: &egui::Context) {
    let theme = match ctx.theme() {
        egui::Theme::Dark => Theme::slate(),
        egui::Theme::Light => Theme::frost(),
    };
    theme.install(ctx);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        follow_system(&ctx);
        // This `Ui` took its style before the theme could change.
        ui.set_style(ctx.global_style());
        self.poll();
        self.poll_dialog(&ctx);
        self.handle_input(&ctx, frame);

        let layout = self.layout();
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::right("side").resizable(false).exact_size(SIDE_PANEL_WIDTH).show(ui, |ui| {
            self.buttons(ui, frame);
            ui.separator();
            // Save follows the options, and stays visible when they need
            // scrolling. Its height is known from the previous frame.
            let save_id = egui::Id::unique("save height");
            let save_height = ui.data(|d| d.get_temp(save_id)).unwrap_or(32.0);
            let room = ui.available_height() - save_height - 2.0 * ui.spacing().item_spacing.y - 6.0 - SAVE_GAP;
            // Always shown when there is more to see, not only while scrolling.
            ui.spacing_mut().scroll = ScrollStyle { bar_width: 8.0, foreground_color: true, ..ScrollStyle::solid() };
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height(room).show(ui, |ui| {
                let automatic = self.automatic_format();
                let format = self.output_format();
                if options::show(ui, &mut self.options, format, layout.as_ref()) {
                    self.reset_settings();
                }
                options::show_output(ui, &mut self.jpeg_quality, &mut self.chosen_format, automatic);
            });
            ui.separator();
            let height = self.save_button(ui, frame);
            ui.data_mut(|d| d.insert_temp(save_id, height));
        });
        self.remember_output();
        egui::Panel::top("thumbnails").resizable(false).show(ui, |ui| self.thumbnail_strip(ui));
        egui::CentralPanel::default().show(ui, |ui| self.preview_area(ui));

        // A notice, such as "Update installed", goes over the settings.
        self.show_settings(&ctx);
        self.show_notice(&ctx);
        self.offer_update(&ctx);
        show_drop_hint(&ctx);
    }

    fn on_exit(&mut self) {
        self.finish_saving();
    }
}

impl App {
    fn handle_input(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.add_files(dropped);
        if self.notice.is_some() || self.settings_open {
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SAVE)) {
            self.ask_and_save(ctx, frame);
        }
        if !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(Key::Delete)) {
            self.remove_selected();
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let any = !self.image_names().is_empty();
        let names = [t!("Add"), t!("Remove"), t!("Clear all")];
        let [add, remove, clear] = share_row(ui, &names);
        let [add_name, remove_name, clear_name] = names;
        ui.add_space(6.0);
        options::heading(ui, &t!("Images"));
        ui.horizontal(|ui| {
            let button = Button::new(add_name).min_width(add).accent(Accent::Blue);
            if ui.add(button).on_hover_text(t!("Choose images to add")).clicked() && self.dialog.is_none() {
                let dialog = FileDialog::new().set_parent(frame).add_filter(t!("Images"), &IMAGE_EXTENSIONS);
                self.open_dialog(ui.ctx(), Dialog::Add(pick_files(dialog)));
            }
            if ui.add(Button::new(remove_name).min_width(remove).outline().enabled(self.selected.is_some())).clicked() {
                self.remove_selected();
            }
            if ui.add(Button::new(clear_name).min_width(clear).outline().enabled(any)).clicked() {
                self.clear();
            }
        });
    }

    /// Save / Export and Copy to Clipboard, side by side, or one above the
    /// other when their names are too long for that. Returns their height.
    fn save_button(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) -> f32 {
        let enabled = !self.entries.is_empty() && !self.is_saving() && !self.is_copying();
        let (save_name, copy_name) = (t!("Save / Export"), t!("Copy to Clipboard"));
        let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        // Elegance buttons grow with their text, and a row wider than the panel
        // would push the whole panel out of the window.
        let side_by_side = button_width(ui, &save_name) <= half && button_width(ui, &copy_name) <= half;
        let width = if side_by_side { half } else { ui.available_width() };
        let buttons = |ui: &mut egui::Ui| {
            let save = ui.add(Button::new(save_name).accent(Accent::Blue).min_width(width).enabled(enabled));
            if save.on_hover_text(ui.ctx().format_shortcut(&SAVE)).clicked() {
                self.ask_and_save(ui.ctx(), frame);
            }
            let copy = ui.add(Button::new(copy_name).outline().min_width(width).enabled(enabled));
            if copy.on_hover_text(t!("Copy the combined image, at full size")).clicked() {
                self.copy_to_clipboard();
            }
        };
        // Not `with_layout`: its row would be as high as all the room left.
        let row = if side_by_side { ui.horizontal(buttons) } else { ui.vertical(buttons) };
        row.response.rect.height()
    }

    fn ask_and_save(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.entries.is_empty() || self.is_saving() || self.dialog.is_some() {
            return;
        }
        let (name, extensions) = format_info(self.output_format());
        let mut dialog = FileDialog::new().set_parent(frame).set_file_name(format!("combined.{}", extensions[0]));
        // Without the filter the name still gets the extension, and the format
        // follows it or the Output format setting.
        if save_filters_work() {
            dialog = dialog.add_filter(name, extensions);
        }
        self.open_dialog(ctx, Dialog::Save(save_file(dialog)));
    }

    /// Keeps the dialog until it answers. Outside macOS it already has.
    fn open_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.poll_dialog(ctx);
    }

    /// Acts on the open dialog's answer, once there is one.
    fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Add(answer) | Dialog::Save(answer)) = &mut self.dialog else { return };
        let waker = Waker::from(Arc::new(Repaint(ctx.clone())));
        let Poll::Ready(paths) = answer.as_mut().poll(&mut task::Context::from_waker(&waker)) else { return };
        match self.dialog.take() {
            Some(Dialog::Add(_)) => self.add_files(paths),
            Some(Dialog::Save(_)) => {
                // Saved with the images and options of the moment the dialog answers.
                if let Some(path) = paths.into_iter().next() {
                    self.save_to(path);
                }
            }
            None => {}
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        // A slim bar: egui's own control sizes and the theme's small text,
        // instead of the theme's larger controls.
        let stock = egui::style::Spacing::default();
        let spacing = ui.spacing_mut();
        spacing.interact_size.y = stock.interact_size.y;
        spacing.button_padding = stock.button_padding;
        ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
        ui.horizontal(|ui| {
            let label = ui.label(t!("Zoom"));
            // Rounded first, so the controls report only changes made by the user.
            let mut percent = (self.zoom * 100.0).round().clamp(1.0, 400.0);
            // Elegance's sliders can't be logarithmic. This stock one draws its
            // track in the input color, which vanishes on the dark panel.
            let track = Theme::current(ui.ctx()).palette.border;
            let changed = ui.scope(|ui| {
                ui.visuals_mut().widgets.inactive.bg_fill = track;
                let slider = egui::Slider::new(&mut percent, 1.0..=400.0).logarithmic(true).show_value(false);
                let slid = ui.add(slider).labelled_by(label.id).changed();
                // Fixed size, so neither the number nor typing in it moves anything; the unit beside it.
                let field = egui::DragValue::new(&mut percent).range(1.0..=400.0).max_decimals(0);
                let field = field.min_size(zoom_box_size(ui)).update_while_editing(false);
                let typed = ui.add(field).labelled_by(label.id).changed();
                slid || typed
            });
            ui.label("%");
            if changed.inner {
                self.zoom = percent / 100.0;
                self.fit = false;
            }
            ui.toggle_value(&mut self.fit, t!("Fit")).on_hover_text(t!("Show the whole result"));
            ui.weak(preview_tips());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if settings::settings_button(ui) {
                    self.settings_open = true;
                }
                self.update_button(ui);
                ui.add(egui::Label::new(self.status()).truncate());
            });
        });
    }

    /// At the right end of the status bar while a newer release is available.
    fn update_button(&mut self, ui: &mut egui::Ui) {
        let (text, ready, version) = match &self.update {
            UpdateState::Available(version) => (t!("Update Now"), true, version),
            UpdateState::Installing(version) => (t!("Updating..."), false, version),
            UpdateState::None => return,
        };
        let hint = t!("Install TBCombine %{version}. It will be used the next time you open TBCombine.", version = version);
        // egui's own button, as high as the bar's other controls (elegance's
        // smallest would make the bar taller), in elegance's blue.
        let blue = Theme::current(ui.ctx()).palette.accent_fill(Accent::Blue);
        let button = egui::Button::new(egui::RichText::new(text).color(Color32::WHITE)).fill(blue);
        if ui.add_enabled(ready, button).on_hover_text(hint).clicked() {
            self.start_update();
        }
    }

    /// Once, when the check at startup finds a newer release. After any
    /// other message, so they are not shown on top of each other.
    fn offer_update(&mut self, ctx: &egui::Context) {
        if !self.offering_update || self.notice.is_some() {
            return;
        }
        let UpdateState::Available(version) = &self.update else {
            self.offering_update = false;
            return;
        };
        let modal = egui::Modal::new(egui::Id::unique("update offer")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(t!("Update available"));
            ui.label(t!("TBCombine %{version} is available. You have %{current}.", version = version, current = VERSION));
            ui.label(t!("After the update, restart TBCombine to use the new version."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let install = ui.add(Button::new(t!("Update Now")).accent(Accent::Blue).min_width(80.0)).clicked();
                let later = ui.add(Button::new(t!("Later")).outline().min_width(80.0)).clicked();
                (install, later)
            })
            .inner
        });
        let (install, later) = modal.inner;
        if install || later || modal.should_close() {
            self.offering_update = false;
        }
        if install {
            self.start_update();
        }
    }

    fn show_notice(&mut self, ctx: &egui::Context) {
        let Some(notice) = &self.notice else { return };
        let modal = egui::Modal::new(egui::Id::unique("notice")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(notice.title.as_str());
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                for line in &notice.lines {
                    ui.label(line);
                }
            });
            ui.add_space(8.0);
            ui.add(Button::new(t!("OK")).accent(Accent::Blue).min_width(80.0)).clicked()
        });
        if modal.inner || modal.should_close() {
            self.notice = None;
        }
    }
}

/// The frame of the update offer and of notices: egui's popup frame with the
/// settings window's padding. egui's own (the theme's 6 px menu margin) put
/// the text against the border.
fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style()).inner_margin(Theme::current(ctx).card_padding)
}

/// How wide an elegance button with this name is, measured as elegance does.
fn button_width(ui: &egui::Ui, name: &str) -> f32 {
    let theme = Theme::current(ui.ctx());
    let size = elegance::ButtonSize::Medium;
    let font = FontId::proportional(size.font_size(&theme));
    let text = ui.painter().layout_no_wrap(name.to_owned(), font, Color32::PLACEHOLDER);
    text.size().x + 2.0 * size.padding(&theme).x
}

/// The zoom's number box, the same size shown and while typing in it.
/// Wide enough for any zoom from 1 to 400 (three of the widest digit, in the
/// box's font) plus its padding and the text cursor, so it keeps its width as
/// the number grows. As high as egui makes it while typing: shown, the text's
/// height is rounded to whole pixels; while typing, the font's row height is
/// not, and the box grew by a fraction of a pixel, moving the whole bar.
fn zoom_box_size(ui: &egui::Ui) -> egui::Vec2 {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    let digit = |d: char| ui.painter().layout_no_wrap(d.to_string(), font.clone(), Color32::PLACEHOLDER).size().x;
    let widest = ('0'..='9').map(digit).fold(0.0, f32::max);
    let spacing = ui.spacing();
    let width = (3.0 * widest + 2.0 * spacing.button_padding.x).ceil() + 2.0;
    let typing = ui.fonts_mut(|f| f.row_height(&font)) + spacing.extra_text_line_spacing + 2.0 * spacing.button_padding.y;
    vec2(width, typing.max(spacing.interact_size.y))
}

/// For an elegance Select: at least as high when open as when closed. Open or
/// pressed, its border is 1.5 px instead of 1, and egui takes that width back
/// from the padding in whole pixels (2), so the list lost 1 px of height and
/// the rows below it moved while it was open. The padding is rounded as egui
/// rounds it.
fn steady_select(ui: &mut egui::Ui) {
    let body = FontId::proportional(Theme::current(ui.ctx()).typography.body);
    let line = ui.painter().layout_no_wrap("Ag".to_owned(), body, Color32::PLACEHOLDER).size().y;
    let spacing = ui.spacing_mut();
    spacing.interact_size.y = spacing.interact_size.y.max(line + 2.0 * spacing.button_padding.y.round());
}

/// Widths for a row of buttons that fills the available width: equal, unless
/// a name needs more, which the others give up while they can.
fn share_row<S: AsRef<str>, const N: usize>(ui: &egui::Ui, names: &[S; N]) -> [f32; N] {
    let needs = names.each_ref().map(|name| button_width(ui, name.as_ref()));
    let mut room = ui.available_width() - (N.saturating_sub(1)) as f32 * ui.spacing().item_spacing.x;
    let (mut widths, mut fixed) = ([0.0; N], [false; N]);
    loop {
        let share = room / fixed.iter().filter(|fixed| !**fixed).count().max(1) as f32;
        let mut changed = false;
        for ((width, fixed), need) in widths.iter_mut().zip(&mut fixed).zip(needs) {
            if !*fixed && need > share {
                (*width, *fixed, changed) = (need, true, true);
                room -= need;
            }
        }
        if !changed {
            for (width, fixed) in widths.iter_mut().zip(fixed) {
                if !fixed {
                    *width = share;
                }
            }
            return widths;
        }
    }
}

/// On macOS, rfd builds the Save dialog's file types with UTType, which only
/// exists from macOS 11. Calling it on older systems would end the app.
fn save_filters_work() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2::runtime::AnyClass::get(c"UTType").is_some()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Covers the window while files are dragged over it.
fn show_drop_hint(ctx: &egui::Context) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop hint")));
    let area = ctx.content_rect();
    painter.rect_filled(area, 0.0, Color32::from_black_alpha(170));
    let text = t!("Drop images to add them");
    painter.text(area.center(), Align2::CENTER_CENTER, text, FontId::proportional(26.0), Color32::WHITE);
}
