//! The later pages: snapshots, trends, retirement, income, accounts with their
//! holdings, and the plan.

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;

use super::canvas::*;
use super::pages::{change, class_color, dated_value, day, money};
use super::parts::*;
use crate::db::Db;
use crate::screens::{self, Grouping, IncomeTableRowKind, ScreenResult, TrendPoint};
use crate::store::Queries;

/// A screen's percent, such as "45.5", as a share of 100.
fn percent(text: &str) -> Decimal {
    Decimal::from_str(text.trim_end_matches('%')).unwrap_or_default()
}

/// An income figure in whole dollars with its `$`; a rate or a percentage is
/// left as it is.
fn with_unit(label: &str, text: &str) -> String {
    if label.contains("rate") || label.contains('%') || text.contains('%') {
        return text.to_string();
    }
    Decimal::from_str(&text.replace([',', '$'], "")).map_or_else(|_| text.to_string(), whole)
}

/// "Dec 25" for a column's label.
fn month(date: &str) -> String {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_or_else(|_| date.to_string(), |d| d.format("%b %y").to_string())
}

/// The snapshots shown with all their figures.
const DETAILED: usize = 12;
/// The columns in a chart of one figure at each snapshot.
const COLUMNS: usize = 8;

pub fn snapshots(c: &mut Canvas, db: &Db, currency: &str, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::snapshots_screen(db, today, currency)?;
    if screen.rows.is_empty() {
        return Ok(());
    }
    c.section();
    heading(
        c,
        "Snapshots",
        &format!("Newest first. {}", screen.display_currency),
    );
    for pair in &screen.missing_rates {
        note(c, &format!("No exchange rate for {pair}."));
    }
    let table = Table::new(&[90, 80]);
    for row in screen.rows.iter().take(DETAILED) {
        // One snapshot's figures stay on one page.
        c.need(75);
        let year_end = if row.year_end { " · year end" } else { "" };
        table.row(
            c,
            RowStyle::Top,
            &[
                cell(format!("{}{year_end}", day(&row.date))),
                row.net_worth
                    .as_ref()
                    .map_or_else(|| cell("No rate"), money),
                change(row.change.as_ref()),
            ],
        );
        let g = &row.growth;
        let figure = |name: &str, amount: &Option<screens::Amount>| {
            amount
                .as_ref()
                .map(|a| format!("{name} {}", signed(value(a))))
        };
        let mut growth: Vec<String> = Vec::new();
        if let Some(mut text) = figure("Year over year", &g.yoy_change) {
            if let Some(p) = &g.yoy {
                text = format!("{text} ({})", p.text);
            }
            growth.push(text);
        }
        growth.extend(figure("Monthly", &g.current_monthly));
        growth.extend(figure("2-yr monthly", &g.avg_monthly_2y));
        growth.extend(figure("Avg monthly", &g.avg_monthly));
        note(c, &growth.join(" · "));
        let parts: Vec<String> = screen
            .categories
            .iter()
            .zip(&row.category_changes)
            .filter(|(_, a)| !value(a).round().is_zero())
            .map(|(name, a)| format!("{name} {}", signed(value(a))))
            .collect();
        note(c, &parts.join(" · "));
        for text in row.history_notes.iter().chain(row.notes.iter()) {
            note(c, text);
        }
        c.advance(6);
    }

    let recent: Vec<_> = screen.rows.iter().take(COLUMNS).rev().collect();
    let changes: Vec<_> = recent
        .iter()
        .filter_map(|r| {
            let v = value(r.change.as_ref()?);
            Some((month(&r.date), v, short(v)))
        })
        .collect();
    if !changes.is_empty() {
        c.need(180);
        heading(c, "Change at each snapshot", "");
        columns(c, &changes);
    }
    let yoy: Vec<_> = recent
        .iter()
        .filter_map(|r| {
            let p = r.growth.yoy.as_ref()?;
            Some((month(&r.date), percent(&p.value), p.text.clone()))
        })
        .collect();
    if !yoy.is_empty() {
        c.need(180);
        heading(c, "Year-over-year growth", "");
        columns(c, &yoy);
    }

    if screen.rows.len() > DETAILED {
        heading(c, "Every snapshot", "");
        let table = Table::new(&[82, 78, 56]).head(&["Date", "Net worth", "Change", "YoY"], c);
        for row in &screen.rows {
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell(day(&row.date)),
                    row.net_worth.as_ref().map_or_else(|| cell("-"), money),
                    change(row.change.as_ref()),
                    cell(
                        row.growth
                            .yoy
                            .as_ref()
                            .map_or_else(|| "-".to_string(), |p| p.text.clone()),
                    ),
                ],
            );
        }
    }
    Ok(())
}

fn trend_points(points: &[TrendPoint]) -> Vec<(NaiveDate, Decimal)> {
    points
        .iter()
        .filter_map(|p| dated_value(&p.date, &p.value))
        .collect()
}

/// A small chart of lines over their own dates.
fn lines_chart(c: &mut Canvas, drawn: Vec<Line>, height: i16) {
    let dates = drawn.iter().flat_map(|l| l.points.iter().map(|p| p.0));
    if let (Some(from), Some(to)) = (dates.clone().min(), dates.max()) {
        chart(
            c,
            &Chart {
                from,
                to,
                lines: drawn,
                marks: Vec::new(),
                height,
            },
        );
    }
}

pub fn trends(c: &mut Canvas, db: &Db, currency: &str, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::charts_screen(db, "all", "all", currency, today)?;
    let colors = [BRIGHT, BLUE, ORANGE, PURPLE, AMBER, WINE];
    let mut started = false;
    let mut start = |c: &mut Canvas| {
        if !started {
            c.section();
            started = true;
        }
    };
    // Dates left out for want of a rate, as the Charts screen says.
    if !screen.notes.is_empty() {
        start(c);
        heading(c, "Trends", "");
        for text in &screen.notes {
            note(c, text);
        }
    }
    // Change at each snapshot is drawn with the snapshots.
    let by_type = screen.trends.iter().filter(|t| t.key != "snapshot-changes");
    for (i, trend) in by_type.enumerate() {
        if trend.points.len() < 2 {
            continue;
        }
        start(c);
        // The latest figure is today's unless a rate is missing.
        let now = match (&trend.latest, trend.points.last()) {
            (Some(a), Some(last)) if last.date == today.to_string() => {
                format!("{} now", whole(value(a)))
            }
            (Some(a), Some(last)) => format!("{} on {}", whole(value(a)), day(&last.date)),
            _ => String::new(),
        };
        c.need(170);
        heading(c, &trend.title, &now);
        let color = if trend.key == "debt" {
            RED
        } else {
            colors[i % colors.len()]
        };
        lines_chart(
            c,
            vec![Line {
                points: trend_points(&trend.points),
                color,
                dash: &[],
            }],
            90,
        );
    }

    if let Some(history) = &screen.extra_charts.allocation_time {
        start(c);
        c.need(260);
        let from = history.columns.len().saturating_sub(COLUMNS);
        let shown = &history.columns[from..];
        let largest = history.columns.last().and_then(|column| {
            let (i, _) = column
                .shares
                .iter()
                .map(|s| percent(s))
                .enumerate()
                .max_by_key(|s| s.1)?;
            Some(format!(
                "Largest on {}: {} {}",
                day(&column.date),
                history.classes[i].label,
                column.share_texts[i]
            ))
        });
        heading(c, "Allocation over time", &largest.unwrap_or_default());
        let color = |i: usize| class_color(history.classes[i].color_index);
        let keys: Vec<Key> = (0..history.classes.len())
            .map(|i| Key::line(&history.classes[i].label, color(i), &[]))
            .collect();
        legend(c, &keys);
        let values: Vec<_> = shown
            .iter()
            .map(|column| {
                let shares = column
                    .shares
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (percent(s), color(i)))
                    .collect();
                let mark = if column.estimated { "*" } else { "" };
                (format!("{}{mark}", month(&column.date)), shares)
            })
            .collect();
        stacked(c, &values);
        if shown.iter().any(|column| column.estimated) {
            note(c, "* Estimate.");
        }
    }

    if let Some(assets) = &screen.extra_charts.appreciation {
        start(c);
        c.need(200);
        let worth = assets
            .points
            .last()
            .map_or_else(String::new, |p| format!("Worth {}", whole(value(&p.total))));
        heading(c, "Assets and appreciation", &worth);
        legend(
            c,
            &[
                Key::line("Book value", BLUE, &[]),
                Key::line("Appreciation", BRIGHT, &[]),
            ],
        );
        let line = |pick: &dyn Fn(&screens::AppreciationPoint) -> &screens::Amount, color| Line {
            points: assets
                .points
                .iter()
                .filter_map(|p| dated_value(&p.date, pick(p)))
                .collect(),
            color,
            dash: &[],
        };
        lines_chart(
            c,
            vec![
                line(&|p| &p.book_value, BLUE),
                line(&|p| &p.appreciation, BRIGHT),
            ],
            110,
        );
    }
    Ok(())
}

pub fn retirement(c: &mut Canvas, db: &Db, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::retirement_screen(db, today)?;
    if screen.levels.is_empty() && screen.sources.is_empty() && screen.incomes.is_empty() {
        return Ok(());
    }
    c.section();
    heading(c, "Retirement", &format!("Today. {}", screen.currency));
    if let Some(text) = &screen.missing_rate {
        note(c, text);
    }
    if let Some(now) = &screen.current {
        c.advance(28);
        c.text_at(LEFT, c.y, true, 26, INK, &format!("{} a year", now.yearly));
        c.advance(6);
        note(c, &format!("{} a month before tax", now.monthly));
        note(c, &format!("Cash income only: {} a year", now.cash));
    }
    let hundred = Decimal::ONE_HUNDRED;
    if !screen.milestones.is_empty() {
        heading(c, "Next milestones", "");
        let table = Table::new(&[90]);
        for m in &screen.milestones {
            table.row(
                c,
                RowStyle::Plain,
                &[cell(&m.name), cell(&m.required).bold()],
            );
            bar(c, percent(&m.pct), hundred, GREEN);
        }
    }
    if !screen.milestone_note.is_empty() {
        note(c, &screen.milestone_note);
    }

    // What the money pays, today and at the last age something changes.
    let mut views = vec![(None, screen.steps.clone())];
    if let Some(age) = screen.ages.last() {
        let later = screens::retirement_screen_at(db, today, Some(*age))?;
        views.push((Some(*age), later.steps));
    }
    for (age, steps) in &views {
        if steps.is_empty() {
            continue;
        }
        let title = age.map_or_else(
            || "What your money pays a year".to_string(),
            |a| format!("From age {a}"),
        );
        heading(c, &title, "");
        let table = Table::new(&[90]);
        for step in steps {
            c.need(50);
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell(&step.name).sub(step.added.as_str()),
                    cell(&step.total).bold(),
                ],
            );
            bar(c, percent(&step.total_pct), hundred, GREEN);
        }
    }

    if !screen.levels.is_empty() {
        c.need(150);
        heading(c, "Income levels", "");
        let table = Table::new(&[90]);
        for level in &screen.levels {
            c.need(110);
            let monthly = level
                .monthly
                .as_ref()
                .map_or_else(String::new, |m| format!("{m} a month after tax"));
            let status = level.status.clone().unwrap_or_default();
            let under = [monthly, status]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            table.row(
                c,
                RowStyle::Top,
                &[cell(&level.name).sub(under), cell(&level.income)],
            );
            for way in &level.progress {
                table.row(
                    c,
                    RowStyle::Sub,
                    &[cell(&way.name), cell(format!("{}%", way.pct))],
                );
            }
        }
    }

    if !screen.desired_income.is_empty() && screen.steps.iter().any(|s| s.required.is_some()) {
        heading(
            c,
            &format!(
                "Net worth needed for {} a year",
                with_unit("", &screen.desired_income)
            ),
            "",
        );
        let table = Table::new(&[90]);
        for step in &screen.steps {
            if let Some(required) = &step.required {
                table.row(
                    c,
                    RowStyle::Plain,
                    &[cell(&step.name), cell(required).bold()],
                );
            }
        }
    }

    if !screen.incomes.is_empty() {
        heading(c, "Pensions and other income", "A year, before tax");
        let table = Table::new(&[90]);
        for income in &screen.incomes {
            let ages = match income.end_age {
                Some(end) => format!("ages {} to {end}", income.start_age),
                None => format!("from age {}", income.start_age),
            };
            let rises = if income.indexed {
                "rises with inflation"
            } else {
                "fixed amount"
            };
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell(&income.name).sub(format!("{ages}, {rises}")),
                    cell(&income.amount),
                ],
            );
        }
    }

    if !screen.sources.is_empty() {
        heading(c, "Sources", "");
        let table = Table::new(&[90, 52, 52]).head(&["Source", "Value", "Total", "Cash"], c);
        for source in &screen.sources {
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell(&source.name),
                    cell(&source.value),
                    cell(format!("{}%", source.total_rate.trim_end_matches('%'))),
                    cell(format!("{}%", source.cash_rate.trim_end_matches('%'))),
                ],
            );
        }
    }
    Ok(())
}

/// The years shown side by side in the income table.
const YEARS: usize = 3;

pub fn income(c: &mut Canvas, db: &Db, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::income_screen(db, today)?;
    let flows = screens::income_lines_screen(db, None, today)?;
    if screen.columns.is_empty() && flows.flow.is_none() {
        return Ok(());
    }
    c.section();
    heading(c, "Income", &format!("All amounts in {}", screen.currency));
    if let Some(text) = &screen.note {
        note(c, text);
    }
    let shown = screen.columns.len().min(YEARS);
    if shown > 0 {
        let widths = vec![78; shown];
        let table = Table::new(&widths);
        let mut head = vec![cell("")];
        head.extend(screen.columns.iter().take(shown).map(|column| {
            let year = cell(column.year.to_string()).bold();
            if column.so_far {
                year.sub("so far")
            } else {
                year
            }
        }));
        table.row(c, RowStyle::Plain, &head);
        for row in &screen.rows {
            let mut cells = vec![cell(&row.label)];
            cells.extend(row.cells.iter().take(shown).map(|figure| {
                let color = if figure.muted {
                    MUTED
                } else if figure.negative {
                    RED
                } else {
                    INK
                };
                cell(with_unit(&row.label, &figure.text)).color(color)
            }));
            let style = match row.kind {
                IncomeTableRowKind::Heading => RowStyle::Top,
                IncomeTableRowKind::Total => RowStyle::Total,
                IncomeTableRowKind::Plain => RowStyle::Plain,
            };
            if row.kind == IncomeTableRowKind::Heading {
                c.need(60);
                cells.truncate(1);
                cells.extend((0..shown).map(|_| cell("")));
            }
            table.row(c, style, &cells);
        }
    }

    // Growth as the table has it, which needs no typed savings.
    if let Some(row) = screen.rows.iter().find(|r| r.label == "Growth") {
        let mut growth: Vec<_> = screen
            .columns
            .iter()
            .zip(&row.cells)
            .take(COLUMNS)
            .filter_map(|(column, figure)| {
                let v = Decimal::from_str(&figure.text.replace([',', '$', '+'], "")).ok()?;
                Some((column.year.to_string(), v, short(v)))
            })
            .collect();
        growth.reverse();
        if growth.len() > 1 {
            c.need(180);
            heading(c, "Net worth growth by year", "");
            columns(c, &growth);
        }
    }

    for (title, diagram) in [("money", &flows.flow), ("rental money", &flows.rental)] {
        let (Some(diagram), Some(name)) = (diagram, &flows.name) else {
            continue;
        };
        heading(c, &format!("Where {name}'s {title} came from and went"), "");
        let most = diagram
            .boxes
            .iter()
            .map(|b| percent(&b.value))
            .max()
            .unwrap_or_default();
        let table = Table::new(&[90]);
        let mut boxes: Vec<_> = diagram.boxes.iter().collect();
        boxes.sort_by_key(|b| b.column);
        for b in boxes {
            c.need(40);
            table.row(
                c,
                RowStyle::Plain,
                &[cell(&b.name), cell(whole(percent(&b.value))).bold()],
            );
            bar(c, percent(&b.value), most, BLUE);
        }
    }
    if let Some(text) = &flows.note {
        note(c, text);
    }
    Ok(())
}

pub fn accounts(c: &mut Canvas, db: &Db, currency: &str, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::accounts_overview(db, today, currency, Grouping::InstitutionType, false)?;
    if screen.sections.is_empty() {
        return Ok(());
    }
    c.section();
    heading(
        c,
        "Accounts",
        &format!("Your share, in {}", screen.display_currency),
    );
    for pair in &screen.missing_rates {
        note(c, &format!("No exchange rate for {pair}."));
    }
    let table = Table::new(&[90]);
    let rows = || {
        screen
            .sections
            .iter()
            .flat_map(|s| s.subsections.iter().flat_map(|sub| &sub.accounts))
    };
    for section in &screen.sections {
        c.need(70);
        table.row(
            c,
            RowStyle::Top,
            &[
                cell(&section.title),
                section.total.as_ref().map_or_else(|| cell("-"), money),
            ],
        );
        for account in section.subsections.iter().flat_map(|s| &s.accounts) {
            // No part of an account number goes into the file.
            let name = &account.name;
            let updated = account.updated_on.as_ref().map_or_else(
                || "No balance yet".to_string(),
                |d| format!("Updated {}", day(d)),
            );
            let share = account.share.as_ref().map_or_else(|| cell("-"), money);
            table.row(c, RowStyle::Sub, &[cell(name).sub(updated), share]);
        }
    }
    if let Some(net) = &screen.net_worth {
        table.row(c, RowStyle::Total, &[cell("Net worth"), money(net)]);
    }

    let general = db.general_securities()?;
    let general: Vec<String> = general.keys().map(ToString::to_string).collect();
    let mut started = false;
    for account in rows() {
        let detail = screens::account_detail(db, &account.id, currency, today)?;
        let Some(entry) = detail.entries.first() else {
            continue;
        };
        // A plain balance is one general holding: nothing to list.
        if entry.holdings.len() < 2
            && entry
                .holdings
                .iter()
                .all(|h| general.contains(&h.security_id))
        {
            continue;
        }
        if !started {
            heading(
                c,
                "Holdings",
                "Whole accounts, not just your share, in the account's currency unless marked",
            );
            started = true;
        }
        c.need(70);
        let table = Table::new(&[100]);
        table.row(
            c,
            RowStyle::Top,
            &[
                cell(&account.name).sub(format!("{} · {}", account.currency, day(&entry.date))),
                entry.total.as_ref().map_or_else(|| cell("No rate"), money),
            ],
        );
        for holding in &entry.holdings {
            let units = holding
                .quantity
                .as_ref()
                .map_or_else(String::new, |q| format!("{q} units"));
            let name = if holding.symbol.is_empty() {
                holding.name.clone()
            } else {
                holding.symbol.clone()
            };
            let mut figure = money(&holding.value);
            if holding.value.currency != account.currency {
                figure = figure.sub(holding.value.currency.clone());
            }
            table.row(c, RowStyle::Sub, &[cell(name).sub(units), figure]);
        }
    }
    Ok(())
}

pub fn plan(c: &mut Canvas, db: &Db, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::plan_screen(db, today)?;
    if screen.to_do.is_empty() && screen.holds.is_empty() && screen.notes.trim().is_empty() {
        return Ok(());
    }
    c.section();
    heading(c, "Plan", "");
    let table = Table::new(&[90]);
    for step in &screen.to_do {
        let name = [step.when.as_str(), step.account.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let (first, sub) = if name.is_empty() {
            (step.what.clone(), String::new())
        } else {
            (name, step.what.clone())
        };
        table.row(
            c,
            RowStyle::Plain,
            &[cell(first).sub(sub), cell(&step.amount)],
        );
    }
    if !screen.holds.is_empty() {
        heading(c, "Don't buy", "");
        for hold in &screen.holds {
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell(format!("{} until {}", hold.what, hold.until))
                        .sub(format!("{} ({})", hold.reason, hold.account)),
                    cell(&hold.left),
                ],
            );
        }
    }
    if !screen.notes.trim().is_empty() {
        heading(c, "Notes", "");
        for line in screen.notes.lines() {
            note(c, line);
        }
    }
    Ok(())
}
