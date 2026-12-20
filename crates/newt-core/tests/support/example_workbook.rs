//! A small made-up spreadsheet in the layout of the real one, written into a
//! temporary folder by the tests that need it. Spreadsheet files are never
//! committed, so tests build this one each time.
//!
//! It covers every row type in spec 001's mapping table: cash plus invested
//! money in one account, an account with cash in two currencies, a property
//! with a loan and appreciation, a USD vehicle, a credit card that is
//! sometimes in credit, an account renamed between snapshots ("12 Main" to
//! "12 Main St."), and an account missing from one snapshot and closed after
//! another. It has both the older layout (Value and Balance in CAD, no
//! Currency column, no rate) and the newer one.
//!
//! Amounts are whole numbers, written as integers. Fractions (ownership and
//! rates) are written as formula cells whose stored result is the decimal
//! text, so no floating-point value appears in the test code.

#![allow(dead_code, clippy::too_many_arguments)]

use std::path::Path;

use chrono::NaiveDate;
use rust_xlsxwriter::{Format, Formula, Workbook, Worksheet};

/// One cell.
#[derive(Clone, Copy)]
pub enum V<'a> {
    T(&'a str),
    I(i32),
    /// A decimal, such as "0.5" or "1.25".
    D(&'a str),
    Date(&'a str),
    E,
}

use V::*;

fn write_row(sheet: &mut Worksheet, row: u32, cells: &[V<'_>], date_format: &Format) {
    for (col, cell) in cells.iter().enumerate() {
        let col = col as u16;
        match *cell {
            T(text) => {
                sheet.write_string(row, col, text).expect("write text");
            }
            I(n) => {
                sheet.write_number(row, col, n).expect("write number");
            }
            D(text) => {
                sheet
                    .write_formula(row, col, Formula::new(format!("={text}")).set_result(text))
                    .expect("write decimal");
            }
            Date(text) => {
                let date: NaiveDate = text.parse().expect("test date");
                sheet
                    .write_datetime_with_format(row, col, date, date_format)
                    .expect("write date");
            }
            E => {}
        }
    }
}

fn write_sheet(book: &mut Workbook, name: &str, rows: &[Vec<V<'_>>]) {
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    let sheet = book.add_worksheet();
    sheet.set_name(name).expect("sheet name");
    for (i, row) in rows.iter().enumerate() {
        write_row(sheet, i as u32, row, &date_format);
    }
}

fn old_header() -> Vec<V<'static>> {
    vec![
        T("Name"),
        T("Type"),
        T("Sub type"),
        T("Institution"),
        T("Value"),
        T("Balance"),
        T("Ownership"),
        T("Total"),
    ]
}

fn new_header() -> Vec<V<'static>> {
    vec![
        T("Name"),
        T("Type"),
        T("Sub type"),
        T("Institution"),
        T("Amount"),
        T("Currency"),
        T("Amount (CAD)"),
        T("Balance (CAD)"),
        T("Ownership"),
        T("Total (CAD)"),
    ]
}

/// A row in the newer layout. Amount (CAD) and Total are left empty: the
/// import doesn't read them.
fn new_row<'a>(
    name: &'a str,
    kind: &'a str,
    sub: &'a str,
    institution: &'a str,
    amount: i32,
    currency: &'a str,
    balance: i32,
    ownership: V<'a>,
) -> Vec<V<'a>> {
    vec![
        T(name),
        T(kind),
        T(sub),
        T(institution),
        I(amount),
        T(currency),
        E,
        I(balance),
        ownership,
        E,
    ]
}

/// The made-up net worth at each snapshot, in CAD, worked out by hand:
///
/// - 2020-01-01: 12 Main (300,000 − 200,000) × 0.5 + appreciation 100,000 × 0.5,
///   chequing 5,000, savings 2,000, TFSA 20,000, Visa −1,500 = 125,500
/// - 2021-12-31 (USD at 1.25): property 55,000 + 75,000, chequing 6,000, TFSA
///   22,000, US brokerage 1,250 + 500 + 10,000, Visa −2,000, car 25,000 = 192,750
/// - 2022-06-01 (1.30): property 60,000 + 100,000, chequing 7,000, savings 1,000,
///   TFSA 25,000, US brokerage 13,000, Visa +500, car 23,400 = 229,900
/// - 2022-12-01 (1.35): property 65,000 + 100,000, chequing 8,000, TFSA 30,000,
///   US brokerage 13,500, Visa −100, car 21,600 = 238,000
pub const EXPECTED: &[(&str, i64)] = &[
    ("2020-01-01", 125_500),
    ("2021-12-31", 192_750),
    ("2022-06-01", 229_900),
    ("2022-12-01", 238_000),
];

/// Writes the made-up workbook to `path`.
pub fn write_example_workbook(path: &Path) {
    let half = D("0.5");
    let one = I(1);
    let mut book = Workbook::new();

    let mut archive: Vec<Vec<V<'_>>> = vec![
        vec![Date("2020-01-01")],
        old_header(),
        vec![
            T("12 Main"),
            T("Asset"),
            T("Property"),
            T("Example Bank"),
            I(300_000),
            I(-200_000),
            half,
        ],
        vec![
            T("12 Main"),
            T("Appreciation"),
            T("Property"),
            T("Example Bank"),
            I(100_000),
            I(0),
            half,
        ],
        vec![
            T("Example Chequing (1234)"),
            T("Cash"),
            T("Cash"),
            T("Example Bank"),
            I(5_000),
            I(0),
            one,
        ],
        vec![
            T("Old Savings"),
            T("Cash"),
            T("Cash"),
            T("Example Bank"),
            I(2_000),
            I(0),
            one,
        ],
        vec![
            T("Example Broker TFSA"),
            T("Investment"),
            T("TFSA"),
            T("Example Broker"),
            I(20_000),
            I(0),
            one,
        ],
        vec![
            T("Example Visa"),
            T("Credit"),
            T("Credit Card"),
            T("Example Bank"),
            I(10_000),
            I(-1_500),
            one,
        ],
        vec![T("A note with no type")],
        vec![],
        vec![T("Date: 2021-12-31"), E, E, T("Conversion Rate"), D("1.25")],
        vec![],
        new_header(),
    ];
    archive.extend([
        new_row(
            "12 Main St.",
            "Asset",
            "Property",
            "Example Bank",
            300_000,
            "CAD",
            -190_000,
            half,
        ),
        new_row(
            "12 Main St.",
            "Appreciation",
            "Property",
            "Example Bank",
            150_000,
            "CAD",
            0,
            half,
        ),
        new_row(
            "Example Chequing (1234)",
            "Cash",
            "Cash",
            "Example Bank",
            6_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example Broker TFSA",
            "Cash",
            "TFSA",
            "Example Broker",
            1_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example Broker TFSA",
            "Investment",
            "TFSA",
            "Example Broker",
            21_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example US Brokerage",
            "Cash",
            "Unregistered",
            "Example Broker",
            1_000,
            "USD",
            0,
            one,
        ),
        new_row(
            "Example US Brokerage",
            "Cash",
            "Unregistered",
            "Example Broker",
            500,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example US Brokerage",
            "Investment",
            "Unregistered",
            "Example Broker",
            8_000,
            "USD",
            0,
            one,
        ),
        new_row(
            "Example Visa",
            "Credit",
            "Credit Card",
            "Example Bank",
            10_000,
            "CAD",
            -2_000,
            one,
        ),
        new_row(
            "Example Car",
            "Asset",
            "Vehicle",
            "N/A",
            20_000,
            "USD",
            0,
            one,
        ),
    ]);
    write_sheet(&mut book, "Archive", &archive);

    let mut year: Vec<Vec<V<'_>>> = vec![
        vec![
            T("Date:"),
            Date("2022-06-01"),
            E,
            T("Conversion Rate"),
            D("1.3"),
        ],
        vec![],
        new_header(),
        new_row(
            "12 Main St.",
            "Asset",
            "Property",
            "Example Bank",
            300_000,
            "CAD",
            -180_000,
            half,
        ),
        new_row(
            "12 Main St.",
            "Appreciation",
            "Property",
            "Example Bank",
            200_000,
            "CAD",
            0,
            half,
        ),
        new_row(
            "Example Chequing (1234)",
            "Cash",
            "Cash",
            "Example Bank",
            7_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Old Savings",
            "Cash",
            "Cash",
            "Example Bank",
            1_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example Broker TFSA",
            "Investment",
            "TFSA",
            "Example Broker",
            25_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example US Brokerage",
            "Cash",
            "Unregistered",
            "Example Broker",
            0,
            "USD",
            0,
            one,
        ),
        new_row(
            "Example US Brokerage",
            "Investment",
            "Unregistered",
            "Example Broker",
            10_000,
            "USD",
            0,
            one,
        ),
        new_row(
            "Example Visa",
            "Credit",
            "Credit Card",
            "Example Bank",
            12_000,
            "CAD",
            500,
            one,
        ),
        new_row(
            "Example Car",
            "Asset",
            "Vehicle",
            "N/A",
            18_000,
            "USD",
            0,
            one,
        ),
        vec![],
        vec![
            T("Date:"),
            Date("2022-12-01"),
            E,
            T("Conversion Rate"),
            D("1.35"),
        ],
        vec![],
        new_header(),
        new_row(
            "12 Main St.",
            "Asset",
            "Property",
            "Example Bank",
            300_000,
            "CAD",
            -170_000,
            half,
        ),
        new_row(
            "12 Main St.",
            "Appreciation",
            "Property",
            "Example Bank",
            200_000,
            "CAD",
            0,
            half,
        ),
        new_row(
            "Example Chequing (1234)",
            "Cash",
            "Cash",
            "Example Bank",
            8_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example Broker TFSA",
            "Investment",
            "TFSA",
            "Example Broker",
            30_000,
            "CAD",
            0,
            one,
        ),
        new_row(
            "Example US Brokerage",
            "Investment",
            "Unregistered",
            "Example Broker",
            10_000,
            "USD",
            0,
            one,
        ),
        new_row(
            "Example Visa",
            "Credit",
            "Credit Card",
            "Example Bank",
            12_000,
            "CAD",
            -100,
            one,
        ),
        new_row(
            "Example Car",
            "Asset",
            "Vehicle",
            "N/A",
            16_000,
            "USD",
            0,
            one,
        ),
    ];
    year.push(vec![]);
    write_sheet(&mut book, "2022", &year);

    write_sheet(
        &mut book,
        "History",
        &[
            vec![T("DATE"), T("ASSET"), T("NET WORTH"), T("NOTES")],
            vec![Date("2020-01-01"), E, I(125_500)],
            vec![
                Date("2022-01-01"),
                E,
                I(192_750),
                T("Started counting the car"),
            ],
            vec![Date("2022-06-01"), E, I(229_900)],
            vec![Date("2022-12-01"), E, I(238_000)],
        ],
    );
    // A sheet the import ignores.
    write_sheet(&mut book, "Summary", &[vec![T("Not a snapshot")]]);

    book.save(path).expect("save the example workbook");
}
