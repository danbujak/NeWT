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
pub(crate) enum Font {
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

/// The characters Windows-1252 keeps between 0x80 and 0x9F: the character, its
/// byte, and its width in the regular and bold fonts.
const EXTRA: [(char, u8, u16, u16); 27] = [
    ('€', 0x80, 556, 556),
    ('‚', 0x82, 222, 278),
    ('ƒ', 0x83, 556, 556),
    ('„', 0x84, 333, 500),
    ('…', 0x85, 1000, 1000),
    ('†', 0x86, 556, 556),
    ('‡', 0x87, 556, 556),
    ('ˆ', 0x88, 333, 333),
    ('‰', 0x89, 1000, 1000),
    ('Š', 0x8a, 667, 667),
    ('‹', 0x8b, 333, 333),
    ('Œ', 0x8c, 1000, 1000),
    ('Ž', 0x8e, 611, 611),
    ('‘', 0x91, 222, 278),
    ('’', 0x92, 222, 278),
    ('“', 0x93, 333, 500),
    ('”', 0x94, 333, 500),
    ('•', 0x95, 350, 350),
    ('–', 0x96, 556, 556),
    ('—', 0x97, 1000, 1000),
    ('˜', 0x98, 333, 333),
    ('™', 0x99, 1000, 1000),
    ('š', 0x9a, 500, 556),
    ('›', 0x9b, 333, 333),
    ('œ', 0x9c, 944, 944),
    ('ž', 0x9e, 500, 500),
    ('Ÿ', 0x9f, 667, 667),
];

/// The byte for `c` in the fonts' WinAnsi encoding; `?` when it has none.
pub(crate) fn win_ansi(c: char) -> u8 {
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u8,
        _ => EXTRA.iter().find(|e| e.0 == c).map_or(b'?', |e| e.1),
    }
}

/// The width of `text` in thousandths of a point.
pub(crate) fn width(text: &str, font: Font, size: u8) -> u32 {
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
                _ => EXTRA
                    .iter()
                    .find(|e| e.1 == byte)
                    .map_or(556, |e| match font {
                        Font::Regular => e.2,
                        Font::Bold => e.3,
                    }),
            })
        })
        .sum();
    units * u32::from(size)
}

/// Breaks `text` into lines no wider than `max` points, at spaces where it can.
pub(crate) fn wrap(text: &str, font: Font, size: u8, max: i16) -> Vec<String> {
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

/// One line of text in a column.
type Line = (String, Font, u8, Ink);

fn lines(texts: Vec<String>, font: Font, size: u8, ink: Ink) -> impl Iterator<Item = Line> {
    texts.into_iter().map(move |t| (t, font, size, ink))
}

/// An account's row: where each column starts and its lines of text. The value
/// column is ended at [`RIGHT`] instead.
fn cells(a: &EstateAccount) -> [(i16, Vec<Line>); 5] {
    let text = |t: &str, width: i16| wrap(t, Font::Regular, 9, width);
    let mut beneficiaries: Vec<String> = a
        .beneficiaries
        .iter()
        .flat_map(|b| {
            let t = format!("{} ({}) {}%", b.name, b.relationship, b.percent.normalize());
            text(&t, VALUE_X - BENEFICIARY_X - 30)
        })
        .collect();
    if beneficiaries.is_empty() {
        beneficiaries.push("—".to_string());
    }
    let number = a.number_hint.iter().map(|n| format!("Ends {n}")).collect();
    let tax = a
        .tax_treatment
        .iter()
        .flat_map(|t| wrap(t, Font::Regular, 8, OWNED_X - TYPE_X - 8))
        .collect();
    let owned = (a.ownership * Decimal::ONE_HUNDRED).round_dp(2).normalize();
    let value = a.value.map_or("—".to_string(), |v| whole(v.amount));
    [
        (
            LEFT,
            lines(
                wrap(&a.name, Font::Bold, 9, TYPE_X - LEFT - 10),
                Font::Bold,
                9,
                Ink::Text,
            )
            .chain(lines(number, Font::Regular, 8, Ink::Grey))
            .collect(),
        ),
        (
            TYPE_X,
            lines(
                text(&a.type_name, OWNED_X - TYPE_X - 8),
                Font::Regular,
                9,
                Ink::Text,
            )
            .chain(lines(tax, Font::Regular, 8, Ink::Grey))
            .collect(),
        ),
        (
            OWNED_X,
            vec![(format!("{owned}%"), Font::Regular, 9, Ink::Text)],
        ),
        (
            BENEFICIARY_X,
            lines(beneficiaries, Font::Regular, 9, Ink::Text).collect(),
        ),
        (VALUE_X, vec![(value, Font::Regular, 9, Ink::Text)]),
    ]
}

/// The height of a row of `count` lines.
fn row_height(count: usize) -> i16 {
    i16::try_from(count)
        .unwrap_or(i16::MAX / 12)
        .min(i16::MAX / 12)
        * 11
        + 9
}

/// The most lines one row can have on a page that starts with the column heads.
const PAGE_LINES: usize = ((PAGE_HEIGHT - 52 - 7 - BOTTOM - 9) / 11) as usize;

/// Draws an account's row. One too tall for a whole page carries on over the
/// next ones, so nothing is left off.
fn account(sheet: &mut Sheet, a: &EstateAccount) {
    let cells = cells(a);
    let total = cells.iter().map(|(_, l)| l.len()).max().unwrap_or(1);
    // A row that fits on a page is kept whole.
    let keep = if total <= PAGE_LINES { total } else { 3 };
    sheet.room(row_height(keep));
    let mut start = 0;
    while start < total {
        sheet.room(row_height((total - start).min(3)));
        let free = usize::try_from((sheet.y - BOTTOM - 9) / 11).unwrap_or_default();
        let count = (total - start).min(free);
        let top = sheet.y - 14;
        let c = sheet.page();
        for (x, column) in &cells {
            let mut y = top;
            for (text, font, size, ink) in column.iter().skip(start).take(count) {
                if *x == VALUE_X {
                    draw_right(c, RIGHT, y, *font, *size, *ink, text);
                } else {
                    draw(c, *x, y, *font, *size, *ink, text);
                }
                y -= 11;
            }
        }
        sheet.y -= row_height(count);
        start += count;
    }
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
        let name = wrap(&institution.name, Font::Bold, 11, 340);
        let extra = row_height(name.len().saturating_sub(1)) - 9;
        // A heading is never left alone at the foot of a page.
        let first = institution.accounts.first().map_or(1, |a| {
            cells(a).iter().map(|(_, l)| l.len()).max().unwrap_or(1)
        });
        let keep = if first <= PAGE_LINES - 4 { first } else { 3 };
        sheet.room(27 + extra + row_height(keep));
        let y = sheet.y - 20;
        let c = sheet.page();
        let total = whole(institution.total.amount);
        draw_right(c, RIGHT, y, Font::Bold, 11, Ink::Accent, &total);
        for (i, line) in (0i16..).zip(&name) {
            draw(c, LEFT, y - i * 11, Font::Bold, 11, Ink::Accent, line);
        }
        block(c, LEFT, y - extra - 7, RIGHT - LEFT, 1, Ink::Accent);
        sheet.y = y - extra - 7;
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

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;
    use crate::beneficiaries::Beneficiary;
    use crate::estate::EstateInstitution;
    use crate::money::{Currency, Money};

    #[test]
    fn windows_1252_characters_are_kept() {
        assert_eq!(win_ansi('œ'), 0x9c);
        assert_eq!(win_ansi('Š'), 0x8a);
        assert_eq!(win_ansi('é'), 0xe9);
        assert_eq!(win_ansi('漢'), b'?');
    }

    #[test]
    fn a_row_taller_than_a_page_keeps_every_beneficiary() {
        let zero = Money::zero(Currency::CAD);
        let summary = EstateSummary {
            date: chrono::NaiveDate::default(),
            currency: Currency::CAD,
            assets: zero,
            debts: zero,
            net_worth: zero,
            institutions: vec![EstateInstitution {
                name: "Example Bank ".repeat(12),
                total: zero,
                accounts: vec![EstateAccount {
                    name: "Savings".into(),
                    number_hint: None,
                    type_name: "Cash".into(),
                    tax_treatment: None,
                    ownership: dec!(0.333333333333),
                    beneficiaries: (0..150)
                        .map(|i| Beneficiary {
                            name: format!("Person{i:03}"),
                            relationship: "Child".into(),
                            percent: dec!(0.5),
                        })
                        .collect(),
                    value: None,
                }],
            }],
        };
        let bytes = render(&summary);
        let text = String::from_utf8_lossy(&bytes);
        assert!((0..150).all(|i| text.contains(&format!("Person{i:03}"))));
        assert!(text.contains("33.33%"));
        assert!(text.contains("Page 3 of 3"));
    }
}
