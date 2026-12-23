//! The preview column: what is under the cursor, shown without opening it.
//!
//! A folder is listed, a text file shows its first lines, numbered and
//! coloured as bat would colour them, and images and PDF pages are drawn.
//! Anything else gets a card with what the listing already knows about it.
//! Only local regular files are read. No file is launched or mounted.
//!
//! A single step of the cursor is previewed as soon as the frame that shows
//! the step is out. While a key is held the cursor moves faster than previews
//! can be drawn, so one is asked for only once it has rested for a moment. An
//! answer for a file the cursor has left is dropped.
//!
//! Colouring and laying out a long text takes several frames, so the lines
//! that fit the column come first and the others follow.

mod pdf;

use crate::view::{
    FileItem, Style,
    listing::{Listing, ListingCache},
    mini::{self, MiniColumn},
};
use gtk::{gdk, gdk_pixbuf, gio, glib, pango, prelude::*};
use std::{
    cell::{Cell, RefCell},
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
use trek_core::{
    format,
    highlight::{self, Highlighter},
    sort::SortSpec,
};
use trek_fs::{folder::Options, meta::FileMeta};

/// Steps of the cursor closer together than this are a held key; the cursor
/// then has to rest this long on a file before it is previewed.
const REST: Duration = Duration::from_millis(70);
/// How long the last preview stays while a text file is read, before the
/// file's card takes its place. A local disk answers well within this.
const CARD_AFTER: Duration = Duration::from_millis(100);
/// How much of a text file is read.
const TEXT_BYTES: u64 = 64 * 1024;
/// How many lines are coloured between two looks at whether they are still
/// wanted.
const TEXT_PART: usize = 32;
const TEXT_LINES: usize = 400;
const TEXT_COLUMNS: usize = 300;
/// Images and PDFs larger than this get a card instead.
const PREVIEW_BYTES: u64 = 64 * 1024 * 1024;
/// The longest side an image is decoded to.
const IMAGE_PIXELS: i32 = 1280;

const EMPTY: &str = "empty";
const FOLDER: &str = "folder";
const TEXT: &str = "text";
const IMAGE: &str = "image";
const INFO: &str = "info";

/// Content types that are text without descending from `text/plain`.
const TEXT_TYPES: &[&str] = &[
    "application/json",
    "application/xml",
    "application/toml",
    "application/yaml",
    "application/x-yaml",
    "application/javascript",
    "application/x-shellscript",
    "application/x-desktop",
    "application/x-zerosize",
    "application/sql",
    "application/x-perl",
    "application/x-php",
    "application/x-ruby",
    "application/x-wine-extension-ini",
];

fn is_text(content_type: &str) -> bool {
    gio::content_type_is_a(content_type, "text/plain") || TEXT_TYPES.contains(&content_type)
}

/// Decoded pixels, in a form that can leave the worker thread.
struct Pixels {
    bytes: glib::Bytes,
    width: i32,
    height: i32,
    stride: usize,
    alpha: bool,
}

fn decode(path: &std::path::Path) -> Option<Pixels> {
    let (_, width, height) = gdk_pixbuf::Pixbuf::file_info(path)?;
    let pixbuf = if width > IMAGE_PIXELS || height > IMAGE_PIXELS {
        gdk_pixbuf::Pixbuf::from_file_at_scale(path, IMAGE_PIXELS, IMAGE_PIXELS, true).ok()?
    } else {
        gdk_pixbuf::Pixbuf::from_file(path).ok()?
    };
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    Some(Pixels {
        bytes: pixbuf.read_pixel_bytes(),
        width: pixbuf.width(),
        height: pixbuf.height(),
        stride: pixbuf.rowstride() as usize,
        alpha: pixbuf.has_alpha(),
    })
}

/// What the text page shows: line numbers, and the text as plain text or,
/// when a grammar knows the file, as markup.
struct Shown {
    gutter: String,
    text: String,
    markup: Option<String>,
}

/// The first bytes of a file.
fn start_of(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(TEXT_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The first `lines` lines of `text` with their newlines, and the rest.
fn split_lines(text: &str, lines: usize) -> (&str, &str) {
    let end = text
        .match_indices('\n')
        .nth(lines.saturating_sub(1))
        .map_or(text.len(), |(at, _)| at + 1);
    text.split_at(end)
}

/// Passes what to show of the text in `bytes`, from a file called `name`, to
/// `show`: its first `fit` lines, then, if there are more, all of it. Nothing
/// when it is not text. Stops once `show` returns false or `wanted` does.
/// Runs on a worker thread.
fn show_text(
    name: &str,
    bytes: &[u8],
    dark: bool,
    fit: usize,
    wanted: impl Fn() -> bool,
    mut show: impl FnMut(Shown) -> bool,
) {
    let Some(mut text) = text_of(bytes) else {
        return;
    };
    // Every line ends in a newline; the last one would show as one more line.
    text.pop();
    let gutter = highlight::gutter(text.split('\n').count());
    let (head, mut rest) = split_lines(&text, fit.max(1));
    let first_line = text.lines().next().unwrap_or_default();
    let mut highlighter = Highlighter::new(name, first_line, dark);
    let mut markup = highlighter.as_mut().map(|lines| lines.markup(head));
    if !rest.is_empty() {
        // The numbers keep the width they have in the whole gutter, so that
        // the text does not move sideways when the rest arrives.
        let first = Shown {
            gutter: split_lines(&gutter, fit.max(1)).0.to_owned(),
            text: head.to_owned(),
            markup: markup.clone(),
        };
        if !show(first) {
            return;
        }
    }
    if let (Some(lines), Some(markup)) = (&mut highlighter, &mut markup) {
        while !rest.is_empty() {
            if !wanted() {
                return;
            }
            let (part, after) = split_lines(rest, TEXT_PART);
            markup.push_str(&lines.markup(part));
            rest = after;
        }
    }
    show(Shown {
        gutter,
        text,
        markup,
    });
}

/// Whether `widget`'s text is light, that is, its background dark.
fn on_dark(widget: &impl IsA<gtk::Widget>) -> bool {
    let color = widget.color();
    0.2126 * color.red() + 0.7152 * color.green() + 0.0722 * color.blue() > 0.5
}

/// The first lines of `bytes` as text, or `None` when it is not text.
fn text_of(bytes: &[u8]) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut shown = String::new();
    for line in text.lines().take(TEXT_LINES) {
        // A minified file is one line of megabytes.
        shown.extend(line.chars().take(TEXT_COLUMNS));
        shown.push('\n');
    }
    Some(shown)
}

/// Runs `run` once the next frame has been handed to the compositor.
fn after_frame(clock: &gdk::FrameClock, run: impl FnOnce() + 'static) {
    let handler = Rc::new(Cell::new(None));
    let run = Cell::new(Some(run));
    let own = handler.clone();
    handler.set(Some(clock.connect_after_paint(move |clock| {
        if let Some(run) = run.take() {
            // GDK sends the frame off when it is back in the main loop.
            glib::spawn_future_local(async move { run() });
        }
        if let Some(handler) = own.take() {
            clock.disconnect(handler);
        }
    })));
    // There may be nothing to draw, and then no frame would come.
    clock.request_phase(gdk::FrameClockPhase::AFTER_PAINT);
}

struct Inner {
    stack: gtk::Stack,
    folder: MiniColumn,
    gutter: gtk::Label,
    text: gtk::Label,
    text_scroller: gtk::ScrolledWindow,
    picture: gtk::Picture,
    page_label: gtk::Label,
    /// The PDF and page currently on display, if any.
    pdf: RefCell<Option<(PathBuf, i32)>>,
    info_icon: gtk::Image,
    info_name: gtk::Label,
    info_lines: gtk::Label,
    /// URI, modification time and size of what is shown or being loaded.
    shown: RefCell<Option<(String, i64, u64)>>,
    generation: Cell<u64>,
    rest: RefCell<Option<glib::SourceId>>,
    /// When the cursor last moved to another file.
    moved: Cell<Option<Instant>>,
    /// The text or PDF page being loaded.
    loading: RefCell<Option<glib::JoinHandle<()>>>,
    si_unit: Cell<bool>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(loading) = self.loading.take() {
            loading.abort();
        }
    }
}

/// The preview column. Clones share the same column.
#[derive(Clone)]
pub struct Preview(Rc<Inner>);

impl Preview {
    pub fn new(style: Style, sort: SortSpec, show_hidden: bool, cache: Rc<ListingCache>) -> Self {
        let folder = MiniColumn::new(style, sort, show_hidden, cache, false);
        // The grammars load once, away from the first preview.
        static WARM_UP: std::sync::Once = std::sync::Once::new();
        WARM_UP.call_once(|| {
            std::thread::spawn(highlight::warm_up);
        });
        let gutter = gtk::Label::new(None);
        gutter.set_xalign(1.0);
        gutter.set_yalign(0.0);
        gutter.add_css_class("preview-gutter");
        let text = gtk::Label::new(None);
        text.set_xalign(0.0);
        text.set_yalign(0.0);
        text.set_hexpand(true);
        text.add_css_class("preview-text");
        let lines = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        lines.append(&gutter);
        lines.append(&text);
        let text_scroller = gtk::ScrolledWindow::new();
        text_scroller.set_child(Some(&lines));
        let picture = gtk::Picture::new();
        picture.set_can_shrink(true);
        picture.set_content_fit(gtk::ContentFit::ScaleDown);
        picture.set_vexpand(true);
        let page_label = gtk::Label::new(None);
        page_label.add_css_class("dim-label");
        page_label.set_margin_top(8);
        page_label.set_margin_bottom(8);
        page_label.set_visible(false);
        let image = gtk::Box::new(gtk::Orientation::Vertical, 0);
        image.append(&picture);
        image.append(&page_label);
        let info_icon = gtk::Image::new();
        info_icon.set_pixel_size(96);
        let info_name = gtk::Label::new(None);
        info_name.add_css_class("heading");
        info_name.set_wrap(true);
        info_name.set_wrap_mode(pango::WrapMode::WordChar);
        info_name.set_justify(gtk::Justification::Center);
        info_name.set_max_width_chars(30);
        let info_lines = gtk::Label::new(None);
        info_lines.set_justify(gtk::Justification::Center);
        info_lines.set_wrap(true);
        info_lines.set_wrap_mode(pango::WrapMode::WordChar);
        info_lines.set_max_width_chars(34);
        info_lines.add_css_class("line-detail");
        let info = gtk::Box::new(gtk::Orientation::Vertical, 10);
        info.add_css_class("preview-info");
        info.set_valign(gtk::Align::Center);
        info.append(&info_icon);
        info.append(&info_name);
        info.append(&info_lines);
        // Scrolled, so that the card's height is not the window's minimum.
        let info_scroller = gtk::ScrolledWindow::new();
        info_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        info_scroller.set_child(Some(&info));

        let stack = gtk::Stack::new();
        stack.set_hexpand(true);
        stack.set_vexpand(true);
        stack.add_css_class("preview");
        stack.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some(EMPTY));
        stack.add_named(folder.widget(), Some(FOLDER));
        stack.add_named(&text_scroller, Some(TEXT));
        stack.add_named(&image, Some(IMAGE));
        stack.add_named(&info_scroller, Some(INFO));
        Self(Rc::new(Inner {
            stack,
            folder,
            gutter,
            text,
            text_scroller,
            picture,
            page_label,
            pdf: RefCell::default(),
            info_icon,
            info_name,
            info_lines,
            shown: RefCell::default(),
            generation: Cell::new(0),
            rest: RefCell::default(),
            moved: Cell::new(None),
            loading: RefCell::default(),
            si_unit: Cell::new(style.si_unit),
        }))
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.0.stack
    }

    /// The folder listing inside the preview, for its click handler and for
    /// following the tab's sort order.
    pub fn folder(&self) -> &MiniColumn {
        &self.0.folder
    }

    /// What is on show, for agent checks.
    pub fn debug_state(&self) -> String {
        let page = self.0.stack.visible_child_name().unwrap_or_default();
        let of = self
            .0
            .shown
            .borrow()
            .as_ref()
            .map(|(uri, _, _)| uri.rsplit('/').next().unwrap_or_default().to_owned())
            .unwrap_or_default();
        if let Some((_, number)) = self.0.pdf.borrow().as_ref() {
            return format!("pdf:{of} page={number}");
        }
        format!("{page}:{of}")
    }

    /// Drops whatever is being waited for or loaded; returns the generation
    /// that starts here.
    fn supersede(&self) -> u64 {
        let inner = &self.0;
        if let Some(timer) = inner.rest.take() {
            timer.remove();
        }
        if let Some(loading) = inner.loading.take() {
            loading.abort();
        }
        inner.pdf.take();
        inner.generation.set(inner.generation.get() + 1);
        inner.generation.get()
    }

    /// Turns to a page other than the folder's, whose listing is let go.
    fn turn_to(&self, page: &str) {
        self.0.folder.clear();
        self.0.stack.set_visible_child_name(page);
    }

    /// Shows nothing and forgets what was shown.
    pub fn clear(&self) {
        let inner = &self.0;
        self.supersede();
        inner.shown.replace(None);
        inner.picture.set_paintable(gdk::Paintable::NONE);
        inner.text.set_text("");
        inner.gutter.set_text("");
        self.turn_to(EMPTY);
    }

    /// Gives up the folder previewed if it is `uri`, for the files column,
    /// which is about to show that folder. The preview is then of nothing.
    pub fn yield_listing(&self, uri: &str) -> Option<Listing> {
        let listing = self.0.folder.yield_listing(uri)?;
        self.supersede();
        self.0.shown.replace(None);
        Some(listing)
    }

    /// Previews `item`: right after the frame that moves the cursor to it,
    /// or, while a key is held, once the cursor has rested on it. A folder
    /// the tab still has the listing of never waits.
    pub fn show(&self, item: Option<&FileItem>, options: Options) {
        let inner = &self.0;
        let Some(item) = item else {
            self.clear();
            return;
        };
        let meta = item.meta();
        let key = (meta.uri.clone(), meta.mtime, meta.size);
        if inner.shown.borrow().as_ref() == Some(&key) {
            return;
        }
        inner.shown.replace(Some(key));
        let generation = self.supersede();
        let now = Instant::now();
        let held = inner
            .moved
            .replace(Some(now))
            .is_some_and(|last| now.duration_since(last) < REST);
        let kept =
            meta.file_type == gio::FileType::Directory && inner.folder.is_kept(&meta.uri, options);
        let item = item.clone();
        let weak = Rc::downgrade(&self.0);
        let load = move || {
            let Some(this) = weak.upgrade().map(Self) else {
                return;
            };
            if this.0.generation.get() == generation {
                // A file listed by name may not have been read yet, and
                // what is previewed goes by its type.
                item.settle_type();
                let meta = item.meta().clone();
                this.load(meta, item.icon(), options, generation);
            }
        };
        match inner.stack.frame_clock() {
            Some(clock) if kept || !held => after_frame(&clock, load),
            _ => {
                let weak = Rc::downgrade(&self.0);
                let timer = glib::timeout_add_local_once(REST, move || {
                    if let Some(inner) = weak.upgrade() {
                        inner.rest.replace(None);
                    }
                    load();
                });
                inner.rest.replace(Some(timer));
            }
        }
    }

    fn load(&self, meta: FileMeta, icon: gio::Icon, options: Options, generation: u64) {
        let inner = &self.0;
        let file = gio::File::for_uri(&meta.uri);
        let local = file.is_native();
        let in_trash = meta.uri.starts_with("trash://");
        if meta.file_type == gio::FileType::Directory && (local || in_trash) {
            // A trashed folder is listed through its own URI; a link to a
            // folder through the link, as entering it would.
            inner.folder.show(&meta.uri, None, options);
            inner.stack.set_visible_child_name(FOLDER);
            return;
        }
        let path = file
            .path()
            .filter(|_| local && meta.file_type == gio::FileType::Regular);
        if let Some(path) = &path
            && is_text(&meta.content_type)
            && meta.size > 0
        {
            self.load_text(path.clone(), meta, icon);
            return;
        }
        self.show_info(&meta, &icon);
        let Some(path) = path else {
            return;
        };
        if meta.size == 0 || meta.size > PREVIEW_BYTES {
            return;
        }
        if gio::content_type_is_a(&meta.content_type, "application/pdf") {
            self.load_pdf(path, 1);
        } else if meta.content_type.starts_with("image/") {
            let weak = Rc::downgrade(&self.0);
            glib::spawn_future_local(async move {
                let pixels = gio::spawn_blocking(move || decode(&path)).await;
                let Some(inner) = weak.upgrade() else { return };
                if inner.generation.get() != generation {
                    return;
                }
                if let Ok(Some(pixels)) = pixels {
                    let texture = gdk::MemoryTexture::new(
                        pixels.width,
                        pixels.height,
                        if pixels.alpha {
                            gdk::MemoryFormat::R8g8b8a8
                        } else {
                            gdk::MemoryFormat::R8g8b8
                        },
                        &pixels.bytes,
                        pixels.stride,
                    );
                    inner.page_label.set_visible(false);
                    inner.picture.set_paintable(Some(&texture));
                    inner.stack.set_visible_child_name(IMAGE);
                }
            });
        }
    }

    /// Leave the card or the previous page in place if rendering fails,
    /// including when stepping past the last page.
    fn load_pdf(&self, path: PathBuf, page: i32) {
        let weak = Rc::downgrade(&self.0);
        let loading = glib::spawn_future_local(async move {
            let texture = pdf::render(&path, page).await;
            let Some(inner) = weak.upgrade() else { return };
            inner.loading.take();
            if let Some(texture) = texture {
                inner.pdf.replace(Some((path, page)));
                inner.page_label.set_text(&format!("Page {page}"));
                inner.page_label.set_visible(true);
                inner.picture.set_paintable(Some(&texture));
                inner.stack.set_visible_child_name(IMAGE);
            }
        });
        self.0.loading.replace(Some(loading));
    }

    /// Shows the text file at `path`. What was on show stays until its first
    /// lines are ready, so that the card does not flash up between two files.
    fn load_text(&self, path: PathBuf, meta: FileMeta, icon: gio::Icon) {
        let inner = &self.0;
        let dark = on_dark(&inner.text);
        let (_, line) = inner.text.create_pango_layout(Some("0")).pixel_size();
        // One line may be cut off at the bottom; one more is for the padding.
        let fit = (inner.stack.height() / line.max(1)) as usize + 2;
        let (sender, receiver) = async_channel::bounded(2);
        drop(gio::spawn_blocking(move || {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if let Some(bytes) = start_of(&path) {
                // The channel closes when another file is previewed.
                let wanted = || !sender.is_closed();
                show_text(&name, &bytes, dark, fit, wanted, |shown| {
                    sender.send_blocking(shown).is_ok()
                });
            }
        }));
        let weak = Rc::downgrade(&self.0);
        let card = move || {
            if let Some(this) = weak.upgrade().map(Self) {
                this.show_info(&meta, &icon);
            }
        };
        let weak = Rc::downgrade(&self.0);
        let loading = glib::spawn_future_local(async move {
            let first = match glib::future_with_timeout(CARD_AFTER, receiver.recv()).await {
                Ok(first) => first,
                Err(_) => {
                    card();
                    receiver.recv().await
                }
            };
            let Ok(first) = first else {
                card();
                return;
            };
            let Some(this) = weak.upgrade().map(Self) else {
                return;
            };
            this.set_text(&first);
            this.0.text_scroller.vadjustment().set_value(0.0);
            this.0.text_scroller.hadjustment().set_value(0.0);
            this.turn_to(TEXT);
            drop(this);
            if let Ok(whole) = receiver.recv().await
                && let Some(this) = weak.upgrade().map(Self)
            {
                this.set_text(&whole);
            }
        });
        inner.loading.replace(Some(loading));
    }

    fn set_text(&self, shown: &Shown) {
        match &shown.markup {
            Some(markup) => self.0.text.set_markup(markup),
            None => self.0.text.set_text(&shown.text),
        }
        self.0.gutter.set_text(&shown.gutter);
    }

    /// The card every file gets, and the only preview of one that is not
    /// read: what the listing already knows.
    fn show_info(&self, meta: &FileMeta, icon: &gio::Icon) {
        let inner = &self.0;
        inner.info_icon.set_from_gicon(icon);
        inner.info_name.set_text(&meta.display_name);
        let mut lines = vec![meta.description.to_string()];
        if meta.file_type != gio::FileType::Directory {
            lines.push(format::size(meta.size, inner.si_unit.get()));
        }
        if let Some(modified) = glib::DateTime::from_unix_local(meta.mtime)
            .ok()
            .filter(|_| meta.mtime > 0)
            .and_then(|time| time.format("%Y-%m-%d %H:%M").ok())
        {
            lines.push(format!("Modified {modified}"));
        }
        let mut owner = format::permissions(meta.mode);
        if !meta.owner.is_empty() {
            owner.push_str(&format!("  {}:{}", meta.owner, meta.group));
        }
        lines.push(owner);
        if let Some(target) = meta.symlink_target.as_deref().filter(|_| meta.symlink) {
            lines.push(format!("→ {}", target.display()));
        }
        lines.retain(|line| !line.is_empty());
        inner.info_lines.set_text(&lines.join("\n"));
        self.turn_to(INFO);
    }

    /// `J` and `K` scroll by `lines` lines or turn one PDF page.
    pub fn seek(&self, lines: i32) {
        let inner = &self.0;
        match inner.stack.visible_child_name().as_deref() {
            Some(FOLDER) => inner.folder.scroll_by(lines),
            Some(TEXT) => mini::scroll_lines(&inner.text_scroller, lines),
            Some(IMAGE) if inner.loading.borrow().is_none() => {
                if let Some((path, page)) = inner.pdf.borrow().as_ref()
                    && let Some(next) = page.checked_add(lines.signum())
                    && next > 0
                {
                    self.load_pdf(path.clone(), next);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(name: &str, bytes: &[u8], fit: usize) -> Vec<Shown> {
        let mut parts = Vec::new();
        show_text(
            name,
            bytes,
            true,
            fit,
            || true,
            |shown| {
                parts.push(shown);
                true
            },
        );
        parts
    }

    #[test]
    fn text_is_cut_to_what_a_column_can_show() {
        assert_eq!(text_of(b"one\ntwo\n").as_deref(), Some("one\ntwo\n"));
        assert_eq!(text_of(b"\x7fELF\0\0").as_deref(), None);
        let long = "x".repeat(TEXT_COLUMNS * 3);
        assert_eq!(
            text_of(long.as_bytes()).map(|text| text.chars().count()),
            Some(TEXT_COLUMNS + 1)
        );
        let many = "line\n".repeat(TEXT_LINES * 2);
        assert_eq!(
            text_of(many.as_bytes()).map(|text| text.lines().count()),
            Some(TEXT_LINES)
        );
        // Bytes that are not UTF-8 are shown as best they can be.
        assert!(text_of(b"caf\xe9\n").is_some());
    }

    #[test]
    fn every_line_shown_has_a_number() {
        let plain = parts("notes.txt", b"one\n\nthree\n", 10);
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].text, "one\n\nthree");
        assert_eq!(plain[0].gutter, "1\n2\n3");
        assert!(plain[0].markup.is_none());
        let code = parts("main.rs", b"fn main() {}", 10);
        assert_eq!(code[0].gutter, "1");
        assert!(code[0].markup.is_some());
        assert!(parts("main.rs", b"\x7fELF\0", 10).is_empty());
    }

    #[test]
    fn a_long_text_comes_in_two_parts() {
        let code = "let x = 1;\n".repeat(100);
        let parts = parts("main.rs", code.as_bytes(), 20);
        let [first, whole] = &parts[..] else {
            panic!("{} parts", parts.len());
        };
        assert_eq!(first.text.lines().count(), 20);
        assert_eq!(first.gutter.lines().count(), 20);
        assert_eq!(first.gutter.lines().next(), Some("  1"));
        assert_eq!(whole.text.lines().count(), 100);
        assert_eq!(whole.gutter.lines().count(), 100);
        let (first, whole) = (first.markup.as_ref(), whole.markup.as_ref());
        assert!(
            whole
                .expect("coloured")
                .starts_with(first.expect("coloured"))
        );
    }

    #[test]
    fn a_text_no_longer_wanted_is_not_finished() {
        let code = "let x = 1;\n".repeat(100);
        let mut shown = 0;
        let count = |_| {
            shown += 1;
            true
        };
        show_text("main.rs", code.as_bytes(), true, 20, || false, count);
        assert_eq!(shown, 1);
    }
}
