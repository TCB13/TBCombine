# AGENTS.md

Read this instead of exploring. Open source files only for the part you're changing. Update this file when a decision or a fact below changes.

## What this is

TBCombine 1.2.2: a small desktop app that combines several images into one. Drop photos in, arrange them (Vertical, Horizontal, Grid), check the live preview, save as JPG, PNG, GIF, BMP, TIFF or WebP, or copy to the clipboard. Looks for a newer release at every start and installs it on request. In English, Portuguese (Portugal), Spanish (Spain), French, Italian, German and Greek, following the system's language. A settings window (gear in the status bar) switches the theme and the language, which are kept between sessions, with the output format and JPG quality, in `tbcombine-settings.ini` (in the user's settings folder, or next to the program in portable mode), and checks for updates. Single Rust binary (egui window). Targets Windows (x64, ARM64), macOS, Linux.

## Rules from the maintainer

- Ask questions before starting when something is unclear. When asked to explain options first, don't implement until they choose.
- No web technologies (no Tauri, Electron, webview).
- Ask before installing anything (or say what to run). Approved so far: the Rust toolchain, crates.io downloads, and font files from their official GitHub repos (Inter).
- Ask before launching the app or automating the GUI on their desktop. Don't close their running copy.
- Don't commit or push unless asked.
- Commit messages never mention the version change: no "and move to version 1.0.1", "Version 1.0.1 in Cargo.toml...", "bump to ..." or similar, in the title or the body. Describe what changed in the app; the tag records the version.
- `demo-images/` and `old-app/` are local only (git-ignored). Never change them, and never make the build or tests depend on them.
- The README and other docs describe the app on its own terms, without comparing it to other apps.
- Release packages: `TBCombine-1-2-2-<platform>.zip`, dashes not dots (`Win-x64`, `Win-arm64`, `macOS`; Linux is `.tar.gz`, `Linux-x64`).
- GitHub Actions: official `actions/*` steps and the tools preinstalled on the runners only (rustup, gh). No third-party actions. Same setup as LoFloccus, except: no `cargo fmt --check`, branch `main`, project at the repo root, Linux built and tested in an `almalinux:9` container.

## Layout

```
AGENTS.md  README.md  LICENSE (GPL v3)  .gitignore
.github/workflows/        ci.yml (clippy + tests on 4 platforms) and release.yml (builds all, drafts the release)
Cargo.toml                version lives here (also packaging/macos/Info.plist, by hand)
.cargo/config.toml        static C runtime on Windows, so the .exe stands alone
build.rs                  Windows icon, version and copyright details; rebuild when locales/ changes
locales/                  one file per translation (de, el, es-ES, fr, it, pt-PT): "English text": "translation"
src/main.rs               window title ("TBCombine - v" + Cargo.toml version), icon, centered; system language; graphics setup (Intel Macs); starts the update check
src/lib.rs                modules, VERSION, the translations (rust_i18n::i18n!)
src/language.rs           TRANSLATIONS, LANGUAGES (names in themselves), choosing from the system's preferred languages
src/app.rs                state, background threads, messages; no drawing
src/model.rs              Options with defaults; uses_*() say which options apply
src/layout.rs             sizes and positions only; no pixels, no UI
src/render.rs             draws a Layout into an RGBA image (full size or preview)
src/caption.rs            file names below photos, in any script
src/io.rs                 FORMATS, load, save, most_common_format
src/update.rs             check GitHub for a newer release and install it (self_update)
src/ui/mod.rs             theme and font, window frame, buttons, file dialogs, status bar, update offer, shortcuts
src/ui/options.rs         side panel sections (elegance cards)
src/ui/preview.rs         zoom, drag to pan, transparency checkerboard
src/settings.rs           tbcombine-settings.ini: where it is, portable mode, atomic writes (from LoFloccus)
src/ui/settings.rs        the settings window (logo, theme, language, settings file, updates) and the gear that opens it
src/ui/thumbnails.rs      strip at the top, drag to reorder
tests/languages.rs        every text translated, placeholders kept, language choice, every language on screen (own program: the language is global)
tests/layout.rs           canvas sizes and positions
tests/render_io.rs        pixels, formats, failures
tests/ui.rs               drives the real interface off screen (egui_kittest), in English
tests/update.rs           check and install against a fake GitHub on loopback, all three layouts; the offer and the settings in the interface
examples/combine_demo.rs  writes sample results from demo-images, to check by eye
screenshots/              README picture (TBCombine-1-0-0.png, linked by relative path)
assets/                   icon.svg is the source; the rest is generated
tools/icons/              icon generator (separate Cargo project, uses resvg)
packaging/windows/package.ps1   builds and zips (exe, LICENSE, Inter-OFL.txt); -Arch x64|arm64|all
packaging/macos/make-app.sh     .app + zip (same licence files in Resources); UNIVERSAL=1 = Apple silicon + Intel
packaging/linux/package.sh      .tar.gz: program, install.sh, desktop file, icons, licences
packaging/linux/install.sh      per-user install; finds the program next to itself (archive) or in target/release
packaging/linux/check-glibc.sh  fails if the program needs a glibc newer than 2.34; CI and Release run it
```

Stack: eframe/egui 0.38 (wgpu), egui-elegance 0.22 (library name `elegance`), image 0.25, fast_image_resize 6, cosmic-text 0.19 (captions), rfd 0.18 (dialogs), arboard 3.7 (Copy to Clipboard; the same version and features eframe uses), rust-i18n 4.2 and sys-locale 0.3 (languages), dirs 7 (settings folder), tempfile, self_update 1.4 (ureq; native-tls on Windows, rustls on macOS and Linux). Build: winresource. Update tests: flate2, sha2, tar, zip.

## Commands

```
cargo test                                   # no windows opened, loopback only
cargo test --test update -- --ignored        # installs the published release over a temp file (internet)
cargo clippy --all-targets -- -D warnings    # keep clean
cargo build --release                        # target/release/TBCombine(.exe)
cargo run --release --manifest-path tools/icons/Cargo.toml      # regenerate icons
powershell -ExecutionPolicy Bypass -File packaging\windows\package.ps1
```

- Don't run `cargo fmt`: the code uses longer lines than rustfmt's defaults, so it would rewrite every file.
- Pictures of the interface: set `TBCOMBINE_SCREENSHOTS` to an existing folder and run `cargo test --test ui -- --test-threads=1`. Without one thread, the graphics driver can crash the test process.
- A release build fails with "Access is denied" while the app is running: ask the maintainer to close it.
- Release builds use full LTO: about 4 minutes after any change, about 10 from scratch. Use `cargo test` while working. `package.ps1` has its own build folder, so it compiles everything separately.

## How it works

1. `App::add_files` decodes on up to 4 threads into `Source { name, format, pixels: RgbaImage }` and makes a thumbnail. All formats are plain RGBA from here on.
2. `layout::compute(sizes, &Options)` gives `Layout { canvas, target, items }`. The canvas label, preview and saved file all use it, so they cannot disagree.
3. `render_preview` draws the layout at the displayed zoom (at most 100% and 32 MP) on a thread. Only the latest state is rendered; changes made meanwhile accumulate (`PreviewKey`). The result is uploaded in tiles of up to 2048 px.
4. `io::save` renders at full size on a thread, writes a temporary file in the same folder, then renames it.

Threads answer through one mpsc channel, read in `App::poll`. Worker panics become error messages (`guarded`), so keep `panic = "unwind"`.

## Behaviour and decisions

**Modes:** Vertical (one column), Horizontal (one row), Grid (N columns, filled left to right, then down).

**Size:**

| Size option | Vertical | Horizontal | Grid |
|---|---|---|---|
| Custom | entered width | entered height | entered width and height |
| Maintain the original size | each keeps its size | each keeps its size | cell = largest width x largest height |
| Set to first / big / small photo size | first / largest / smallest width | the same with height | first photo's size / largest w x h / smallest w x h |

- Photos keep their true proportions and are scaled once, straight from the original to the final size. Don't round to the ratio first: it distorts small images.
- Resize ratio (1 to 100%) applies to photos only, never to margins, corner radius or caption size. It is off for "Custom".
- Photo margins appear only between photos. The outer margin goes around everything. Sizes round to the nearest pixel, at least 1.

**Fit (Grid, except original size):** Stretch; Paper Full (fill and crop, default); Image Full (show all); Image Full (No Enlargement), compared with the size after the ratio.

**Alignment:** both directions in Grid; at original size, Vertical uses only the horizontal alignment and Horizontal only the vertical one; otherwise off. With Paper Full it chooses which part survives the crop.

**File names:** off at size 0. Drawn in a strip below each photo (1.4 x the font size, rounded up, added to the canvas), never over it. Centered, shortened with an ellipsis.

**Background:** fills margins, empty cells, rounded corners and transparent pixels. "Transparent" (next to the color; `keep_png_transparency`) works only when the output format is PNG. It is the only transparency switch: the Output file card has no checkbox of its own (removed by the maintainer).

**Output format:** "Automatic" is the most common format among the photos (tie: the first one; none: PNG). In the save dialog, a supported extension wins; a name without one gets the selected format, and is refused if that file already exists.

**Saving:** JPG quality starts at 100. GIF is reduced to 256 colors and says so. JPG and GIF allow at most 65,535 px per side, WebP 16,383; the canvas limit is 512 MP. WebP is saved lossless (the image library has no lossy WebP encoder), so JPG quality does not apply and files are larger than typical WebPs. Transparency is kept only in PNG, as before.

**Copy to Clipboard:** the same pixels as Save, at full size: transparent only when the saved PNG would be. Rendered on a thread and handed to `arboard` there (Windows gets a DIB and a PNG). egui's own `copy_image` would convert on the UI thread, freezing the window on large results, and only logs failures. Status "Copied the W x H image to the clipboard"; a failure gets a notice. Save and Copy are disabled while either runs. Tests replace the clipboard with `App::set_clipboard`, so they never touch the real one.

**Loading:** the format comes from the content, not the extension. EXIF orientation is applied. Only the first frame or page is used. Unreadable files are listed in a message and the rest are kept. Decoding is limited to 1 GiB per file.

**Interface**

- Look: `egui-elegance`. `ui::install` (called from `App::new`) adds the font and sets `ThemePreference::System`; every frame `follow_system` installs `Theme::slate()` (dark) or `Theme::frost()` (light) from `ctx.theme()`, so a change of the OS mode applies live. Same shapes in both, so nothing moves. Unknown OS mode: dark. The settings' Theme (System, Light, Dark) only sets egui's `ThemePreference`; `follow_system` does the rest.
- Font: Inter Regular (SIL OFL 1.1, static `extras/ttf/Inter-Regular.ttf` from the `rsms/inter` v4.1 release, unmodified, same file as LoFloccus), `ctx.add_font` at `FontPriority::Highest`; egui's fonts stay behind it for what Inter lacks. No bold face: headings differ by size and color. Captions in saved images are separate (cosmic-text, `caption.rs`).
- Elegance widgets: Button (Add is blue, Remove/Clear all/Reset outlined, a third of the width each unless a name needs more (`share_row`); Save blue and Copy to Clipboard outlined, side by side at half the width each, or one above the other when a name doesn't fit (German, Portuguese)), SegmentedControl (mode), Select (lists), Checkbox, Slider (resize ratio), ColorPicker (swatch only, no alpha), Card (sections). Elegance has no number box or radio button: `DragValue` and `radio_value` stay stock egui in the theme's colors, as does the zoom slider (it must be logarithmic; its track is recolored or it vanishes in dark mode). The zoom's number is its own `DragValue` beside the slider (not the slider's built-in box), with "%" outside it, a fixed size (`zoom_box_size`): three of the widest digit wide, so it keeps its width from 1 to 400, and as high as egui makes it while typing (shown, the text height is rounded to whole pixels, while typing it is not, and the bar grew 0.3 px and everything in it moved; `typing_a_zoom_moves_nothing`).
- Cards shrink the theme's rows (`ROW_HEIGHT` 22, button padding 3, item spacing 4, own heading) so the panel fits a 1080p screen (window 1535x963, centered on the primary monitor with eframe's `NativeOptions::centered`). Side panel 422 wide; lists and the ratio slider are `FIELD_WIDTH` 220, so "Maintain the original size" isn't cut. Save / Export keeps `SAVE_GAP` (10) below it; the grid rows (spacing 5) gave that room back.
- Status bar: slim on purpose (about 25 px). It uses egui's default `interact_size.y` and `button_padding` and the Small text style instead of the theme's larger sizes. At its right end the settings gear (drawn, see Traps), then the update button, egui's own button in elegance's blue (`palette.accent_fill(Accent::Blue)`, white text): elegance's smallest button is 2.8 px taller and made the bar grow, pushing Save up (`tests/update.rs` checks Save does not move).
- Sections, in order: Images, General Options, Margins and background, Fit and alignment, Output file, then Save / Export with Copy to Clipboard beside it. Those two always stay visible; the options above them scroll, with a solid scroll bar.
- Options that don't apply are disabled, not hidden. Units (px, %) are beside the input boxes, not inside.
- "Reset settings" restores every option, including output format and JPG quality (whose defaults are then saved); photos and zoom stay.
- The window opens just high enough for the whole side panel, Save included (`WINDOW_SIZE` in `src/app.rs`). A test fails if options are added or removed without adjusting it.
- Only the theme, the language, the output format and the JPG quality are kept between sessions (see **Settings** below). The side panel's other options, the photos, the zoom and the window's size start afresh every time (eframe's `persistence` feature is off).
- Settings window (`ui/settings.rs`, an elegance Modal opened by the gear): the logo (icon-256.png, scaled once to the screen's pixels) and "TBCombine" centered, "Combine several images into one" below, then Theme, Language (System first, then each language named in itself; applies at once), Settings (the Portable mode checkbox; the file's path is not shown, by the maintainer's choice; "Settings are not saved." below it when there is no file to keep them in), Updates (one button: Check for Updates, or Update Now while a newer release is known; the line below says what was found), Close. Shortcuts wait while it is open; a notice opens on top of it.
- The hand cursor and drag to pan appear only when the result is larger than the preview area. The preview's scroll bars are solid like the side panel's: shown whenever the result overflows, never in Fit.
- Shortcuts: Ctrl/Cmd+S, Delete, Ctrl/Cmd+scroll.

**Settings** (`settings.rs`, `app.rs`, `ui/settings.rs`; replicated from LoFloccus, without its Qt escaping). Maintainer's choices: only the theme, the language, the output format and the JPG quality are kept; the folder is named `TBCombine`; the file is `tbcombine-settings.ini` in both places, not `settings.ini` (unlike LoFloccus), which another program in the same folder (Downloads...) could own.

- `tbcombine-settings.ini` in `%LOCALAPPDATA%\TBCombine\`, `~/Library/Preferences/TBCombine/`, `~/.config/TBCombine/` (`$XDG_CONFIG_HOME`), found with `dirs`. Section `[General]`, keys `theme` (`system`, `light`, `dark`), `language` (`system` or a code from `LANGUAGES`), `outputformat` (`automatic` or a format's extension: `jpg`, `png`, `gif`, `bmp`, `tiff`, `webp`; any case, any of its extensions), `jpgquality` (1 to 100), `portablemode` (`true` when the file is next to the program; written for whoever reads it, never trusted). Values that are not valid are ignored (the default is used) and left in the file until that setting changes. Unknown keys and sections are kept; comments are not.
- The output format and JPG quality are saved by `App::remember_output`, called every frame after the side panel: whatever changed them (the side panel, Reset settings) is saved, but not while a mouse button is down, so dragging the quality writes the file once, when it is let go.
- Portable mode: the same file next to the program, located from the exe path (`update::running_program`), never the working directory. It wins whenever it is there. macOS: next to the `.app` (inside, an update would lose it); not offered under `/Applications` or `~/Applications` (greyed, hover text). Ticking it writes the new file, then removes the old one; if that fails nothing changes and a notice says why.
- At start `main.rs` calls `App::keep_settings` before the first frame; tests make their App without it, so they never touch the real files (`Settings are not saved.`, Portable mode greyed). Nothing is written until a setting changes, then the whole file at once (temporary file, then rename).
- A file that exists but cannot be read is never overwritten: a notice says so and nothing is saved that session. A failed save gets a notice too.

**Languages** (`language.rs`, `locales/`): rust-i18n; the code says `t!("Save / Export")` in English, and that text is the key in each `locales/<language>.yml`. English has no file (a missing key shows the text itself, with `%{...}` filled in). At start `main.rs` takes the first of the system's preferred languages (sys-locale) that has a translation, by language only (pt-BR gets pt-PT, es-MX es-ES); English first wins; otherwise English. Then a language saved in the settings replaces it; System (`language=system`) keeps the system's. Tests stay in English. `tests/languages.rs` fails if a text in `t!(...)` is missing from a file, a file has one the code no longer uses, or a placeholder differs. Text may be cut off in long translations; the layout must not grow (that test checks nothing reaches further right than in English). Messages from the system (file errors, network errors) stay in the system's language.

**Updates** (`update.rs`, `app.rs`, `ui/mod.rs`, `ui/settings.rs`; same engine as LoFloccus). Maintainer's choices: always checks at every start (no setting, unlike LoFloccus's checkbox); when a newer release is found, a message ("Update available", **Update Now** / **Later**) and an **Update Now** button at the right of the status bar while it is available; no desktop notifications; **never restarts** (the images and the side panel's options live only in memory): the new version is used the next time TBCombine opens; no release signing.

- The check asks GitHub's `/releases/latest` (no drafts or pre-releases), once per start: `main.rs` calls `App::check_for_updates`, so tests make their App without it (the settings' button is then disabled). Failures are silent.
- Check for Updates in the settings runs the same check again and says the result there: the latest version, the failure, or the newer release (then no message pops up; the button becomes Update Now). A version installed in this session is not offered again.
- The message is shown once, after any other notice is dismissed (never on top of one). It is an egui modal, not a system message box: on macOS a blocking box would be the same kind of nested modal that aborted Save (see Traps).
- Install, on a thread while the app keeps working: exact version found, download checked against `SHA256SUMS.txt`, program (macOS: whole `.app`) replaced; then a notice says it will be used next time and the button goes away. A place that cannot be written, or a Mac program outside an `.app`, gets a notice and the download page in the browser. Other failures: a notice, and the button offers it again.
- **It depends on the release:** tags are the bare version, asset names are those of the packaging scripts, `SHA256SUMS.txt` is attached, and the program sits at `TBCombine.exe` / `TBCombine.app` / `TBCombine-<version>-Linux-<arch>/TBCombine` inside. Changing any of these strands installed copies. Linux arm64 has no package, so an update offered there fails with a notice.
- Releases up to 1.0.2 have no updater; the first one with it has to be downloaded by hand.
- TLS: native-tls (schannel) on Windows, so ARM64 builds no C crypto library; rustls (aws-lc, built with `cc`; bundled webpki root certificates) on macOS and Linux. macOS's native-tls would raise the minimum to 10.14 (see Traps); the maintainer chose to keep 10.13.

## Traps already hit

- egui sliders report a change if the value is rounded for display. Round it before passing it in, or the zoom slider switches Fit off.
- Scroll areas fade their edges, which falsifies the preview's colors: the fade strength is 0 there.
- The landing bar for reordering is clamped to the visible strip; at the first position it was cut off. The target is computed from the pointer across the whole strip, not per thumbnail.
- The bundled caption font is light, and asking the system for light fonts gives poor matches (a Japanese font lacking Chinese characters, clipped Hindi). Names it doesn't fully cover are laid out again at regular weight.
- The first caption takes about a second, while installed fonts are listed.
- Lists, number fields, sliders and color pickers need `labelled_by`, for accessibility and for the tests. Elegance's Select without `.label()` has no name of its own.
- An open (or pressed) elegance Select has a 1.5 px border instead of 1, and egui 0.38 takes the border's width back from the padding in whole pixels (2), so every list was 1 px shorter while open and the rows below it jumped. `ui::steady_select` raises the minimum height to the closed height; call it before adding a new Select. `tests/ui.rs` checks that lists keep their size when opened.
- egui's own `Modal` (the update offer, notices) uses the popup frame, whose margin is the theme's 6 px menu margin, so the text touched the border. They use `ui::dialog_frame` (the settings window's 18 px card padding); a new egui `Modal` should too.
- The root `Ui` copies its style before the app code runs, so after installing a theme `ui()` calls `ui.set_style(ctx.global_style())`; without it a mode change shows one stale frame.
- egui_kittest forces dark mode after `App::new`; the theme test sets `ThemePreference::System` again and simulates the OS with `harness.input_mut().system_theme`. Tests open the harness at `WINDOW_SIZE`, so lists are on screen to click.
- Save's height is read from the previous frame (egui temp memory) to size the scroll area above it.
- The preview's filler (which centers the result) is sized inside the scroll area from `ui.available_size()`. Sized from outside, it overflowed once a solid bar appeared, and the bar never went away.
- macOS 10.14 (Mac Pro 5,1, HD 7950): 1.0.0 did not start (fixed in 1.0.1; the 1.0.0 draft release was never published), "Library not loaded: UniformTypeIdentifiers.framework" (macOS 11+). rfd 0.18 uses `UTType` for the Save dialog's file types (the Open dialog uses the old API). Fix: `build.rs` weak-links the framework (`-Wl,-weak_framework,UniformTypeIdentifiers`), and `ui::save_filters_work` leaves the Save dialog without a filter when the `UTType` class is missing (objc2 lookup). `packaging/macos/check-links.sh` fails if the framework is linked as required; `make-app.sh` and the macOS CI job run it. The Intel half of the release targets 10.13 (`MACOSX_DEPLOYMENT_TARGET`).
- macOS file dialogs must not block (1.0.1 aborted on Save when the tester picked a folder with Default Folder X). A blocking rfd dialog runs `runModal` inside winit's event handler; winit queues events that arrive meanwhile (`CFRunLoopPerformBlock`, default mode), and anything that runs the default mode during the modal (Default Folder X, drag tracking) runs them, so winit panics ("tried to handle event while another event is currently being handled") inside an Objective-C block and the app aborts. On macOS, `ui::FileDialog` is `rfd::AsyncFileDialog`: the panel is a sheet, the app keeps running, and `poll_dialog` acts on the answer in a later frame (`App::dialog`, woken by a repaint). Elsewhere it is the blocking `rfd::FileDialog`, whose answer is ready at once, through the same code.
- native-tls on macOS (security-framework 3.7) always calls `SecTrustEvaluateWithError`, which exists from macOS 10.14. Rust links it as required, so on 10.13 the app would not start at all ("Symbol not found"), like 1.0.0 on 10.14. Hence rustls on macOS. Anything new that links Apple APIs can do this; check its minimum before adding it.
- Older Intel Mac graphics (tester: Mac mini 2014, Intel HD 5000, macOS 12.7.6): up to 1.0.3 the window never opened. `MTLCompilerService` aborted (`reportUnsupportedMaxWorkGroupSizeMetadataError`) on the two compute shaders wgpu 30 builds at start to check indirect drawing (`InstanceFlags::VALIDATION_INDIRECT_CALL`, on in egui's release setup): naga marks every compute shader `[[max_total_threads_per_threadgroup(N)]]`, and Haswell's Metal compiler fails on that whatever N is (upstream wgpu #10731, #5827). `main.rs` (`wgpu_options`) leaves the flag out on Intel Macs (`target_os = "macos"`, `target_arch = "x86_64"`); TBCombine draws nothing indirectly. egui itself uses no compute shaders; adding one would bring the crash back on those Macs.
- `self_update`'s `Update::is_update_available` reads the whole release list, pre-releases included; `check` calls `get_latest_release` instead.
- `self_update`'s `rustls` feature builds aws-lc (C), so Windows uses native-tls instead.
- A Linux program needs the glibc of the system it was built on, or a newer one. 1.0.0 to 1.0.3 were built against glibc 2.44 and fail at once on older systems ("version `GLIBC_2.44' not found"), which is nearly all of them. Hence the `almalinux:9` container and `check-glibc.sh`. Don't move to a newer image or a `latest` tag without choosing which systems to drop. A static musl build is no way out: winit and wgpu load the system's graphics and window libraries at run time.
- Icons: every size is rendered from the SVG. Transparent pixels take the nearest color, so scaling leaves no dark rim.
- `t!` expands to `crate::_rust_i18n_t!`, so it works only inside the library, which calls `i18n!`; `main.rs` and the tests call `language::` functions instead. rust-i18n does not tell Cargo about the files, hence `rerun-if-changed=locales` in `build.rs`. Texts must be plain literals in `t!(...)` for the test to find them.
- The language is one global setting, so the tests that show it run in their own program, one at a time (`ONE_AT_A_TIME`), and set English back.
- Elegance buttons never wrap or shorten their text: they grow, and a row wider than the side panel pushed the whole panel out of the window. Hence `share_row`, the stacking of Save and Copy, and `field_width` for lists.
- In a `Grid`'s last column `ui.available_width()` already leaves out the grid's spacing; measuring to the region's right edge instead widened the card by 8 px per row.
- `ui.with_layout(left_to_right(...))` makes a row as high as all the room left (Save and Copy sat in the middle of the panel); `ui.horizontal` and `ui.vertical` don't.
- Elegance's icon glyphs (`glyphs::SETTINGS`...) are private-use characters, and egui 0.38's own "egui-icons" font, ahead of elegance's in the list, draws something else for them. egui 0.38 has no emoji font either (U+2699 ⚙ panics in tests: no glyph), so the gear is painted.

## Later: reducing memory use

Postponed by the maintainer; nothing chosen yet, so ask first. Every photo stays in memory uncompressed (46 MB for 12 MP, so about 4.5 GB for 100).

| Option | 100 photos of 12 MP | Downsides |
|---|---|---|
| A. Don't store transparency for opaque photos | about 3.4 GB | small saving |
| B. Keep a 1600 px copy; reread the file when saving | about 0.7 GB | fails if the file moved; slower saving; soft when zoomed in |
| C. Like B, but keep the compressed file in memory | about 0.7 GB + file sizes | slower saving; soft when zoomed in |
| D. Full size up to a limit (such as 1 GB), then B or C | the limit + B or C | two behaviours to build and test |

Recommended: C with "sharp zoom", which loads the originals of the visible photos when zoomed in past the copy's detail, then releases them. Saved files keep full quality in every option. Measured: decoding 12 MP about 0.07 s, making the copy about 0.06 s, copy 7.3 MB.

Separately, saving needs 4 bytes per canvas pixel, plus 3 without transparency (about 3.5 GB at 512 MP). Writing in strips could reduce it.

## Not verified / open

- macOS and Linux: the code compiles and all tests pass in CI (first run 2026-12-21, commit `808d5b8`: Windows x64 17 min, Windows ARM64 10, macOS arm64 9, Linux 10; the UI tests work on the GPU-less runners). The app itself has never been run on a Mac or a Linux desktop.
- `release.yml` ran for the tag `1.0.0` (2026-12-21) and worked: every job passed (macOS universal 11.5 min, the slowest) and it created a draft release "TBCombine 1.0.0" with the four packages and `SHA256SUMS.txt`. Still untested: the packages on a real Mac (the Intel half of the universal app is cross-compiled and never run) and on a Linux desktop.
- Releasing: set the version (Cargo.toml, Info.plist), push, then `git tag X.Y.Z && git push origin X.Y.Z` (just the number, no `v`; only such tags start the release). The tag must match both versions or the run stops. The release is a **draft** with `SHA256SUMS.txt`; publish it by hand. "Run workflow" on the Release page only builds (packages under the run's Artifacts, wrapped in a zip by GitHub).
- Windows ARM64: built only by the `windows-11-arm` runner (CI and Release), never locally. Its runner image has an older Rust than `rust-version`, so every job installs current stable. Locally it would need `rustup target add aarch64-pc-windows-msvc` and the VS "MSVC ARM64 build tools".
- Linux packages are built in an `almalinux:9` container (glibc 2.34, supported until 2032), so they start on Ubuntu 22.04, Debian 12, RHEL 9 and newer. Not yet run there.
- Dropping files may not work on Linux under Wayland; Add is the fallback.
- Settings file and portable mode: checked by tests (temporary folders) only, never in the running app; the real folders on macOS and Linux, and the Applications rule, have not been seen on those systems.
- Older Intel Mac graphics (see Traps): the fix in `wgpu_options` has not been run on such a Mac. CI's macOS runner is Apple silicon, so there the Intel branch is only compiled, never run.
- Not tested automatically: dropping from Explorer, the Add and Save dialogs, and the system clipboard. Copy to Clipboard has not been tried on macOS or Linux (arboard from a background thread; on X11 the copy lasts while TBCombine runs, longer only with a clipboard manager).
- Updating: the check, download and install were run against the real 1.0.2 release on Windows x64 (into a temp file, `--ignored` test, 2026-12-22). The fake-GitHub tests cover all three package layouts on Windows, and run on each CI platform. Not seen in the running app on any OS: the message, the button, an install over the real program. The settings window and the languages are checked off screen only (tests and their screenshots). The Intel half of the Mac app builds aws-lc cross-compiled, only in the release workflow.
- Embedded color profiles are ignored and not written, so wide-gamut photos may look different. 16-bit images are reduced to 8 bits.
- Japanese names can mix two font weights on a non-Japanese Windows. Arabic and Hebrew names run right to left, so the extension appears on the left.
- The exe is unsigned (SmartScreen warning).
