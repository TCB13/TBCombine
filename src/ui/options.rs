//! The combine options on the right.

use std::borrow::Cow;
use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, DragValue, Grid, Label, Margin, RichText, Ui};
use elegance::{Card, Checkbox, ColorPicker, SegmentedControl, Select, Slider, Theme};
use image::ImageFormat;
use rust_i18n::t;

use crate::io::{FORMATS, format_info};
use crate::layout::Layout;
use crate::model::{Align, Fit, Mode, Options, Sizing};

/// A choice and its name in the interface language.
type Named<T> = (T, Cow<'static, str>);

fn modes() -> [Named<Mode>; 3] {
    [(Mode::Vertical, t!("Vertical")), (Mode::Horizontal, t!("Horizontal")), (Mode::Grid, t!("Grid"))]
}

fn sizings() -> [Named<Sizing>; 5] {
    [
        (Sizing::Reference, t!("Set the reference size")),
        (Sizing::Original, t!("Maintain the original size")),
        (Sizing::First, t!("Set to first photo size")),
        (Sizing::Big, t!("Set to big photo size")),
        (Sizing::Small, t!("Set to small photo size")),
    ]
}

/// Each with the explanation shown on hover.
fn fits() -> [(Fit, Cow<'static, str>, Cow<'static, str>); 4] {
    [
        (Fit::Stretch, t!("Stretch"), t!("Fill the cell, ignoring proportions")),
        (Fit::PaperFull, t!("Paper Full"), t!("Fill the cell and crop the excess")),
        (Fit::ImageFull, t!("Image Full"), t!("Show the whole image")),
        (Fit::ImageFullNoEnlarge, t!("Image Full (No Enlargement)"), t!("Show the whole image without enlarging it")),
    ]
}

fn h_aligns() -> [Named<Align>; 3] {
    [(Align::Start, t!("Left")), (Align::Center, t!("Center")), (Align::End, t!("Right"))]
}

fn v_aligns() -> [Named<Align>; 3] {
    [(Align::Start, t!("Top")), (Align::Center, t!("Center")), (Align::End, t!("Bottom"))]
}

fn png_only() -> Cow<'static, str> {
    t!("Available when the output format is PNG")
}

/// The column of names in each card.
const LABEL_WIDTH: f32 = 120.0;
/// Lists and the slider.
const FIELD_WIDTH: f32 = 220.0;
/// Height of number boxes, lists and radio buttons.
const ROW_HEIGHT: f32 = 22.0;

/// Returns whether the user asked to reset all settings.
pub fn show(ui: &mut Ui, options: &mut Options, format: ImageFormat, layout: Option<&Layout>) -> bool {
    section(ui, &t!("General Options"), |ui| general(ui, options, layout));
    let reset = section(ui, &t!("Margins and background"), |ui| {
        grid(ui, "margins", |ui| {
            number(ui, &t!("Outer margin"), true, &mut options.outer_margin, 0..=5000, "px");
            number(ui, &t!("Photo margin"), true, &mut options.photo_margin, 0..=5000, "px");
            number(ui, &t!("Photo corner radius"), true, &mut options.photo_corner_radius, 0..=5000, "px");
            background(ui, options, format == ImageFormat::Png);
            number(ui, &t!("Filename size"), true, &mut options.caption_px, 0..=500, "px");
            color(ui, &t!("Filename color"), options.caption_px > 0, &mut options.caption_color);
        });
        let reset = elegance::Button::new(t!("Reset settings")).outline();
        ui.add(reset).on_hover_text(t!("Set every option back to its default")).clicked()
    });
    section(ui, &t!("Fit and alignment"), |ui| {
        ui.add_enabled_ui(options.uses_fit(), |ui| {
            for (fit, name, help) in fits() {
                ui.radio_value(&mut options.fit, fit, name).on_hover_text(help);
            }
        });
        grid(ui, "align", |ui| {
            let enabled = options.uses_h_align();
            combo(ui, &t!("Horizontal align"), enabled, &mut options.h_align, h_aligns());
            let enabled = options.uses_v_align();
            combo(ui, &t!("Vertical align"), enabled, &mut options.v_align, v_aligns());
        });
    });
    reset
}

/// Mode, size and ratio.
fn general(ui: &mut Ui, options: &mut Options, layout: Option<&Layout>) {
    let modes = modes();
    let mut index = modes.iter().position(|m| m.0 == options.mode).unwrap_or(0);
    let names = modes.iter().map(|m| m.1.clone());
    if ui.add(SegmentedControl::new(&mut index, names).fill()).changed() {
        options.mode = modes[index].0;
    }
    grid(ui, "general", |ui| {
        let enabled = options.uses_columns();
        number(ui, &t!("Columns"), enabled, &mut options.columns, 1..=100, "");

        ui.label(t!("Canvas"));
        ui.strong(layout.map_or("-".into(), |l| format!("{} x {}", l.canvas.w, l.canvas.h)));
        ui.end_row();

        combo(ui, &t!("Size"), true, &mut options.sizing, sizings());

        if options.sizing == Sizing::Reference {
            let enabled = options.uses_reference_width();
            number(ui, &t!("Width"), enabled, &mut options.reference_width, 1..=65_535, "px");
            let enabled = options.uses_reference_height();
            number(ui, &t!("Height"), enabled, &mut options.reference_height, 1..=65_535, "px");
        } else {
            ui.label(t!("Reference"));
            ui.label(reference(options, layout));
            ui.end_row();
        }

        let enabled = options.uses_ratio();
        let label = ui.add_enabled(enabled, Label::new(t!("Resize ratio")));
        let slider = Slider::new(&mut options.ratio_percent, 1..=100).suffix("%").desired_width(field_width(ui));
        ui.add_enabled(enabled, slider).labelled_by(label.id);
        ui.end_row();
    });
}

/// Settings that depend on the format of the saved file.
pub fn show_output(
    ui: &mut Ui,
    options: &mut Options,
    jpeg_quality: &mut u8,
    chosen: &mut Option<ImageFormat>,
    automatic: ImageFormat,
) {
    let format = chosen.unwrap_or(automatic);
    section(ui, &t!("Output file"), |ui| {
        grid(ui, "format", |ui| {
            let automatic = t!("Automatic (%{format})", format = format_info(automatic).0);
            let mut choices = vec![(None, automatic)];
            choices.extend(FORMATS.iter().map(|f| (Some(f.0), f.1.into())));
            combo(ui, &t!("Output format"), true, chosen, choices);
        });
        let keep = Checkbox::new(&mut options.keep_png_transparency, t!("Keep PNG transparency"));
        ui.add_enabled(format == ImageFormat::Png, keep)
            .on_hover_text(t!("Leave empty areas transparent instead of using the background color"))
            .on_disabled_hover_text(png_only());
        grid(ui, "quality", |ui| {
            number(ui, &t!("JPG quality"), format == ImageFormat::Jpeg, jpeg_quality, 1..=100, "%");
        });
    });
}

/// "Transparent" is the same setting as "Keep PNG transparency".
fn background(ui: &mut Ui, options: &mut Options, png: bool) {
    let label = ui.label(t!("Background color"));
    ui.horizontal(|ui| {
        let uses_color = !(png && options.keep_png_transparency);
        picker(ui, "background", uses_color, &mut options.background_color).labelled_by(label.id);
        ui.add_enabled(png, Checkbox::new(&mut options.keep_png_transparency, t!("Transparent")))
            .on_disabled_hover_text(png_only());
    });
    ui.end_row();
}

/// The size shared by all images, after the resize ratio.
fn reference(options: &Options, layout: Option<&Layout>) -> Cow<'static, str> {
    match (layout, options.mode) {
        (Some(l), Mode::Grid) => t!("Cell %{w} x %{h}", w = l.target.w, h = l.target.h),
        (Some(l), Mode::Vertical) if options.sizing != Sizing::Original => t!("Width %{w}", w = l.target.w),
        (Some(l), Mode::Horizontal) if options.sizing != Sizing::Original => t!("Height %{h}", h = l.target.h),
        _ => "-".into(),
    }
}

/// Names a part of the side panel, as a card's heading does.
pub fn heading(ui: &mut Ui, text: &str) {
    let theme = Theme::current(ui.ctx());
    ui.label(RichText::new(text).size(theme.typography.heading).color(theme.palette.text_muted).strong());
    ui.add_space(2.0);
}

/// A card with a heading, as wide as the panel.
fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    // The card's own heading leaves more space below it than the panel can spare.
    let card = Card::new().padding(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        heading(ui, title);
        // Shorter rows than the theme's, so every option fits on a 1080p screen.
        // Number boxes, lists and radio buttons follow these; elegance buttons don't.
        let spacing = ui.spacing_mut();
        spacing.button_padding.y = 3.0;
        spacing.interact_size.y = ROW_HEIGHT;
        spacing.item_spacing.y = 4.0;
        add(ui)
    });
    card.inner
}

/// For the field next to a name: `FIELD_WIDTH`, or less when a long name
/// leaves less room in the card. A field reaching the card's edge would widen
/// the card by the grid's spacing, each row a little more, until the panel
/// no longer fits the window. In a grid's last column `available_width`
/// already leaves that spacing out.
fn field_width(ui: &Ui) -> f32 {
    FIELD_WIDTH.min(ui.available_width())
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    Grid::new(id).num_columns(2).min_col_width(LABEL_WIDTH).spacing([8.0, 5.0]).show(ui, add);
}

fn number<T: egui::emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    enabled: bool,
    value: &mut T,
    range: RangeInclusive<T>,
    unit: &str,
) {
    let label = ui.add_enabled(enabled, Label::new(name));
    let field = DragValue::new(value).range(range).update_while_editing(false);
    ui.horizontal(|ui| {
        ui.add_enabled(enabled, field).labelled_by(label.id);
        ui.add_enabled(enabled, Label::new(unit));
    });
    ui.end_row();
}

fn color(ui: &mut Ui, name: &str, enabled: bool, value: &mut [u8; 3]) {
    let label = ui.add_enabled(enabled, Label::new(name));
    picker(ui, name, enabled, value).labelled_by(label.id);
    ui.end_row();
}

/// A swatch, opening a picker of opaque colors.
fn picker(ui: &mut Ui, id: &str, enabled: bool, value: &mut [u8; 3]) -> egui::Response {
    let [r, g, b] = *value;
    let mut color = Color32::from_rgb(r, g, b);
    let response = ui.add_enabled(enabled, ColorPicker::new(id, &mut color).alpha(false).hex_label(false));
    *value = [color.r(), color.g(), color.b()];
    response
}

fn combo<T: PartialEq + Copy>(
    ui: &mut Ui,
    name: &str,
    enabled: bool,
    value: &mut T,
    choices: impl IntoIterator<Item = Named<T>>,
) {
    let label = ui.add_enabled(enabled, Label::new(name));
    // Owned: the list's labels live as long as its borrow of `value`.
    let choices = choices.into_iter().map(|(choice, label)| (choice, label.into_owned()));
    let list = Select::new(name, value).options(choices).width(field_width(ui)).enabled(enabled);
    ui.scope(|ui| {
        super::steady_select(ui);
        ui.add(list).labelled_by(label.id);
    });
    ui.end_row();
}
