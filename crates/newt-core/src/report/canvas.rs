//! A small drawing surface for phone-shaped PDF pages (spec 045). Positions are
//! whole points measured from the top left of the page, so a layout reads from
//! top to bottom. A new page starts by itself when a block doesn't fit.

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use rust_decimal::prelude::ToPrimitive;

use crate::estate::pdf::{Font, width, win_ansi, wrap};

pub const PAGE_WIDTH: i16 = 390;
pub const PAGE_HEIGHT: i16 = 780;
pub const LEFT: i16 = 18;
pub const RIGHT: i16 = PAGE_WIDTH - 18;
/// Only the page number goes below this.
const BOTTOM: i16 = PAGE_HEIGHT - 28;

pub type Color = (u8, u8, u8);
pub const INK: Color = (20, 26, 24);
pub const MUTED: Color = (105, 114, 110);
pub const GREEN: Color = (0, 122, 77);
pub const BRIGHT: Color = (0, 168, 107);
pub const RED: Color = (198, 43, 59);
pub const AMBER: Color = (168, 100, 0);
pub const BLUE: Color = (43, 123, 217);
pub const ORANGE: Color = (232, 118, 44);
pub const PURPLE: Color = (124, 92, 214);
pub const WINE: Color = (142, 31, 63);
pub const GREY: Color = (160, 165, 163);
pub const PANEL: Color = (243, 246, 245);
pub const RULE: Color = (227, 230, 229);

fn set_fill(c: &mut Content, (r, g, b): Color) {
    let unit = |v: u8| v.to_f32().unwrap_or_default() / 255.0;
    c.set_fill_rgb(unit(r), unit(g), unit(b));
}

fn set_stroke(c: &mut Content, (r, g, b): Color) {
    let unit = |v: u8| v.to_f32().unwrap_or_default() / 255.0;
    c.set_stroke_rgb(unit(r), unit(g), unit(b));
}

/// The width of `text` in whole points, rounded up.
pub fn text_width(text: &str, bold: bool, size: u8) -> i16 {
    let font = if bold { Font::Bold } else { Font::Regular };
    i16::try_from(width(text, font, size).div_ceil(1000)).unwrap_or(i16::MAX)
}

/// Breaks `text` into lines no wider than `max` points.
pub fn lines(text: &str, bold: bool, size: u8, max: i16) -> Vec<String> {
    let font = if bold { Font::Bold } else { Font::Regular };
    wrap(text, font, size, max)
}

pub struct Canvas {
    /// The line at the top of every page.
    header: String,
    done: Vec<Content>,
    current: Content,
    /// How far down the current page is filled.
    pub y: i16,
    /// Whether anything has been drawn under the current page's header.
    started: bool,
}

impl Canvas {
    pub fn new(header: String) -> Self {
        let mut canvas = Canvas {
            header,
            done: Vec::new(),
            current: Content::new(),
            y: 0,
            started: false,
        };
        canvas.head();
        canvas
    }

    fn head(&mut self) {
        let header = self.header.clone();
        self.text_at(LEFT, 26, false, 9, MUTED, &header);
        self.y = 38;
        self.started = false;
    }

    pub fn new_page(&mut self) {
        self.done
            .push(std::mem::replace(&mut self.current, Content::new()));
        self.head();
    }

    /// Starts a new page unless this one is still empty.
    pub fn section(&mut self) {
        if self.started {
            self.new_page();
        }
    }

    /// Starts a new page when fewer than `height` points are left. Returns
    /// whether it did.
    pub fn need(&mut self, height: i16) -> bool {
        if self.y + height > BOTTOM && self.started {
            self.new_page();
            true
        } else {
            false
        }
    }

    /// Space before a heading, except at the top of a page.
    pub fn gap(&mut self) {
        if self.started {
            self.y += 10;
        }
    }

    pub fn advance(&mut self, height: i16) {
        self.y += height;
        self.started = true;
    }

    /// Text with its baseline `y` points from the top.
    pub fn text_at(&mut self, x: i16, y: i16, bold: bool, size: u8, color: Color, text: &str) {
        let name = if bold { Name(b"F2") } else { Name(b"F1") };
        let bytes: Vec<u8> = text.chars().map(win_ansi).collect();
        let c = &mut self.current;
        set_fill(c, color);
        c.begin_text();
        c.set_font(name, size.into());
        c.next_line(x.into(), (PAGE_HEIGHT - y).into());
        c.show(Str(&bytes));
        c.end_text();
    }

    /// Text ending at `right`.
    pub fn text_right(
        &mut self,
        right: i16,
        y: i16,
        bold: bool,
        size: u8,
        color: Color,
        text: &str,
    ) {
        let x = right - text_width(text, bold, size);
        self.text_at(x, y, bold, size, color, text);
    }

    pub fn text_centre(&mut self, x: i16, y: i16, bold: bool, size: u8, color: Color, text: &str) {
        let x = x - text_width(text, bold, size) / 2;
        self.text_at(x, y, bold, size, color, text);
    }

    /// A filled box whose top left corner is at `x`, `y`.
    pub fn block(&mut self, x: i16, y: i16, w: i16, h: i16, color: Color) {
        let c = &mut self.current;
        set_fill(c, color);
        c.rect(x.into(), (PAGE_HEIGHT - y - h).into(), w.into(), h.into());
        c.fill_nonzero();
    }

    /// A line through `points`; `dash` is the length of each dash and gap, or
    /// nothing for a solid line.
    pub fn polyline(&mut self, points: &[(i16, i16)], color: Color, weight: u8, dash: &[u8]) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        let c = &mut self.current;
        c.save_state();
        set_stroke(c, color);
        c.set_line_width(weight.into());
        c.set_dash_pattern(dash.iter().map(|d| (*d).into()), 0.0);
        c.move_to(first.0.into(), (PAGE_HEIGHT - first.1).into());
        for p in rest {
            c.line_to(p.0.into(), (PAGE_HEIGHT - p.1).into());
        }
        c.stroke();
        c.restore_state();
    }

    /// A filled shape with these corners.
    pub fn polygon(&mut self, points: &[(i16, i16)], color: Color) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        let c = &mut self.current;
        set_fill(c, color);
        c.move_to(first.0.into(), (PAGE_HEIGHT - first.1).into());
        for p in rest {
            c.line_to(p.0.into(), (PAGE_HEIGHT - p.1).into());
        }
        c.close_path();
        c.fill_nonzero();
    }

    /// The bytes of the PDF, with every page numbered.
    pub fn finish(mut self) -> Vec<u8> {
        self.done.push(self.current);
        let mut pages = self.done;
        let count = pages.len();
        for (i, page) in pages.iter_mut().enumerate() {
            let number = format!("{} of {count}", i + 1);
            let x = RIGHT - text_width(&number, false, 8);
            set_fill(page, MUTED);
            page.begin_text();
            page.set_font(Name(b"F1"), 8.0);
            page.next_line(x.into(), 12.0);
            page.show(Str(number.as_bytes()));
            page.end_text();
        }
        render(pages)
    }
}

fn render(pages: Vec<Content>) -> Vec<u8> {
    let mut next = 0;
    let mut new_ref = || {
        next += 1;
        Ref::new(next)
    };
    let (catalog, tree, regular, bold, info) =
        (new_ref(), new_ref(), new_ref(), new_ref(), new_ref());
    let refs: Vec<(Ref, Ref)> = pages.iter().map(|_| (new_ref(), new_ref())).collect();

    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(refs.iter().map(|(page, _)| *page))
        .count(i32::try_from(refs.len()).unwrap_or_default());
    pdf.type1_font(regular)
        .base_font(Name(b"Helvetica"))
        .encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(bold)
        .base_font(Name(b"Helvetica-Bold"))
        .encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.document_info(info)
        .title(TextStr("NeWT snapshot"))
        .producer(TextStr("NeWT"));
    for ((page_ref, content_ref), content) in refs.into_iter().zip(pages) {
        let mut page = pdf.page(page_ref);
        page.media_box(Rect::new(0.0, 0.0, PAGE_WIDTH.into(), PAGE_HEIGHT.into()));
        page.parent(tree).contents(content_ref);
        page.resources()
            .fonts()
            .pair(Name(b"F1"), regular)
            .pair(Name(b"F2"), bold);
        page.finish();
        pdf.stream(content_ref, &content.finish());
    }
    pdf.finish()
}
