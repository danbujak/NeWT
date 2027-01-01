//! The pieces the pages are made of: headings, tables, bars and charts.

use std::str::FromStr;

use chrono::{Datelike, NaiveDate};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};

use super::canvas::*;
use crate::screens::Amount;

/// The exact value of a screen's amount.
pub fn value(a: &Amount) -> Decimal {
    Decimal::from_str(&a.amount).unwrap_or_default()
}

/// Whole units with thousands separators: `-$1,235`.
pub fn whole(v: Decimal) -> String {
    let rounded = v.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    let digits = rounded.abs().normalize().to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if rounded < Decimal::ZERO { "-" } else { "" };
    format!("{sign}${grouped}")
}

/// [`whole`] with a `+` ahead of a gain.
pub fn signed(v: Decimal) -> String {
    let text = whole(v);
    if v.round() > Decimal::ZERO {
        format!("+{text}")
    } else {
        text
    }
}

/// Green for a gain, red for a loss.
pub fn gain_color(v: Decimal) -> Color {
    if v.round() > Decimal::ZERO {
        GREEN
    } else if v.round() < Decimal::ZERO {
        RED
    } else {
        MUTED
    }
}

/// `$1.5M`, `$750k`, `0`, for a chart's amount axis.
pub fn short(v: Decimal) -> String {
    if v.is_zero() {
        return "0".to_string();
    }
    let sign = if v < Decimal::ZERO { "-" } else { "" };
    let abs = v.abs();
    let (unit, letter) = if abs >= Decimal::from(1_000_000) {
        (Decimal::from(1_000_000), "M")
    } else if abs >= Decimal::from(1_000) {
        (Decimal::from(1_000), "k")
    } else {
        (Decimal::ONE, "")
    };
    format!("{sign}${}{letter}", (abs / unit).round_dp(2).normalize())
}

/// `part` of `whole` as a length out of `max` points, kept within it.
pub fn scale(part: Decimal, whole: Decimal, max: i16) -> i16 {
    if whole <= Decimal::ZERO {
        return 0;
    }
    (part / whole)
        .clamp(Decimal::ZERO, Decimal::ONE)
        .checked_mul(Decimal::from(max))
        .and_then(|v| v.round().to_i16())
        .unwrap_or_default()
}

/// A section's title with an optional grey line under it.
pub fn heading(c: &mut Canvas, title: &str, sub: &str) {
    // Never left alone at the foot of a page.
    c.need(90);
    c.gap();
    for line in lines(title, true, 15, RIGHT - LEFT) {
        c.advance(20);
        c.text_at(LEFT, c.y, true, 15, INK, &line);
    }
    if !sub.is_empty() {
        note(c, sub);
    }
    c.advance(6);
}

/// Grey small print, wrapped.
pub fn note(c: &mut Canvas, text: &str) {
    for line in lines(text, false, 9, RIGHT - LEFT) {
        c.need(13);
        c.advance(13);
        c.text_at(LEFT, c.y, false, 9, MUTED, &line);
    }
}

/// One cell of a table: its text and a smaller line under it.
#[derive(Clone)]
pub struct Cell {
    pub text: String,
    pub sub: String,
    pub color: Color,
    pub bold: bool,
}

pub fn cell(text: impl Into<String>) -> Cell {
    Cell {
        text: text.into(),
        sub: String::new(),
        color: INK,
        bold: false,
    }
}

impl Cell {
    pub fn sub(mut self, sub: impl Into<String>) -> Self {
        self.sub = sub.into();
        self
    }
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
}

/// How a row stands out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowStyle {
    Plain,
    /// On a tint with a green edge.
    Top,
    /// The first cell indented.
    Sub,
    Total,
}

/// A table whose first column takes the room the others leave. `widths` are
/// the other columns', right aligned.
pub struct Table {
    pub widths: Vec<i16>,
    pub head: Vec<&'static str>,
    pub size: u8,
}

impl Table {
    pub fn new(widths: &[i16]) -> Self {
        Table {
            widths: widths.to_vec(),
            head: Vec::new(),
            size: 10,
        }
    }

    pub fn head(mut self, head: &[&'static str], c: &mut Canvas) -> Self {
        self.head = head.to_vec();
        c.need(45);
        self.draw_head(c);
        self
    }

    fn right_of(&self, column: usize) -> i16 {
        RIGHT - self.widths.iter().skip(column).sum::<i16>()
    }

    fn draw_head(&self, c: &mut Canvas) {
        if self.head.is_empty() {
            return;
        }
        c.advance(13);
        for (i, text) in self.head.iter().enumerate() {
            if i == 0 {
                c.text_at(LEFT, c.y, true, 8, MUTED, text);
            } else {
                c.text_right(self.right_of(i), c.y, true, 8, MUTED, text);
            }
        }
        c.advance(4);
        c.block(LEFT, c.y, RIGHT - LEFT, 1, RULE);
    }

    pub fn row(&self, c: &mut Canvas, style: RowStyle, cells: &[Cell]) {
        let Some((first, rest)) = cells.split_first() else {
            return;
        };
        let indent = match style {
            RowStyle::Sub => 10,
            RowStyle::Top => 7,
            _ => 0,
        };
        let room = self.right_of(0) - LEFT - indent - 6;
        let bold = first.bold || matches!(style, RowStyle::Top | RowStyle::Total);
        let names = lines(&first.text, bold, self.size, room);
        let subs = if first.sub.is_empty() {
            Vec::new()
        } else {
            lines(&first.sub, false, 8, room)
        };
        let line = i16::from(self.size) + 3;
        let count = |n: usize| i16::try_from(n).unwrap_or_default();
        let left_height = count(names.len().max(1)) * line + count(subs.len()) * 11;
        // A long figure or typed amount wraps within its column.
        let wrapped: Vec<Vec<String>> = rest
            .iter()
            .zip(&self.widths)
            .map(|(cell, w)| {
                let bold = cell.bold || matches!(style, RowStyle::Top | RowStyle::Total);
                lines(&cell.text, bold, self.size, w - 6)
            })
            .collect();
        let right_height = rest
            .iter()
            .zip(&wrapped)
            .map(|(cell, w)| count(w.len().max(1)) * line + i16::from(!cell.sub.is_empty()) * 11)
            .max()
            .unwrap_or(line);
        let height = left_height.max(right_height) + 7;
        if c.need(height) {
            self.draw_head(c);
        }
        let top = c.y;
        if style == RowStyle::Top {
            c.block(LEFT, top + 1, RIGHT - LEFT, height - 1, PANEL);
            c.block(LEFT, top + 1, 3, height - 1, BRIGHT);
        }
        let base = top + i16::from(self.size) + 4;
        let mut y = base;
        for name in &names {
            c.text_at(LEFT + indent, y, bold, self.size, first.color, name);
            y += line;
        }
        for sub in &subs {
            c.text_at(LEFT + indent, y - 1, false, 8, MUTED, sub);
            y += 11;
        }
        for (i, cell) in rest.iter().enumerate() {
            let right = self.right_of(i + 1) - if style == RowStyle::Top { 2 } else { 0 };
            let bold = cell.bold || matches!(style, RowStyle::Top | RowStyle::Total);
            let mut y = base;
            for text in &wrapped[i] {
                c.text_right(right, y, bold, self.size, cell.color, text);
                y += line;
            }
            if !cell.sub.is_empty() {
                let color = if cell.color == INK { MUTED } else { cell.color };
                let under = base + 11 + (count(wrapped[i].len().max(1)) - 1) * line;
                c.text_right(right, under, false, 8, color, &cell.sub);
            }
        }
        c.advance(height);
        c.block(LEFT, c.y, RIGHT - LEFT, 1, RULE);
    }
}

/// A progress bar, `part` of `of`.
pub fn bar(c: &mut Canvas, part: Decimal, of: Decimal, color: Color) {
    c.need(14);
    c.block(LEFT, c.y + 5, RIGHT - LEFT, 6, RULE);
    let w = scale(part, of, RIGHT - LEFT);
    c.block(LEFT, c.y + 5, w, 6, color);
    c.advance(14);
}

/// A line's name in a legend, with how it is drawn.
pub struct Key {
    name: String,
    color: Color,
    dash: &'static [u8],
    diamond: bool,
}

impl Key {
    pub fn line(name: &str, color: Color, dash: &'static [u8]) -> Self {
        Key {
            name: name.to_string(),
            color,
            dash,
            diamond: false,
        }
    }

    pub fn diamond(name: &str, color: Color) -> Self {
        Key {
            diamond: true,
            ..Key::line(name, color, &[])
        }
    }
}

/// Line names, each with its mark.
pub fn legend(c: &mut Canvas, keys: &[Key]) {
    let mut x = LEFT;
    c.need(14);
    c.advance(13);
    for key in keys {
        let w = 20 + text_width(&key.name, false, 8) + 10;
        if x + w - 10 > RIGHT && x > LEFT {
            x = LEFT;
            c.advance(12);
        }
        let y = c.y - 3;
        if key.diamond {
            let mx = x + 8;
            c.polygon(
                &[(mx, y - 4), (mx + 4, y), (mx, y + 4), (mx - 4, y)],
                key.color,
            );
        } else {
            c.polyline(&[(x, y), (x + 16, y)], key.color, 2, key.dash);
        }
        c.text_at(x + 20, c.y, false, 8, INK, &key.name);
        x += w;
    }
    c.advance(4);
}

/// A ring split by share, with the names beside it.
pub fn ring(c: &mut Canvas, slices: &[(String, Decimal, Color)]) {
    let total: Decimal = slices.iter().map(|s| s.1).sum();
    if total <= Decimal::ZERO {
        return;
    }
    let names = i16::try_from(slices.len()).unwrap_or_default() * 16;
    let height = names.max(140);
    c.need(height);
    let (cx, cy, outer, inner) = (LEFT + 65, c.y + height / 2, 62, 40);
    // Sines of every third of a degree would be overkill: a table of the
    // circle in 120 steps, as thousandths, drawn as wedges.
    let at = |step: usize, radius: i32| {
        let (sin, cos) = (sine(step), sine(step + 30));
        let x = i32::from(cx) + radius * sin / 1000;
        let y = i32::from(cy) - radius * cos / 1000;
        (
            i16::try_from(x).unwrap_or_default(),
            i16::try_from(y).unwrap_or_default(),
        )
    };
    let mut sum = Decimal::ZERO;
    let mut from = 0;
    for (_, v, color) in slices {
        sum += *v;
        let to = (sum / total * Decimal::from(120))
            .round()
            .to_usize()
            .unwrap_or_default();
        if to > from {
            let mut shape: Vec<(i16, i16)> = (from..=to).map(|s| at(s, outer)).collect();
            shape.extend((from..=to).rev().map(|s| at(s, inner)));
            c.polygon(&shape, *color);
        }
        from = to;
    }
    let mut y = cy - i16::try_from(slices.len()).unwrap_or_default() * 8 + 6;
    for (name, v, color) in slices {
        let percent = (*v / total * Decimal::ONE_HUNDRED).round_dp(1).normalize();
        c.block(LEFT + 150, y - 7, 8, 8, *color);
        c.text_at(LEFT + 163, y, false, 10, INK, &format!("{name} {percent}%"));
        y += 16;
    }
    c.advance(height);
}

/// The sine of `step` 120ths of a turn, in thousandths.
fn sine(step: usize) -> i32 {
    const QUARTER: [i32; 31] = [
        0, 52, 105, 156, 208, 259, 309, 358, 407, 454, 500, 545, 588, 629, 669, 707, 743, 777, 809,
        839, 866, 891, 914, 934, 951, 966, 978, 988, 995, 999, 1000,
    ];
    let step = step % 120;
    match step {
        0..=30 => QUARTER[step],
        31..=60 => QUARTER[60 - step],
        61..=90 => -QUARTER[step - 60],
        _ => -QUARTER[120 - step],
    }
}

/// One line of a chart.
pub struct Line {
    pub points: Vec<(NaiveDate, Decimal)>,
    pub color: Color,
    pub dash: &'static [u8],
}

/// Amounts over time: lines, and diamonds for `marks`.
pub struct Chart {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub lines: Vec<Line>,
    pub marks: Vec<(NaiveDate, Decimal)>,
    pub height: i16,
}

/// Where the amount axis is labelled: round steps covering `low` to `high`.
pub fn ticks(low: Decimal, high: Decimal) -> Vec<Decimal> {
    let span = (high - low).max(Decimal::ONE);
    let mut step = Decimal::ONE;
    // 1, 2, 2.5 or 5 times a power of ten, the first giving at most 5 steps.
    let choice = loop {
        let found = [10, 20, 25, 50]
            .iter()
            .map(|m| step * Decimal::new(*m, 1))
            .find(|s| span / s <= Decimal::from(5));
        if let Some(s) = found {
            break s;
        }
        step *= Decimal::from(10);
    };
    let mut at = (low / choice).floor() * choice;
    let mut ticks = vec![at];
    while at < high {
        at += choice;
        ticks.push(at);
    }
    ticks
}

pub fn chart(c: &mut Canvas, chart: &Chart) {
    let values = chart
        .lines
        .iter()
        .flat_map(|l| l.points.iter())
        .chain(&chart.marks)
        .map(|p| p.1);
    let Some(high) = values.clone().max() else {
        return;
    };
    let low = values.min().unwrap_or_default().min(high);
    let ticks = ticks(low, high);
    let (bottom, top) = (ticks[0], ticks[ticks.len() - 1]);
    let h = chart.height;
    c.need(h + 20);
    let (x0, x1, y1) = (LEFT + 38, RIGHT - 6, c.y + 8 + h);
    let days = Decimal::from((chart.to - chart.from).num_days().max(1));
    let x = |d: NaiveDate| x0 + scale(Decimal::from((d - chart.from).num_days()), days, x1 - x0);
    let y = |v: Decimal| y1 - scale(v - bottom, top - bottom, h);
    for t in &ticks {
        c.block(x0, y(*t), x1 - x0, 1, RULE);
        c.text_at(LEFT, y(*t) + 3, false, 8, MUTED, &short(*t));
    }
    // About six years named along the bottom.
    let (first, last) = (chart.from.year(), chart.to.year());
    let every = usize::try_from((last - first) / 6 + 1).unwrap_or(1);
    for year in (first..=last).step_by(every) {
        if let Some(d) = NaiveDate::from_ymd_opt(year, 1, 1)
            && d >= chart.from
            && d <= chart.to
        {
            c.text_centre(x(d), y1 + 12, false, 8, MUTED, &year.to_string());
        }
    }
    for line in &chart.lines {
        let points: Vec<(i16, i16)> = line.points.iter().map(|p| (x(p.0), y(p.1))).collect();
        c.polyline(&points, line.color, 2, line.dash);
    }
    for mark in &chart.marks {
        let (mx, my) = (x(mark.0), y(mark.1));
        c.polygon(
            &[(mx, my - 4), (mx + 4, my), (mx, my + 4), (mx - 4, my)],
            INK,
        );
    }
    c.advance(h + 24);
}

/// Columns above (or, for a loss, below) a zero line, each with its label
/// under it and its figure over it.
pub fn columns(c: &mut Canvas, values: &[(String, Decimal, String)]) {
    if values.is_empty() {
        return;
    }
    let high = values
        .iter()
        .map(|v| v.1)
        .max()
        .unwrap_or_default()
        .max(Decimal::ZERO);
    let low = values
        .iter()
        .map(|v| v.1)
        .min()
        .unwrap_or_default()
        .min(Decimal::ZERO);
    let span = (high - low).max(Decimal::ONE);
    let height = 100;
    c.need(height + 34);
    let top = c.y + 14;
    let zero = top + scale(high, span, height);
    c.block(LEFT, zero, RIGHT - LEFT, 1, GREY);
    let step = (RIGHT - LEFT) / i16::try_from(values.len()).unwrap_or(1).max(1);
    let mut x = LEFT;
    for (label, v, text) in values {
        let h = scale(v.abs(), span, height).max(1);
        let (y, color) = if *v < Decimal::ZERO {
            (zero, RED)
        } else {
            (zero - h, BRIGHT)
        };
        c.block(x + step / 5, y, step * 3 / 5, h, color);
        let figure_y = if *v < Decimal::ZERO {
            zero + h + 9
        } else {
            y - 3
        };
        c.text_centre(x + step / 2, figure_y, false, 7, MUTED, text);
        c.text_centre(x + step / 2, top + height + 16, false, 7, MUTED, label);
        x += step;
    }
    c.advance(height + 34);
}

/// A column a date, each split into shares that add up to the whole. Shares
/// below zero are left out.
pub fn stacked(c: &mut Canvas, values: &[(String, Vec<(Decimal, Color)>)]) {
    if values.is_empty() {
        return;
    }
    let height = 160;
    c.need(height + 22);
    let top = c.y + 6;
    let step = (RIGHT - LEFT) / i16::try_from(values.len()).unwrap_or(1).max(1);
    let mut x = LEFT;
    for (label, shares) in values {
        let total: Decimal = shares.iter().map(|s| s.0.max(Decimal::ZERO)).sum();
        let mut y = top + height;
        for (v, color) in shares {
            let h = scale(v.max(&Decimal::ZERO).to_owned(), total, height);
            y -= h;
            c.block(x + step / 6, y, step * 2 / 3, h, *color);
        }
        c.text_centre(x + step / 2, top + height + 12, false, 7, MUTED, label);
        x += step;
    }
    c.advance(height + 22);
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::{short, ticks, whole};

    #[test]
    fn amounts() {
        assert_eq!(whole(dec!(-1234567.49)), "-$1,234,567");
        assert_eq!(short(dec!(1500000)), "$1.5M");
        assert_eq!(short(dec!(0)), "0");
    }

    #[test]
    fn round_ticks() {
        assert_eq!(
            ticks(dec!(610000), dec!(1600000)),
            [600000, 800000, 1000000, 1200000, 1400000, 1600000].map(Into::into)
        );
        assert_eq!(ticks(dec!(5), dec!(5)).len(), 1);
    }
}
