//! Drives the real interface without opening a window.
//! Set TBCOMBINE_SCREENSHOTS to a folder to save pictures of it. Then also pass
//! `-- --test-threads=1`: using the graphics driver from several tests at once
//! can crash the test process.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::accesskit::Role;
use eframe::egui::{CursorIcon, DroppedFile, Event, Key, Modifiers, Rect, Shape, Theme, ThemePreference, pos2, vec2};
use egui_kittest::Harness;
use image::{ImageFormat, Rgb, RgbImage};
use egui_kittest::kittest::{NodeT, Queryable, by};
use tbcombine::app::{App, WINDOW_SIZE};
use tbcombine::io::load;
use tbcombine::model::{Mode, Options, Sizing};
use tbcombine::settings::{FILE_NAME, Locations};

#[derive(Debug)]
struct Dropped(PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Plain photos made for these tests, with their size and color.
const PHOTOS: [(&str, [u32; 2], [u8; 3]); 5] = [
    ("lift-off (1200x1920).jpg", [1200, 1920], [40, 90, 160]),
    ("photo_2020-07-14_13-33-12.jpg", [640, 640], [90, 110, 70]),
    ("rickroll+cropped.png", [444, 288], [180, 150, 200]),
    ("beach.jpg", [2048, 2048], [240, 170, 40]),
    ("beach2.jpg", [1920, 1200], [60, 170, 200]),
];

fn demo() -> Vec<PathBuf> {
    static PATHS: LazyLock<Vec<PathBuf>> = LazyLock::new(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ui-photos");
        std::fs::create_dir_all(&dir).unwrap();
        let create = |(name, [w, h], color): (&str, [u32; 2], [u8; 3])| {
            let path = dir.join(name);
            RgbImage::from_pixel(w, h, Rgb(color)).save(&path).unwrap();
            path
        };
        PHOTOS.map(create).to_vec()
    });
    PATHS.clone()
}
fn open() -> Harness<'static, App> {
    Harness::builder().with_size(WINDOW_SIZE).build_eframe(|cc| App::new(&cc.egui_ctx))
}

/// Runs frames until background work is finished and its result is shown.
fn settle(harness: &mut Harness<'_, App>) {
    let start = Instant::now();
    let mut idle = 0;
    while idle < 5 {
        harness.step();
        idle = if harness.state().is_busy() { 0 } else { idle + 1 };
        if idle == 0 {
            assert!(start.elapsed() < Duration::from_secs(60), "background work did not finish");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn drop_files(harness: &mut Harness<'_, App>, paths: Vec<PathBuf>) {
    for path in paths {
        harness.input_mut().dropped_files.push(Arc::new(Dropped(path)));
    }
    settle(harness);
}

fn click(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_by_label(label).click();
    settle(harness);
}

fn screenshot(harness: &mut Harness<'_, App>, name: &str) {
    if let Some(dir) = std::env::var_os("TBCOMBINE_SCREENSHOTS") {
        harness.render().expect("render").save(Path::new(&dir).join(name)).expect("save screenshot");
    }
}

#[test]
fn dropped_images_are_combined_and_saved() {
    let mut harness = open();
    settle(&mut harness);
    screenshot(&mut harness, "1-empty.png");
    assert!(harness.query_by_label("Save / Export").is_some());

    drop_files(&mut harness, demo());
    assert_eq!(harness.state().image_names().len(), 5);
    assert_eq!(harness.state().image_names()[0], "lift-off (1200x1920).jpg");
    // 1200 wide: 1920 + 1200 + 778 + 1200 + 750.
    harness.get_by_label("1200 x 5848");
    assert!(harness.state().is_fit(), "loading images must not turn Fit off");
    screenshot(&mut harness, "2-vertical.png");

    click(&mut harness, "Grid");
    assert_eq!(harness.state().options().mode, Mode::Grid);
    harness.get_by_label("2400 x 5760");
    harness.get_by_label("Cell 1200 x 1920");
    screenshot(&mut harness, "3-grid.png");

    // Four of the five images are JPG.
    assert_eq!(harness.state().output_format(), ImageFormat::Jpeg);
    harness.get_by_value("Automatic (JPG)").click();
    settle(&mut harness);
    screenshot(&mut harness, "9-format-list.png");
    click(&mut harness, "PNG");
    assert_eq!(harness.state().output_format(), ImageFormat::Png);

    click(&mut harness, "Image Full");
    click(&mut harness, "Transparent");
    screenshot(&mut harness, "4-transparent.png");

    let dir = tempfile::tempdir().unwrap();
    // No extension: the selected format is used.
    harness.state_mut().save_to(dir.path().join("result"));
    settle(&mut harness);
    assert_eq!(harness.state().status(), "Saved result.png");
    let saved = load(&dir.path().join("result.png")).unwrap().pixels;
    assert_eq!(saved.dimensions(), (2400, 5760));
    assert_eq!(saved.get_pixel(2399, 5759)[3], 0, "the empty cell is transparent");

    // The same name again must not silently replace the file.
    harness.state_mut().save_to(dir.path().join("result"));
    settle(&mut harness);
    harness.get_by_label("Not saved");
}

#[test]
fn copy_to_clipboard_gives_the_image_that_would_be_saved() {
    let mut harness = open();
    // A stand-in for the system clipboard, which the tests leave alone.
    let copied = Arc::new(Mutex::new(None));
    let clipboard = Arc::clone(&copied);
    harness.state_mut().set_clipboard(move |image| {
        *clipboard.lock().unwrap() = Some(image);
        Ok(())
    });
    drop_files(&mut harness, demo());

    let save = harness.get_by_label("Save / Export").rect();
    let copy = harness.get_by_label("Copy to Clipboard").rect();
    assert_eq!((save.top(), save.height()), (copy.top(), copy.height()), "on the same line");
    assert!(save.right() < copy.left());
    screenshot(&mut harness, "16-copy.png");

    click(&mut harness, "Copy to Clipboard");
    assert_eq!(harness.state().status(), "Copied the 1200 x 5848 image to the clipboard");
    let image = copied.lock().unwrap().take().expect("an image was copied");
    let dir = tempfile::tempdir().unwrap();
    harness.state_mut().save_to(dir.path().join("same.png"));
    settle(&mut harness);
    let saved = load(&dir.path().join("same.png")).unwrap().pixels;
    assert!(image == saved, "the copy has the saved file's pixels");

    // Transparent only where the saved file would be: PNG with transparency kept.
    click(&mut harness, "Grid");
    harness.get_by_value("Automatic (JPG)").click();
    settle(&mut harness);
    click(&mut harness, "PNG");
    click(&mut harness, "Transparent");
    click(&mut harness, "Copy to Clipboard");
    let image = copied.lock().unwrap().take().expect("an image was copied");
    assert_eq!(image.dimensions(), (2400, 5760));
    assert_eq!(image.get_pixel(2399, 5759)[3], 0, "the empty cell is transparent");
    assert_eq!(image.get_pixel(0, 0)[3], 255);
}

#[test]
fn sizing_list_changes_the_canvas() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    click(&mut harness, "Horizontal");
    assert!(harness.state().is_fit(), "changing the mode must not turn Fit off");
    harness.get_by_value("Set to first photo size").click();
    settle(&mut harness);
    screenshot(&mut harness, "5-sizing-list.png");
    click(&mut harness, "Custom");
    assert_eq!(harness.state().options().sizing, Sizing::Reference);
    // 200 high: 125 + 200 + 308 + 200 + 320.
    harness.get_by_label("1153 x 200");
    screenshot(&mut harness, "6-horizontal.png");
}

#[test]
fn automatic_format_is_used_for_saving() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    let dir = tempfile::tempdir().unwrap();
    harness.state_mut().save_to(dir.path().join("result"));
    settle(&mut harness);
    assert_eq!(harness.state().status(), "Saved result.jpg");
    assert_eq!(load(&dir.path().join("result.jpg")).unwrap().format, ImageFormat::Jpeg);
}

#[test]
fn images_can_be_selected_removed_and_cleared() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    click(&mut harness, "beach.jpg");
    harness.key_press(Key::Delete);
    settle(&mut harness);
    assert_eq!(harness.state().image_names().len(), 4);
    assert!(!harness.state().image_names().contains(&"beach.jpg"));

    click(&mut harness, "Remove");
    assert_eq!(harness.state().image_names().len(), 3);
    assert!(!harness.state().image_names().contains(&"beach2.jpg"));

    click(&mut harness, "Clear all");
    assert!(harness.state().image_names().is_empty());
    // With nothing to save, the shortcut must not open a dialog.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut harness);
}

#[test]
fn each_thumbnail_has_its_own_remove_button() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    click(&mut harness, "beach2.jpg");
    // An image other than the selected one: the selection stays on beach2.
    click(&mut harness, "Remove photo_2020-07-14_13-33-12.jpg");
    assert_eq!(harness.state().image_names(), ["lift-off (1200x1920).jpg", "rickroll+cropped.png", "beach.jpg", "beach2.jpg"]);
    click(&mut harness, "Remove");
    assert_eq!(harness.state().image_names(), ["lift-off (1200x1920).jpg", "rickroll+cropped.png", "beach.jpg"]);
    screenshot(&mut harness, "16-remove-buttons.png");
    for name in ["beach.jpg", "lift-off (1200x1920).jpg", "rickroll+cropped.png"] {
        click(&mut harness, &format!("Remove {name}"));
    }
    assert!(harness.state().image_names().is_empty());
}

#[test]
fn images_can_be_reordered_by_dragging() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    let from = harness.get_by_label("lift-off (1200x1920).jpg").rect().center();
    let target = harness.get_by_label("rickroll+cropped.png").rect();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + (target.center() - from) / 2.0);
    harness.step();
    harness.hover_at(target.right_center() - eframe::egui::vec2(10.0, 0.0));
    harness.step();
    screenshot(&mut harness, "7-reorder.png");
    harness.drop_at(target.right_center() - eframe::egui::vec2(10.0, 0.0));
    settle(&mut harness);
    let names = harness.state().image_names();
    assert_eq!(names[1], "rickroll+cropped.png");
    assert_eq!(names[2], "lift-off (1200x1920).jpg");
}

#[test]
fn unreadable_files_are_reported_and_the_rest_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("broken.png");
    std::fs::write(&bad, b"not an image").unwrap();
    let mut harness = open();
    drop_files(&mut harness, vec![bad, demo().remove(2)]);
    assert_eq!(harness.state().image_names(), ["rickroll+cropped.png"]);
    harness.get_by_label("Some files were not added");
    screenshot(&mut harness, "8-notice.png");
    click(&mut harness, "OK");
    assert!(harness.query_by_label("Some files were not added").is_none());
}

/// Where the combined image is drawn: the largest picture on screen.
fn preview_rect(harness: &Harness<'_, App>) -> Rect {
    let shapes = harness.output().shapes.iter();
    shapes
        .filter(|s| s.shape.texture_id() != Default::default())
        .map(|s| s.shape.visual_bounding_rect())
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("a preview")
}

#[test]
fn zoom_box_keeps_its_width() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    harness.hover_at(preview_rect(&harness).center());
    settle(&mut harness);
    let zoom_box = |harness: &Harness<'_, App>| harness.get(by().label("Zoom").role(Role::SpinButton)).rect();
    let width = zoom_box(&harness).width();
    // From the smallest the box shows to the largest the zoom allows.
    for (change, shown) in [(0.000_1, 1.0), (100.0, 10.0), (10.0, 100.0), (1000.0, 400.0)] {
        harness.event(Event::Zoom(change));
        settle(&mut harness);
        let node = harness.get(by().label("Zoom").role(Role::SpinButton));
        assert_eq!(node.accesskit_node().numeric_value(), Some(shown));
        let rect = node.rect();
        assert_eq!(rect.width(), width, "the box changed width at {shown}%");
        // The status bar's unit, not JPG quality's.
        let unit = harness.get_all_by_label("%").map(|n| n.rect()).find(|u| rect.y_range().contains(u.center().y));
        assert!(unit.is_some_and(|u| rect.right() <= u.left()), "the unit is beside the box, outside it");
    }
    screenshot(&mut harness, "21-zoom-400.png");
}

#[test]
fn typing_a_zoom_moves_nothing() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    let zoom_box = || by().label("Zoom").role(Role::SpinButton);
    let places = |harness: &Harness<'_, App>| {
        let rect = |label: &str| harness.get_by_label(label).rect();
        let label = harness.get(by().label("Zoom").role(Role::Label)).rect();
        (harness.get(zoom_box()).rect(), label, rect("Fit"), rect("Save / Export"))
    };
    let before = places(&harness);
    harness.get(zoom_box()).click();
    settle(&mut harness);
    assert!(harness.get(zoom_box()).accesskit_node().is_focused(), "typing into the box");
    screenshot(&mut harness, "22-zoom-typing.png");
    assert_eq!(places(&harness), before, "(box, Zoom, Fit, Save) moved while typing");
}

#[test]
fn zoomed_preview_can_be_dragged() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    let start = preview_rect(&harness).center();
    harness.hover_at(start);
    settle(&mut harness);
    assert_eq!(harness.output().platform_output.cursor_icon, CursorIcon::Default, "nothing to move yet");

    harness.event(Event::Zoom(6.0));
    settle(&mut harness);
    assert!(!harness.state().is_fit());
    assert_eq!(harness.output().platform_output.cursor_icon, CursorIcon::Grab);
    screenshot(&mut harness, "10-zoomed.png");

    let before = preview_rect(&harness);
    harness.drag_at(start);
    harness.step();
    harness.hover_at(start - vec2(0.0, 60.0));
    harness.step();
    harness.step();
    assert_eq!(harness.output().platform_output.cursor_icon, CursorIcon::Grabbing);
    let moved = preview_rect(&harness).min - before.min;
    assert!((moved.y + 60.0).abs() < 2.0, "the image follows the pointer: {moved:?}");
    harness.drop_at(start - vec2(0.0, 60.0));
    settle(&mut harness);
}

#[test]
fn transparent_background_needs_png_and_reset_restores_defaults() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    click(&mut harness, "Transparent");
    assert!(!harness.state().options().keep_png_transparency, "not available for JPG");

    click(&mut harness, "Grid");
    harness.get_by_value("Automatic (JPG)").click();
    settle(&mut harness);
    click(&mut harness, "PNG");
    click(&mut harness, "Transparent");
    assert!(harness.state().options().keep_png_transparency);
    screenshot(&mut harness, "11-transparent-background.png");

    click(&mut harness, "Reset settings");
    assert_eq!(*harness.state().options(), Options::default());
    assert_eq!(harness.state().output_format(), ImageFormat::Jpeg);
    assert_eq!(harness.state().image_names().len(), 5, "the images stay");
}

#[test]
fn save_is_below_the_output_options() {
    for height in [480.0, 800.0, 1200.0] {
        let mut harness = open();
        harness.set_size(vec2(760.0, height));
        drop_files(&mut harness, demo());
        let save = harness.get_by_label("Save / Export").rect();
        assert!(save.bottom() <= height, "Save is visible at {height}: {save:?}");
        if height > 1000.0 {
            let format = harness.get_by_label("Output format").rect();
            let quality = harness.get_by_label("JPG quality").rect();
            assert!(format.bottom() <= quality.top() && quality.bottom() <= save.top());
        }
        screenshot(&mut harness, &format!("12-height-{height}.png"));
    }
}
/// Position of the bar that shows where a dragged image will land, if it is
/// fully visible.
fn landing_bar(harness: &Harness<'_, App>) -> Option<f32> {
    harness.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::LineSegment { points, stroke } if stroke.width == 3.0 => {
            let bar = Rect::from_two_pos(points[0], points[1]).expand2(vec2(1.5, 0.0));
            s.clip_rect.contains_rect(bar).then_some(points[0].x)
        }
        _ => None,
    })
}

#[test]
fn landing_bar_is_visible_at_both_ends() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    let first = harness.get_by_label("lift-off (1200x1920).jpg").rect();
    let last = harness.get_by_label("beach2.jpg").rect();
    let y = first.center().y;

    // On the first image, then past it at the edge of the window.
    for (step, x) in [first.left() + 10.0, 2.0].into_iter().enumerate() {
        let from = harness.get_by_label("rickroll+cropped.png").rect().center();
        harness.drag_at(from);
        harness.step();
        harness.hover_at(pos2(x + 30.0, y));
        harness.step();
        harness.hover_at(pos2(x, y));
        harness.step();
        harness.step();
        let bar = landing_bar(&harness).unwrap_or_else(|| panic!("no visible bar with the pointer at {x}"));
        assert!(bar < first.left() + 4.0);
        screenshot(&mut harness, &format!("13-first-{step}.png"));
        harness.drop_at(pos2(x, y));
        settle(&mut harness);
        assert_eq!(harness.state().image_names()[0], "rickroll+cropped.png");
        assert!(landing_bar(&harness).is_none());
        if step == 0 {
            // Put it back in the middle for the second round.
            harness.drag_at(first.center());
            harness.step();
            harness.hover_at(last.center());
            harness.step();
            harness.drop_at(last.left_center() + vec2(10.0, 0.0));
            settle(&mut harness);
            assert_ne!(harness.state().image_names()[0], "rickroll+cropped.png");
        }
    }

    // In the empty space after the last image.
    harness.drag_at(first.center());
    harness.step();
    harness.hover_at(last.center());
    harness.step();
    let end = pos2(last.right() + 60.0, y);
    harness.hover_at(end);
    harness.step();
    assert!(landing_bar(&harness).is_some_and(|bar| bar > last.right()));
    harness.drop_at(end);
    settle(&mut harness);
    assert_eq!(harness.state().image_names()[4], "rickroll+cropped.png");
}

#[test]
fn follows_the_system_light_or_dark_mode_while_it_runs() {
    let mut harness = open();
    // The harness fixes dark mode after the app has asked to follow the system.
    harness.ctx.set_theme(ThemePreference::System);
    drop_files(&mut harness, demo());
    let save = harness.get_by_label("Save / Export").rect();
    for (mode, dark) in [(Theme::Light, false), (Theme::Dark, true), (Theme::Light, false)] {
        // What the operating system tells the window, as winit would.
        harness.input_mut().system_theme = Some(mode);
        settle(&mut harness);
        assert_eq!(elegance::Theme::current(&harness.ctx).palette.is_dark, dark, "{mode:?}");
        assert_eq!(harness.ctx.global_style().visuals.dark_mode, dark, "{mode:?}");
        assert_eq!(harness.get_by_label("Save / Export").rect(), save, "switching moves nothing");
        screenshot(&mut harness, &format!("15-{}.png", if dark { "dark" } else { "light" }));
    }
}

/// Clicks the list showing `value`, and checks that opening it moves nothing.
fn open_list_in_place(harness: &mut Harness<'_, App>, value: &str, below: Option<&str>) {
    let closed = harness.get_by_value(value).rect();
    let under = below.map(|label| harness.get_by_label(label).rect());
    harness.get_by_value(value).click();
    settle(harness);
    assert_eq!(harness.get_by_value(value).rect(), closed, "the list \"{value}\" changed size");
    if let (Some(label), Some(under)) = (below, under) {
        assert_eq!(harness.get_by_label(label).rect(), under, "\"{label}\" moved");
    }
    harness.key_press(Key::Escape);
    settle(harness);
}

#[test]
fn lists_keep_their_size_when_opened() {
    let mut harness = open();
    settle(&mut harness);
    open_list_in_place(&mut harness, "Set to first photo size", Some("Reference"));
    open_list_in_place(&mut harness, "Automatic (PNG)", Some("JPG quality"));
    click(&mut harness, "Settings");
    open_list_in_place(&mut harness, "System", Some("Portable mode"));
}

#[test]
fn the_settings_switch_between_light_and_dark() {
    let mut harness = open();
    drop_files(&mut harness, demo());
    let save = harness.get_by_label("Save / Export").rect();
    click(&mut harness, "Settings");
    harness.get_by_label("TBCombine");
    harness.get_by_label("Combine several images into one");
    harness.get_by_value("System");
    // Tests make their App without a settings file.
    harness.get_by_label("Settings are not saved.");
    assert!(harness.get_by_label("Portable mode").accesskit_node().is_disabled());
    screenshot(&mut harness, "17-settings.png");
    // Shortcuts wait while it is open.
    harness.key_press(Key::Delete);
    settle(&mut harness);
    assert_eq!(harness.state().image_names().len(), 5);

    for (name, dark) in [("Light", false), ("Dark", true), ("Light", false)] {
        click(&mut harness, name);
        assert_eq!(elegance::Theme::current(&harness.ctx).palette.is_dark, dark, "{name}");
        assert_eq!(harness.ctx.global_style().visuals.dark_mode, dark, "{name}");
    }
    screenshot(&mut harness, "18-settings-light.png");
    // System follows the operating system again.
    harness.input_mut().system_theme = Some(Theme::Dark);
    click(&mut harness, "System");
    assert_eq!(harness.ctx.options(|o| o.theme_preference), ThemePreference::System);
    assert!(elegance::Theme::current(&harness.ctx).palette.is_dark);

    click(&mut harness, "Close");
    assert!(harness.query_by_label("Combine several images into one").is_none(), "closed");
    assert_eq!(harness.get_by_label("Save / Export").rect(), save, "nothing moved");
}

/// Settings in a temporary folder: `config/tbcombine-settings.ini`, or
/// `program/tbcombine-settings.ini` in portable mode.
fn temporary_settings() -> (tempfile::TempDir, Locations) {
    let root = tempfile::tempdir().unwrap();
    let local = root.path().join("config").join(FILE_NAME);
    let portable = root.path().join("program").join(FILE_NAME);
    (root, Locations { local, portable: Some(portable) })
}

/// The app, keeping its settings at `locations` as the program does.
fn open_keeping(locations: &Locations) -> Harness<'static, App> {
    let mut harness = open();
    harness.state_mut().keep_settings(locations.clone());
    settle(&mut harness);
    harness
}

fn saved(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_theme_is_kept_for_the_next_start() {
    let (_root, locations) = temporary_settings();
    let mut harness = open_keeping(&locations);
    click(&mut harness, "Settings");
    assert_eq!(harness.state().settings_file(), Some(locations.local.as_path()));
    assert!(harness.query_by_label(&locations.local.display().to_string()).is_none(), "the path is not shown");
    assert!(harness.query_by_label("Settings are not saved.").is_none());
    click(&mut harness, "Light");
    assert!(saved(&locations.local).contains("theme=light"), "{}", saved(&locations.local));
    screenshot(&mut harness, "19-settings-kept.png");
    drop(harness);

    let mut harness = open_keeping(&locations);
    assert_eq!(harness.ctx.options(|o| o.theme_preference), ThemePreference::Light);
    assert!(!elegance::Theme::current(&harness.ctx).palette.is_dark);
    click(&mut harness, "Settings");
    click(&mut harness, "System");
    assert!(saved(&locations.local).contains("theme=system"));
}

#[test]
fn the_output_format_and_jpg_quality_are_kept_for_the_next_start() {
    let (_root, locations) = temporary_settings();
    let mut harness = open_keeping(&locations);
    harness.get_by_value("Automatic (PNG)").click();
    settle(&mut harness);
    click(&mut harness, "JPG");
    harness.get_by_label("JPG quality").click();
    settle(&mut harness);
    harness.get_by_label("JPG quality").type_text("80");
    harness.key_press(Key::Enter);
    settle(&mut harness);
    let file = saved(&locations.local);
    assert!(file.contains("outputformat=jpg") && file.contains("jpgquality=80"), "{file}");
    drop(harness);

    let mut harness = open_keeping(&locations);
    assert_eq!(harness.state().output_format(), ImageFormat::Jpeg);
    harness.get_by_value("JPG");
    assert_eq!(harness.get_by_label("JPG quality").accesskit_node().numeric_value(), Some(80.0));
    // Reset settings brings back the defaults, and they are kept too.
    click(&mut harness, "Reset settings");
    let file = saved(&locations.local);
    assert!(file.contains("outputformat=automatic") && file.contains("jpgquality=100"), "{file}");
}

#[test]
fn output_settings_written_by_hand_are_read_with_care() {
    let (_root, locations) = temporary_settings();
    std::fs::create_dir_all(locations.local.parent().unwrap()).unwrap();
    let by_hand = "[General]\noutputformat=WEBP\njpgquality=250\n";
    std::fs::write(&locations.local, by_hand).unwrap();
    let harness = open_keeping(&locations);
    assert_eq!(harness.state().output_format(), ImageFormat::WebP, "any case");
    assert_eq!(harness.get_by_label("JPG quality").accesskit_node().numeric_value(), Some(100.0), "out of range: the default");
    assert_eq!(saved(&locations.local), by_hand, "nothing is written until a setting changes");
}

#[test]
fn portable_mode_moves_the_settings_next_to_the_program() {
    let (_root, locations) = temporary_settings();
    let portable = locations.portable.clone().unwrap();
    let mut harness = open_keeping(&locations);
    click(&mut harness, "Settings");
    click(&mut harness, "Light");
    assert!(locations.local.is_file());
    click(&mut harness, "Portable mode");
    assert!(portable.is_file() && !locations.local.exists(), "moved next to the program");
    assert_eq!(harness.state().settings_file(), Some(portable.as_path()));
    drop(harness);

    // Found there at the next start, before the user's file, and moved back.
    let mut harness = open_keeping(&locations);
    assert_eq!(harness.state().settings_file(), Some(portable.as_path()));
    assert_eq!(harness.ctx.options(|o| o.theme_preference), ThemePreference::Light);
    click(&mut harness, "Settings");
    click(&mut harness, "Portable mode");
    assert!(!portable.exists() && locations.local.is_file(), "moved back");
    assert!(saved(&locations.local).contains("theme=light"));
    assert!(saved(&locations.local).contains("portablemode=false"));
}

#[test]
fn an_unreadable_settings_file_is_left_alone() {
    let (_root, locations) = temporary_settings();
    // A folder where the file should be cannot be read as one.
    std::fs::create_dir_all(&locations.local).unwrap();
    let mut harness = open_keeping(&locations);
    harness.get_by_label("Could not read the settings");
    harness.get_by_label("TBCombine uses the default settings and leaves the file as it is.");
    screenshot(&mut harness, "20-settings-unreadable.png");
    click(&mut harness, "OK");
    click(&mut harness, "Settings");
    harness.get_by_label("Settings are not saved.");
    click(&mut harness, "Light");
    assert!(locations.local.is_dir(), "left as it was");
}

#[test]
fn window_opens_just_high_enough_for_the_side_panel() {
    let [width, height] = WINDOW_SIZE;
    let save_top = |height| {
        let mut harness = open();
        harness.set_size(vec2(width, height));
        settle(&mut harness);
        if height == WINDOW_SIZE[1] {
            screenshot(&mut harness, "14-window.png");
        }
        harness.get_by_label("Save / Export").rect().top()
    };
    // Save moves up once the options above it have to scroll.
    let unsqueezed = save_top(height + 400.0);
    assert_eq!(save_top(height), unsqueezed, "the window is too low: options need scrolling");
    assert!(save_top(height - 4.0) < unsqueezed, "the window is higher than needed");
}
