//! Lays the estate summary out on Letter pages, in the standard Helvetica
//! fonts every PDF reader has. Positions are in points from the bottom left.

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use rust_decimal::Decimal;

use super::widths::{BOLD, REGULAR};
use super::{EstateAccount, EstateSummary, whole};

const PAGE_WIDTH: i16 = 612;
const PAGE_HEIGHT: i16 = 792;
const LEFT: i16 = 44;
const RIGHT: i16 = 568;
/// Nothing but the page number goes below this.
const BOTTOM: i16 = 56;
/// Where each column starts; the value column ends at [`RIGHT`].
const TYPE_X: i16 = 204;
const OWNED_X: i16 = 298;
const BENEFICIARY_X: i16 = 340;
const VALUE_X: i16 = 492;

#[derive(Clone, Copy)]
enum Font {
    Regular,
    Bold,
}

#[derive(Clone, Copy)]
enum Ink {
    Text,
    Grey,
    Accent,
    White,
    Panel,
    Line,
}

fn fill(c: &mut Content, ink: Ink) {
    match ink {
        Ink::Text => c.set_fill_rgb(0.11, 0.14, 0.19),
        Ink::Grey => c.set_fill_rgb(0.42, 0.45, 0.51),
        Ink::Accent => c.set_fill_rgb(0.12, 0.31, 0.47),
        Ink::White => c.set_fill_rgb(1.0, 1.0, 1.0),
        Ink::Panel => c.set_fill_rgb(0.95, 0.96, 0.97),
        Ink::Line => c.set_fill_rgb(0.85, 0.87, 0.89),
    };
}

/// The byte for `c` in the fonts' WinAnsi encoding; `?` when it has none.
fn win_ansi(c: char) -> u8 {
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u8,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '…' => 0x85,
        '€' => 0x80,
        _ => b'?',
    }
}

/// The width of `text` in thousandths of a point.
fn width(text: &str, font: Font, size: u8) -> u32 {
    let table = match font {
        Font::Regular => &REGULAR,
        Font::Bold => &BOLD,
    };
    let units: u32 = text
        .chars()
        .map(|c| {
            let byte = win_ansi(c);
            u32::from(match byte {
                b' '..=b'~' => table[usize::from(byte - b' ')],
                0xa0.. => table[usize::from(byte - 0xa0) + 95],
                // Curly quotes are narrow; dashes and the like are wider.
                0x91 | 0x92 => 222,
                0x96 => 556,
                0x97 | 0x85 => 1000,
                _ => 556,
            })
        })
        .sum();
    units * u32::from(size)
}

/// Breaks `text` into lines no wider than `max` points, at spaces where it can.
fn wrap(text: &str, font: Font, size: u8, max: i16) -> Vec<String> {
    let max = u32::try_from(max).unwrap_or_default() * 1000;
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if width(&longer, font, size) <= max {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        // A word wider than the column is cut wherever it fills it.
        for c in word.chars() {
            line.push(c);
            if width(&line, font, size) > max && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, c.to_string()));
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn draw(c: &mut Content, x: i16, y: i16, font: Font, size: u8, ink: Ink, text: &str) {
    let name = match font {
        Font::Regular => Name(b"F1"),
        Font::Bold => Name(b"F2"),
    };
    let bytes: Vec<u8> = text.chars().map(win_ansi).collect();
    fill(c, ink);
    c.begin_text();
    c.set_font(name, size.into());
    c.next_line(x.into(), y.into());
    c.show(Str(&bytes));
    c.end_text();
}

/// Draws `text` so that it ends at `right`.
fn draw_right(c: &mut Content, right: i16, y: i16, font: Font, size: u8, ink: Ink, text: &str) {
    let w = i16::try_from(width(text, font, size).div_ceil(1000)).unwrap_or_default();
    draw(c, right - w, y, font, size, ink, text);
}

fn block(c: &mut Content, x: i16, y: i16, w: i16, h: i16, ink: Ink) {
    fill(c, ink);
    c.rect(x.into(), y.into(), w.into(), h.into());
    c.fill_nonzero();
}

/// The pages drawn so far and how far down the last one is filled.
struct Sheet {
    done: Vec<Content>,
    current: Content,
    y: i16,
}

impl Sheet {
    fn page(&mut self) -> &mut Content {
        &mut self.current
    }

    fn column_heads(&mut self) {
        let y = self.y;
        let c = self.page();
        for (x, head) in [
            (LEFT, "ACCOUNT"),
            (TYPE_X, "TYPE"),
            (OWNED_X, "OWNED"),
            (BENEFICIARY_X, "BENEFICIARIES"),
        ] {
            draw(c, x, y, Font::Bold, 7, Ink::Grey, head);
        }
        draw_right(c, RIGHT, y, Font::Bold, 7, Ink::Grey, "APPROX. VALUE");
        block(c, LEFT, y - 7, RIGHT - LEFT, 1, Ink::Line);
        self.y = y - 7;
    }

    /// Starts a new page when fewer than `height` points are left.
    fn room(&mut self, height: i16) {
        if self.y - height < BOTTOM {
            self.done
                .push(std::mem::replace(&mut self.current, Content::new()));
            self.y = PAGE_HEIGHT - 52;
            self.column_heads();
        }
    }
}

/// An account's cells, each as lines of text.
struct Cells {
    name: Vec<String>,
    number: Option<String>,
    kind: Vec<String>,
    tax: Vec<String>,
    beneficiaries: Vec<String>,
}

impl Cells {
    fn of(a: &EstateAccount) -> Cells {
        let beneficiaries: Vec<String> = a
            .beneficiaries
            .iter()
            .flat_map(|b| {
                let text = format!("{} ({}) {}%", b.name, b.relationship, b.percent.normalize());
                wrap(&text, Font::Regular, 9, VALUE_X - BENEFICIARY_X - 30)
            })
            .collect();
        Cells {
            name: wrap(&a.name, Font::Bold, 9, TYPE_X - LEFT - 10),
            number: a.number_hint.as_ref().map(|n| format!("Ends {n}")),
            kind: wrap(&a.type_name, Font::Regular, 9, OWNED_X - TYPE_X - 8),
            tax: a
                .tax_treatment
                .iter()
                .flat_map(|t| wrap(t, Font::Regular, 8, OWNED_X - TYPE_X - 8))
                .collect(),
            beneficiaries: if beneficiaries.is_empty() {
                vec!["—".to_string()]
            } else {
                beneficiaries
            },
        }
    }

    fn lines(&self) -> usize {
        (self.name.len() + usize::from(self.number.is_some()))
            .max(self.kind.len() + self.tax.len())
            .max(self.beneficiaries.len())
    }
}

/// Lines of text in one column, 11 points apart, downwards from `y`.
fn column<'a>(
    c: &mut Content,
    x: i16,
    y: i16,
    lines: impl IntoIterator<Item = (&'a String, Font, u8, Ink)>,
) {
    let mut y = y;
    for (text, font, size, ink) in lines {
        draw(c, x, y, font, size, ink, text);
        y -= 11;
    }
}

fn account(sheet: &mut Sheet, a: &EstateAccount) {
    let cells = Cells::of(a);
    let height = i16::try_from(cells.lines()).unwrap_or(60) * 11 + 9;
    sheet.room(height);
    let y = sheet.y - 14;
    let c = sheet.page();
    column(
        c,
        LEFT,
        y,
        cells
            .name
            .iter()
            .map(|t| (t, Font::Bold, 9, Ink::Text))
            .chain(
                cells
                    .number
                    .iter()
                    .map(|t| (t, Font::Regular, 8, Ink::Grey)),
            ),
    );
    column(
        c,
        TYPE_X,
        y,
        cells
            .kind
            .iter()
            .map(|t| (t, Font::Regular, 9, Ink::Text))
            .chain(cells.tax.iter().map(|t| (t, Font::Regular, 8, Ink::Grey))),
    );
    let owned = format!("{}%", (a.ownership * Decimal::ONE_HUNDRED).normalize());
    draw(c, OWNED_X, y, Font::Regular, 9, Ink::Text, &owned);
    column(
        c,
        BENEFICIARY_X,
        y,
        cells
            .beneficiaries
            .iter()
            .map(|t| (t, Font::Regular, 9, Ink::Text)),
    );
    let value = a.value.map_or("—".to_string(), |v| whole(v.amount));
    draw_right(c, RIGHT, y, Font::Regular, 9, Ink::Text, &value);
    sheet.y -= height;
    let line = sheet.y;
    block(sheet.page(), LEFT, line, RIGHT - LEFT, 1, Ink::Line);
}

fn first_page(summary: &EstateSummary) -> Sheet {
    let mut c = Content::new();
    draw(
        &mut c,
        LEFT,
        722,
        Font::Bold,
        24,
        Ink::Accent,
        "Account summary",
    );
    let prepared = format!(
        "For estate planning · Prepared {}",
        summary.date.format("%B %-d, %Y")
    );
    draw(&mut c, LEFT, 704, Font::Regular, 10, Ink::Grey, &prepared);
    draw_right(&mut c, RIGHT, 704, Font::Bold, 10, Ink::Accent, "NeWT");
    block(&mut c, LEFT, 692, RIGHT - LEFT, 3, Ink::Accent);

    for (i, (label, amount)) in [
        ("Assets", summary.assets),
        ("Debts", summary.debts),
        ("Net worth", summary.net_worth),
    ]
    .into_iter()
    .enumerate()
    {
        let x = LEFT + i16::try_from(i).unwrap_or_default() * 178;
        let (panel, label_ink, ink) = if i == 2 {
            (Ink::Accent, Ink::White, Ink::White)
        } else {
            (Ink::Panel, Ink::Grey, Ink::Text)
        };
        block(&mut c, x, 628, 168, 50, panel);
        draw(&mut c, x + 12, 661, Font::Regular, 9, label_ink, label);
        draw(
            &mut c,
            x + 12,
            639,
            Font::Bold,
            17,
            ink,
            &whole(amount.amount),
        );
    }

    let mut sheet = Sheet {
        done: Vec::new(),
        current: c,
        y: 602,
    };
    sheet.column_heads();
    sheet
}

fn layout(summary: &EstateSummary) -> Vec<Content> {
    let mut sheet = first_page(summary);
    for institution in &summary.institutions {
        let name = wrap(&institution.name, Font::Bold, 11, 340).join(" ");
        // A heading is never left alone at the foot of a page.
        sheet.room(26 + 45);
        let y = sheet.y - 20;
        let c = sheet.page();
        draw(c, LEFT, y, Font::Bold, 11, Ink::Accent, &name);
        let total = whole(institution.total.amount);
        draw_right(c, RIGHT, y, Font::Bold, 11, Ink::Accent, &total);
        block(c, LEFT, y - 7, RIGHT - LEFT, 1, Ink::Accent);
        sheet.y = y - 7;
        for a in &institution.accounts {
            account(&mut sheet, a);
        }
    }

    let currency = match summary.currency.to_string().as_str() {
        "CAD" => "Canadian dollars".to_string(),
        "USD" => "US dollars".to_string(),
        other => other.to_string(),
    };
    let notes = [
        format!(
            "Values are your share, in {currency}, rounded, from each account's latest update. \
             Debts show as negative."
        ),
        "Full account numbers and passwords are not included.".to_string(),
        "This is a summary, not a will or a legal document.".to_string(),
    ];
    sheet.room(50);
    let mut y = sheet.y - 22;
    for note in notes {
        draw(sheet.page(), LEFT, y, Font::Regular, 8, Ink::Grey, &note);
        y -= 11;
    }

    let mut pages = sheet.done;
    pages.push(sheet.current);
    let count = pages.len();
    for (i, page) in pages.iter_mut().enumerate() {
        let number = format!("Page {} of {count}", i + 1);
        draw_right(page, RIGHT, 32, Font::Regular, 8, Ink::Grey, &number);
    }
    pages
}

/// The bytes of the PDF.
pub(super) fn render(summary: &EstateSummary) -> Vec<u8> {
    let pages = layout(summary);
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
    pdf.document_info(info).title(TextStr("Account summary"));
    for (content, (page_ref, stream)) in pages.into_iter().zip(refs) {
        let mut page = pdf.page(page_ref);
        page.media_box(Rect::new(0.0, 0.0, PAGE_WIDTH.into(), PAGE_HEIGHT.into()))
            .parent(tree)
            .contents(stream);
        page.resources()
            .fonts()
            .pair(Name(b"F1"), regular)
            .pair(Name(b"F2"), bold);
        page.finish();
        pdf.stream(stream, &content.finish());
    }
    pdf.finish()
}
