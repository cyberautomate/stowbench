//! The guide, built into the app so that it opens without the internet. Its
//! pages are the Markdown files in `docs/guide`, shown with a small reader
//! that knows the few kinds of text they use.

use std::collections::HashMap;

use eframe::egui::{self, RichText};

use crate::text;

/// The pages of the guide, in order, by their file name.
pub const PAGES: &[(&str, &str)] = &[
    ("README.md", include_str!("../../../docs/guide/README.md")),
    (
        "01-getting-started.md",
        include_str!("../../../docs/guide/01-getting-started.md"),
    ),
    (
        "02-open-and-view.md",
        include_str!("../../../docs/guide/02-open-and-view.md"),
    ),
    (
        "03-save-a-copy.md",
        include_str!("../../../docs/guide/03-save-a-copy.md"),
    ),
    (
        "04-resize.md",
        include_str!("../../../docs/guide/04-resize.md"),
    ),
    (
        "05-check-and-repair.md",
        include_str!("../../../docs/guide/05-check-and-repair.md"),
    ),
    (
        "06-rebuild.md",
        include_str!("../../../docs/guide/06-rebuild.md"),
    ),
    (
        "07-simplify.md",
        include_str!("../../../docs/guide/07-simplify.md"),
    ),
    (
        "08-paint.md",
        include_str!("../../../docs/guide/08-paint.md"),
    ),
    ("09-cut.md", include_str!("../../../docs/guide/09-cut.md")),
    (
        "10-split-by-color.md",
        include_str!("../../../docs/guide/10-split-by-color.md"),
    ),
    (
        "11-connectors.md",
        include_str!("../../../docs/guide/11-connectors.md"),
    ),
    (
        "12-fit-to-printer.md",
        include_str!("../../../docs/guide/12-fit-to-printer.md"),
    ),
    (
        "13-arrange.md",
        include_str!("../../../docs/guide/13-arrange.md"),
    ),
    (
        "14-add-text.md",
        include_str!("../../../docs/guide/14-add-text.md"),
    ),
    (
        "15-add-shapes.md",
        include_str!("../../../docs/guide/15-add-shapes.md"),
    ),
    (
        "16-cut-holes.md",
        include_str!("../../../docs/guide/16-cut-holes.md"),
    ),
    (
        "17-worked-example.md",
        include_str!("../../../docs/guide/17-worked-example.md"),
    ),
    (
        "18-messages.md",
        include_str!("../../../docs/guide/18-messages.md"),
    ),
];

/// The pictures of the guide, by the path the pages use.
pub const PICTURES: &[(&str, &[u8])] = &[
    (
        "pictures/connectors.png",
        include_bytes!("../../../docs/guide/pictures/connectors.png"),
    ),
    (
        "pictures/cut.png",
        include_bytes!("../../../docs/guide/pictures/cut.png"),
    ),
    (
        "pictures/example-pieces.png",
        include_bytes!("../../../docs/guide/pictures/example-pieces.png"),
    ),
    (
        "pictures/fit-to-printer.png",
        include_bytes!("../../../docs/guide/pictures/fit-to-printer.png"),
    ),
    (
        "pictures/arrange.png",
        include_bytes!("../../../docs/guide/pictures/arrange.png"),
    ),
    (
        "pictures/add-text.png",
        include_bytes!("../../../docs/guide/pictures/add-text.png"),
    ),
    (
        "pictures/add-shape.png",
        include_bytes!("../../../docs/guide/pictures/add-shape.png"),
    ),
    (
        "pictures/cut-hole.png",
        include_bytes!("../../../docs/guide/pictures/cut-hole.png"),
    ),
    (
        "pictures/arrange-by-hand.png",
        include_bytes!("../../../docs/guide/pictures/arrange-by-hand.png"),
    ),
    (
        "pictures/open-and-view.png",
        include_bytes!("../../../docs/guide/pictures/open-and-view.png"),
    ),
    (
        "pictures/paint.png",
        include_bytes!("../../../docs/guide/pictures/paint.png"),
    ),
    (
        "pictures/rebuild.png",
        include_bytes!("../../../docs/guide/pictures/rebuild.png"),
    ),
    (
        "pictures/repair.png",
        include_bytes!("../../../docs/guide/pictures/repair.png"),
    ),
    (
        "pictures/resize.png",
        include_bytes!("../../../docs/guide/pictures/resize.png"),
    ),
    (
        "pictures/save-a-copy.png",
        include_bytes!("../../../docs/guide/pictures/save-a-copy.png"),
    ),
    (
        "pictures/simplify.png",
        include_bytes!("../../../docs/guide/pictures/simplify.png"),
    ),
    (
        "pictures/split-by-color.png",
        include_bytes!("../../../docs/guide/pictures/split-by-color.png"),
    ),
];

/// The example model that the worked example uses.
pub const EXAMPLE: &[u8] = include_bytes!("../../../docs/guide/example/rocket.stl");
const EXAMPLE_LINK: &str = "example/rocket.stl";

/// One piece of a page.
#[derive(Debug, PartialEq)]
enum Block {
    Heading(usize, String),
    Paragraph(String),
    /// A line of a list: how far it is indented, and its mark.
    Item(usize, String, String),
    Picture(String, String),
}

/// A stretch of text in a block.
#[derive(Debug, PartialEq)]
enum Span {
    Plain(String),
    Bold(String),
    Link(String, String),
}

/// Splits a page into its blocks.
fn blocks(page: &str) -> Vec<Block> {
    let mut found = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let flush = |paragraph: &mut Vec<&str>, found: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            found.push(Block::Paragraph(paragraph.join(" ")));
            paragraph.clear();
        }
    };
    for line in page.lines() {
        let trimmed = line.trim_start();
        let indent = (line.len() - trimmed.len()) / 3;
        if trimmed.is_empty() {
            flush(&mut paragraph, &mut found);
        } else if let Some(heading) = heading(trimmed) {
            flush(&mut paragraph, &mut found);
            found.push(heading);
        } else if let Some(picture) = picture(trimmed) {
            flush(&mut paragraph, &mut found);
            found.push(picture);
        } else if let Some(rest) = trimmed.strip_prefix("- ") {
            flush(&mut paragraph, &mut found);
            found.push(Block::Item(indent, "•".to_owned(), rest.to_owned()));
        } else if let Some((number, rest)) = numbered(trimmed) {
            flush(&mut paragraph, &mut found);
            found.push(Block::Item(indent, number, rest.to_owned()));
        } else if let Some(Block::Item(_, _, text)) = found.last_mut()
            && paragraph.is_empty()
            && indent > 0
        {
            // A list line that goes on below.
            text.push(' ');
            text.push_str(trimmed);
        } else {
            paragraph.push(trimmed);
        }
    }
    flush(&mut paragraph, &mut found);
    found
}

fn heading(line: &str) -> Option<Block> {
    let level = line.chars().take_while(|&c| c == '#').count();
    let rest = line.get(level..)?.strip_prefix(' ')?;
    (1..=3)
        .contains(&level)
        .then(|| Block::Heading(level, rest.to_owned()))
}

fn picture(line: &str) -> Option<Block> {
    let rest = line.strip_prefix("![")?;
    let (alt, rest) = rest.split_once("](")?;
    let path = rest.strip_suffix(')')?;
    Some(Block::Picture(alt.to_owned(), path.to_owned()))
}

fn numbered(line: &str) -> Option<(String, &str)> {
    let (number, rest) = line.split_once(". ")?;
    (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
        .then(|| (format!("{number}."), rest))
}

/// Splits text into plain, bold and linked stretches.
fn spans(text: &str) -> Vec<Span> {
    let mut found = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let bold = rest.find("**");
        let link = rest.find('[');
        match (bold, link) {
            (Some(at), _) if link.is_none_or(|link| at < link) => {
                let after = &rest[at + 2..];
                let Some(end) = after.find("**") else {
                    found.push(Span::Plain(rest.to_owned()));
                    break;
                };
                if at > 0 {
                    found.push(Span::Plain(rest[..at].to_owned()));
                }
                found.push(Span::Bold(after[..end].to_owned()));
                rest = &after[end + 2..];
            }
            (_, Some(at)) => {
                let after = &rest[at + 1..];
                let parts = after.split_once("](").and_then(|(words, more)| {
                    more.split_once(')').map(|(to, more)| (words, to, more))
                });
                let Some((words, target, more)) = parts else {
                    found.push(Span::Plain(rest[..=at].to_owned()));
                    rest = after;
                    continue;
                };
                if at > 0 {
                    found.push(Span::Plain(rest[..at].to_owned()));
                }
                found.push(Span::Link(words.to_owned(), target.to_owned()));
                rest = more;
            }
            _ => {
                found.push(Span::Plain(rest.to_owned()));
                break;
            }
        }
    }
    found
}

/// The title of a page: its first heading.
fn title(page: &str) -> &str {
    page.lines()
        .find_map(|line| line.strip_prefix("# "))
        .unwrap_or_default()
}

/// What the person asked for in the guide.
pub enum GuideAsk {
    OpenExample,
}

pub struct Guide {
    /// The page shown, by its position in [`PAGES`].
    page: usize,
    pictures: HashMap<&'static str, egui::TextureHandle>,
    /// True when a new page was opened, so it starts at the top.
    is_new_page: bool,
}

impl Default for Guide {
    fn default() -> Self {
        Self {
            page: 0,
            pictures: HashMap::new(),
            is_new_page: true,
        }
    }
}

impl Guide {
    /// Shows the guide window. `is_open` turns false when the person closes
    /// it.
    pub fn show(&mut self, context: &egui::Context, is_open: &mut bool) -> Option<GuideAsk> {
        let mut ask = None;
        egui::Window::new(text::GUIDE_TITLE)
            .open(is_open)
            .default_size([820.0, 600.0])
            .min_size([480.0, 300.0])
            .collapsible(false)
            .show(context, |ui| {
                egui::Panel::left("guide pages")
                    .resizable(false)
                    .exact_size(190.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for (index, (_, page)) in PAGES.iter().enumerate() {
                                if ui
                                    .selectable_label(self.page == index, title(page))
                                    .clicked()
                                {
                                    self.open_page(index);
                                }
                            }
                            ui.add_space(8.0);
                            if ui.button(text::GUIDE_EXAMPLE).clicked() {
                                ask = Some(GuideAsk::OpenExample);
                            }
                        });
                    });
                let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
                if std::mem::take(&mut self.is_new_page) {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                scroll.show(ui, |ui| {
                    ui.set_max_width(640.0);
                    let page = PAGES.get(self.page).map_or("", |(_, page)| page);
                    for block in blocks(page) {
                        if let Some(asked) = self.block(ui, &block) {
                            ask = Some(asked);
                        }
                    }
                    ui.add_space(12.0);
                });
            });
        ask
    }

    fn open_page(&mut self, index: usize) {
        self.page = index;
        self.is_new_page = true;
    }

    fn block(&mut self, ui: &mut egui::Ui, block: &Block) -> Option<GuideAsk> {
        match block {
            Block::Heading(level, words) => {
                ui.add_space(if *level == 1 { 4.0 } else { 10.0 });
                let size = match level {
                    1 => 24.0,
                    2 => 18.0,
                    _ => 15.0,
                };
                ui.label(RichText::new(words).size(size).strong());
                ui.add_space(4.0);
                None
            }
            Block::Paragraph(words) => {
                let ask = self.words(ui, words);
                ui.add_space(6.0);
                ask
            }
            Block::Item(indent, mark, words) => {
                let mut ask = None;
                ui.horizontal_top(|ui| {
                    ui.add_space(12.0 + 18.0 * *indent as f32);
                    ui.add_sized([18.0, 0.0], egui::Label::new(mark.as_str()));
                    ui.vertical(|ui| ask = self.words(ui, words));
                });
                ui.add_space(2.0);
                ask
            }
            Block::Picture(alt, path) => {
                if let Some(texture) = self.picture(ui.ctx(), path) {
                    let size = texture.resolution_vec2();
                    let width = size.x.min(ui.available_width()).min(560.0);
                    let image = egui::Image::new(&texture)
                        .fit_to_exact_size(egui::vec2(width, size.y * width / size.x))
                        .alt_text(alt.as_str());
                    ui.add(image).on_hover_text(alt.as_str());
                } else {
                    ui.label(RichText::new(alt).italics());
                }
                ui.add_space(8.0);
                None
            }
        }
    }

    /// Shows text with its bold words and links, wrapped to the width.
    fn words(&mut self, ui: &mut egui::Ui, words: &str) -> Option<GuideAsk> {
        let mut ask = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for span in spans(words) {
                match span {
                    Span::Plain(words) => {
                        ui.label(words);
                    }
                    Span::Bold(words) => {
                        ui.label(RichText::new(words).strong());
                    }
                    Span::Link(words, target) => {
                        if target == EXAMPLE_LINK {
                            if ui.link(words).clicked() {
                                ask = Some(GuideAsk::OpenExample);
                            }
                        } else if let Some(index) =
                            PAGES.iter().position(|(file, _)| *file == target)
                        {
                            if ui.link(words).clicked() {
                                self.open_page(index);
                            }
                        } else {
                            // Pages beside the guide, such as how the tools
                            // work, are in the project's documents online.
                            ui.label(words);
                        }
                    }
                }
            }
        });
        ask
    }

    fn picture(&mut self, context: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        let (name, bytes) = PICTURES.iter().find(|(name, _)| *name == path)?;
        if let Some(texture) = self.pictures.get(name) {
            return Some(texture.clone());
        }
        let image = decode(bytes)?;
        let texture = context.load_texture(*name, image, egui::TextureOptions::LINEAR);
        self.pictures.insert(name, texture.clone());
        Some(texture)
    }
}

/// Reads a PNG picture into colors the window can show.
fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let pixels = &buffer[..info.buffer_size()];
    let size = [info.width as usize, info.height as usize];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == size[0] * size[1] * 4)
        .then(|| egui::ColorImage::from_rgba_unmultiplied(size, &rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use stowbench_engine::{EditError, Note, OpenError, ProblemKind, SaveError, TextError};

    fn page(file: &str) -> &'static str {
        PAGES.iter().find(|(name, _)| *name == file).unwrap().1
    }

    /// Numbers become N, so a message with a number in it matches its
    /// explanation, and spaces and bold marks don't count.
    fn normal(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c.is_ascii_digit() {
                while chars
                    .peek()
                    .is_some_and(|&next| next.is_ascii_digit() || next == ',')
                {
                    chars.next();
                }
                out.push('N');
            } else {
                out.push(c);
            }
        }
        out.replace("**", "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn every_page_has_a_title_and_its_pictures_and_links_are_there() {
        let mut used = Vec::new();
        for (file, text) in PAGES {
            assert!(!title(text).is_empty(), "{file}");
            for block in blocks(text) {
                let words = match &block {
                    Block::Picture(alt, path) => {
                        assert!(!alt.is_empty(), "{file}");
                        assert!(
                            PICTURES.iter().any(|(name, _)| name == path),
                            "{file}: {path}"
                        );
                        used.push(path.clone());
                        continue;
                    }
                    Block::Heading(_, words)
                    | Block::Paragraph(words)
                    | Block::Item(_, _, words) => words,
                };
                for span in spans(words) {
                    if let Span::Link(_, target) = span {
                        let known = target == EXAMPLE_LINK
                            || PAGES.iter().any(|(name, _)| *name == target)
                            || target == "../how-the-tools-work.md";
                        assert!(known, "{file}: {target}");
                    }
                }
            }
        }
        for (name, bytes) in PICTURES {
            assert!(used.iter().any(|path| path == name), "{name} is not used");
            assert!(decode(bytes).is_some(), "{name} can't be read");
        }
    }

    #[test]
    fn every_tool_has_a_page_with_a_picture() {
        for tool in [
            text::TOOL_VIEW,
            text::TOOL_RESIZE,
            text::TOOL_REPAIR,
            text::TOOL_REBUILD,
            text::TOOL_SIMPLIFY,
            text::TOOL_PAINT,
            text::TOOL_CUT,
            text::TOOL_SPLIT,
            text::TOOL_CONNECT,
            text::TOOL_FIT,
            text::TOOL_ARRANGE,
        ] {
            let (file, text) = PAGES
                .iter()
                .find(|(_, text)| title(text).to_lowercase().contains(&tool.to_lowercase()))
                .unwrap_or_else(|| panic!("no page for {tool}"));
            assert!(
                blocks(text).iter().any(|b| matches!(b, Block::Picture(..))),
                "{file} has no picture"
            );
        }
    }

    #[test]
    fn the_guide_is_read_as_written() {
        let found = blocks(
            "# Title\n\nOne\ntwo.\n\n- A **bold** [link](02-open-and-view.md)\n   - Inner\n1. First\n   goes on\n\n![Alt](pictures/cut.png)\n",
        );
        assert_eq!(
            found,
            [
                Block::Heading(1, "Title".into()),
                Block::Paragraph("One two.".into()),
                Block::Item(
                    0,
                    "•".into(),
                    "A **bold** [link](02-open-and-view.md)".into()
                ),
                Block::Item(1, "•".into(), "Inner".into()),
                Block::Item(0, "1.".into(), "First goes on".into()),
                Block::Picture("Alt".into(), "pictures/cut.png".into()),
            ]
        );
        assert_eq!(
            spans("A **bold** [link](x.md) end"),
            [
                Span::Plain("A ".into()),
                Span::Bold("bold".into()),
                Span::Plain(" ".into()),
                Span::Link("link".into(), "x.md".into()),
                Span::Plain(" end".into()),
            ]
        );
    }

    /// Every message the app can show is explained on the messages page. A new
    /// kind of error must be added here, or this doesn't build.
    #[test]
    fn every_message_is_explained() {
        let edit = [
            EditError::NotAboveZero,
            EditError::TooLarge,
            EditError::TooSmall,
            EditError::TooDetailed,
            EditError::NothingInside,
            EditError::OutOfMemory,
            EditError::Cancelled,
            EditError::Missed,
            EditError::NotClosed,
            EditError::OneColor,
            EditError::Crossing,
            EditError::NotClosedToSplit,
            EditError::NoFace,
            EditError::NearEdge,
            EditError::BreaksThrough,
            EditError::Overlap,
            EditError::Text(TextError::NotAFont),
            EditError::Text(TextError::NoLetters),
            EditError::Text(TextError::Overlapping),
            EditError::OffFace,
            EditError::TextNearEdge,
            EditError::TextBreaksThrough,
            EditError::HoleNearEdge,
            EditError::HoleBreaksThrough,
            EditError::NoFarFace,
        ];
        for error in &edit {
            match error {
                EditError::NotAboveZero
                | EditError::TooLarge
                | EditError::TooSmall
                | EditError::TooDetailed
                | EditError::NothingInside
                | EditError::OutOfMemory
                | EditError::Cancelled
                | EditError::Missed
                | EditError::NotClosed
                | EditError::OneColor
                | EditError::Crossing
                | EditError::NotClosedToSplit
                | EditError::NoFace
                | EditError::NearEdge
                | EditError::BreaksThrough
                | EditError::Overlap
                | EditError::Text(_)
                | EditError::OffFace
                | EditError::TextNearEdge
                | EditError::TextBreaksThrough
                | EditError::HoleNearEdge
                | EditError::HoleBreaksThrough
                | EditError::NoFarFace => {}
            }
        }
        let io = |kind| io::Error::from(kind);
        let open = [
            OpenError::Unreadable(io(io::ErrorKind::NotFound)),
            OpenError::Unreadable(io(io::ErrorKind::PermissionDenied)),
            OpenError::Unreadable(io(io::ErrorKind::OutOfMemory)),
            OpenError::Unreadable(io::Error::other("…")),
            OpenError::UnsupportedType,
            OpenError::Empty,
            OpenError::CutShort {
                expected: 12,
                found: 3,
            },
            OpenError::Unfinished,
            OpenError::WrongType,
            OpenError::BadLine { line: 7 },
            OpenError::BadPosition { triangle: 7 },
            OpenError::NoTriangles,
            OpenError::OnlyUnknownFeatures,
            OpenError::TooLarge,
            OpenError::DamagedPiece("…".into()),
            OpenError::MissingPiece("…".into()),
            OpenError::Locked,
            OpenError::Suspicious,
            OpenError::Cancelled,
        ];
        for error in &open {
            match error {
                OpenError::Unreadable(_)
                | OpenError::UnsupportedType
                | OpenError::Empty
                | OpenError::CutShort { .. }
                | OpenError::Unfinished
                | OpenError::WrongType
                | OpenError::BadLine { .. }
                | OpenError::BadPosition { .. }
                | OpenError::NoTriangles
                | OpenError::OnlyUnknownFeatures
                | OpenError::TooLarge
                | OpenError::DamagedPiece(_)
                | OpenError::MissingPiece(_)
                | OpenError::Locked
                | OpenError::Suspicious
                | OpenError::Cancelled => {}
            }
        }
        let save = [
            SaveError::NotWritten(io(io::ErrorKind::StorageFull)),
            SaveError::NotWritten(io(io::ErrorKind::NotFound)),
            SaveError::NotWritten(io(io::ErrorKind::ReadOnlyFilesystem)),
            SaveError::NotWritten(io(io::ErrorKind::OutOfMemory)),
            SaveError::NotWritten(io(io::ErrorKind::PermissionDenied)),
            SaveError::NotWritten(io::Error::other("…")),
            SaveError::AlreadyThere,
            SaveError::NotTheSame,
            SaveError::Cancelled,
        ];
        for error in &save {
            match error {
                SaveError::NotWritten(_)
                | SaveError::AlreadyThere
                | SaveError::NotTheSame
                | SaveError::Cancelled => {}
            }
        }
        let notes = [
            Note::NoUnit,
            Note::HelpersLeftOut(1),
            Note::HelpersLeftOut(3),
            Note::UnknownFeature,
            Note::ColorsUnreadable,
            Note::ColorsSimplified,
        ];
        let mut messages: Vec<String> = Vec::new();
        messages.extend(edit.iter().map(ToString::to_string));
        messages.extend(open.iter().map(ToString::to_string));
        messages.extend(save.iter().map(ToString::to_string));
        messages.extend(notes.iter().map(ToString::to_string));
        messages.extend(
            [
                text::CHECK_RUNNING,
                text::CHECK_SKIPPED,
                text::CHECK_NO_MEMORY,
                text::CHECK_FAILED,
                text::REPAIR_NOTHING,
                text::REPAIR_NO_CHECK,
                text::REPAIR_NO_CHANGE,
                text::REBUILD_NO_PARTS,
                text::REBUILD_LARGE,
                text::SIMPLIFY_NOTHING,
                text::ERROR_SHARE,
                text::BRUSH_FAILED,
                text::ERROR_CHANGE,
                text::ERROR_CHANGE_UNEXPECTED,
                text::ERROR_NO_NUMBER,
                text::ERROR_COMMA,
                text::ERROR_NOT_ABOVE_ZERO,
                text::CUT_REPAIR_FIRST,
                text::CUT_MISSES,
                text::SPLIT_ONE_COLOR,
                text::SPLIT_REPAIR_FIRST,
                text::SPLIT_LEFT,
                text::CONNECT_NO_FACES,
                text::CONNECT_NO_ROOM,
                text::FIT_NO_SPACE,
                text::FIT_TOO_BIG_UNCUT,
                text::ERROR_UNEXPECTED,
                text::ERROR_GRAPHICS_LIMIT,
                text::ERROR_CHANGE_GRAPHICS_LIMIT,
                text::ERROR_SAVE_UNEXPECTED,
                text::ERROR_START,
                text::CRASH_CLOSED,
                text::CRASH_STAYS,
                text::CRASH_NO_REPORT,
                text::SPEED_FAILED,
            ]
            .map(str::to_owned),
        );
        messages.extend([
            text::could_not_open("…"),
            text::could_not_save("…"),
            text::large_model(2_000_000),
            text::left(3),
            text::fit_too_big(2, "300 × 90 × 60 mm"),
            text::edit_not_a_font("…"),
            text::edit_font_unreadable("…", &io::Error::other("…")),
        ]);
        let explained = normal(page("18-messages.md"));
        for message in messages {
            assert!(
                explained.contains(&normal(&message)),
                "not explained in the guide: {message}"
            );
        }
        // The problems the mesh check finds are explained with Repair.
        let repair = normal(page("05-check-and-repair.md"));
        for kind in [
            ProblemKind::Hole,
            ProblemKind::FlippedFace,
            ProblemKind::SharedEdge,
            ProblemKind::EmptyFace,
            ProblemKind::LoosePiece,
        ] {
            let name = text::problem(kind, 2).replace("2 ", "");
            assert!(repair.to_lowercase().contains(&name), "{name}");
        }
    }
}
