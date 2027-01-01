//! The first pages: the summary, the projection, what changed, allocation and
//! milestones.

use chrono::NaiveDate;
use rust_decimal::Decimal;

use super::canvas::*;
use super::parts::*;
use crate::db::Db;
use crate::screens::{self, Amount, MilestoneKind, ProjectionPoint, ScreenResult, TargetStatus};

pub(super) fn money(a: &Amount) -> Cell {
    cell(whole(value(a)))
}

pub(super) fn change(a: Option<&Amount>) -> Cell {
    match a {
        Some(a) => cell(signed(value(a))).color(gain_color(value(a))).bold(),
        None => cell("-").color(MUTED),
    }
}

/// "Dec 31, 2026" from the screens' `2026-12-31`.
pub(super) fn day(date: &str) -> String {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_or_else(|_| date.to_string(), |d| d.format("%b %-d, %Y").to_string())
}

pub fn summary(c: &mut Canvas, db: &Db, currency: &str, today: NaiveDate) -> ScreenResult<()> {
    let dash = screens::dashboard_screen(db, "all", "all", currency, today)?;
    c.section();
    note(c, &format!("Net worth ({})", dash.display_currency));
    let total = dash
        .net_worth
        .as_ref()
        .map_or_else(|| "-".to_string(), |a| whole(value(a)));
    c.advance(36);
    c.text_at(LEFT, c.y, true, 34, INK, &total);
    c.advance(6);
    if dash.title != "Dashboard" {
        note(c, &dash.title);
    }
    // The dashboard's other notes are about charts that aren't on this page.
    if dash.net_worth.is_none() {
        for pair in &dash.missing_rates {
            note(c, &format!("No exchange rate for {pair}."));
        }
    }
    c.advance(6);

    let table = Table::new(&[130]);
    // A snapshot recorded today has nothing since it, so the change shown is
    // the one since the snapshot before, as on "What changed".
    if let Some(last) = &dash.last_snapshot
        && *last != today.to_string()
    {
        table.row(
            c,
            RowStyle::Plain,
            &[
                cell(format!("Since the last snapshot ({})", day(last))),
                change(dash.since_last_snapshot.as_ref()),
            ],
        );
    }
    if let Some(g) = &dash.growth {
        if dash.last_snapshot.as_deref() == Some(today.to_string().as_str()) {
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell("Since the snapshot before"),
                    change(g.since_previous.as_ref()),
                ],
            );
        }
        for (name, amount) in [
            ("Over the year before the last snapshot", &g.over_year),
            ("Per month, last 2 years", &g.per_month_2y),
            ("Per month, all time", &g.per_month_all_time),
        ] {
            table.row(c, RowStyle::Plain, &[cell(name), change(amount.as_ref())]);
        }
    }

    let milestones = screens::milestones_screen(db, today)?;
    if let Some(text) = &milestones.missing_rate {
        heading(c, "Next milestone", "");
        note(c, text);
    }
    let next = milestones
        .columns
        .iter()
        .position(|m| m.kind == MilestoneKind::Next);
    let net = milestones
        .rows
        .iter()
        .find(|r| r.kind == screens::MilestoneRowKind::NetWorth);
    if let (Some(at), Some(net)) = (next, net) {
        let column = &milestones.columns[at];
        let figures = &net.cells[at];
        heading(c, "Next milestone", &day(&column.date));
        let table = Table::new(&[110, 100]).head(&["Target", "Actual", "Gap"], c);
        let short = figures.gap.starts_with('-');
        table.row(
            c,
            RowStyle::Plain,
            &[
                cell(dollars(&figures.target)).bold(),
                cell(dollars(&figures.actual)).bold(),
                cell(dollars(&figures.gap))
                    .color(if short { RED } else { GREEN })
                    .bold(),
            ],
        );
        if let Some(progress) = &column.progress {
            let done = progress.parse().unwrap_or(Decimal::ZERO);
            bar(c, done, Decimal::ONE, GREEN);
        }
        note(c, &column.headline);
    }

    if let Some(made) = &dash.composition
        && !made.rows.is_empty()
    {
        heading(c, "What it's made of", "");
        let table = Table::new(&[100, 50]);
        for row in &made.rows {
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell(&row.type_name),
                    money(&row.value),
                    cell(row.share.clone().unwrap_or_default()).color(MUTED),
                ],
            );
        }
        table.row(
            c,
            RowStyle::Total,
            &[cell("Net worth"), money(&made.net_worth), cell("")],
        );
    }

    let plan = screens::plan_screen(db, today)?;
    if !plan.to_do.is_empty() || !plan.holds.is_empty() {
        heading(c, "Due next", "");
        let table = Table::new(&[90]);
        for step in plan.to_do.iter().take(2) {
            let name = [step.when.as_str(), step.account.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            table.row(
                c,
                RowStyle::Plain,
                &[
                    cell(if name.is_empty() {
                        step.what.clone()
                    } else {
                        name.clone()
                    })
                    .sub(if name.is_empty() {
                        ""
                    } else {
                        step.what.as_str()
                    }),
                    cell(&step.amount),
                ],
            );
        }
        for hold in &plan.holds {
            note(
                c,
                &format!(
                    "Don't buy {} until {} ({})",
                    hold.what, hold.until, hold.account
                ),
            );
        }
    }
    Ok(())
}

/// The milestones screen's figures ("-1,234", or empty) with a `$`.
fn dollars(text: &str) -> String {
    if text.is_empty() {
        return "-".to_string();
    }
    let text = text.trim_start_matches('$');
    match text.split_at_checked(1) {
        Some((sign @ ("+" | "-"), rest)) => format!("{sign}${}", rest.trim_start_matches('$')),
        _ => format!("${text}"),
    }
}

/// Red when short of a milestone, grey when there is nothing to compare.
fn gap_color(text: &str) -> Color {
    if text.is_empty() {
        MUTED
    } else if text.starts_with('-') {
        RED
    } else {
        GREEN
    }
}

/// A dated figure for a chart.
pub(super) fn dated_value(date: &str, amount: &Amount) -> Option<(NaiveDate, Decimal)> {
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some((date, value(amount)))
}

pub(super) fn dated(points: &[ProjectionPoint]) -> Vec<(NaiveDate, Decimal)> {
    points
        .iter()
        .filter_map(|p| {
            let date = NaiveDate::parse_from_str(&p.date, "%Y-%m-%d").ok()?;
            Some((date, value(&p.value)))
        })
        .collect()
}

pub fn projection(c: &mut Canvas, db: &Db, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::projection_screen(db, "5", None, today)?;
    let Some(lines) = &screen.chart else {
        if let Some(text) = &screen.note {
            c.section();
            heading(c, "Net worth, with targets", "");
            note(c, text);
        }
        return Ok(());
    };
    let (Ok(from), Ok(to)) = (
        NaiveDate::parse_from_str(&lines.from, "%Y-%m-%d"),
        NaiveDate::parse_from_str(&lines.to, "%Y-%m-%d"),
    ) else {
        return Ok(());
    };
    let nothing = [
        &lines.actual,
        &lines.trend,
        &lines.saving,
        &lines.coast,
        &lines.goals,
    ]
    .iter()
    .all(|l| l.iter().all(|p| value(&p.value).is_zero()));
    if nothing && lines.series.is_empty() && lines.target.is_none() {
        return Ok(());
    }
    c.section();
    heading(
        c,
        "Net worth, with targets",
        &format!("Actual to today, then ahead. {}", screen.display_currency),
    );
    let mut names = Vec::new();
    let mut drawn = Vec::new();
    for (name, points, color, dash) in [
        ("Actual", &lines.actual, BRIGHT, &[][..]),
        ("Trend", &lines.trend, BRIGHT, &[5, 3][..]),
        ("Still saving", &lines.saving, BLUE, &[5, 3][..]),
        ("Coast", &lines.coast, ORANGE, &[2, 2][..]),
    ] {
        if !points.is_empty() {
            names.push(Key::line(name, color, dash));
            drawn.push(Line {
                points: dated(points),
                color,
                dash,
            });
        }
    }
    for (i, series) in lines.series.iter().enumerate() {
        let color = [WINE, PURPLE, AMBER, GREY][i % 4];
        names.push(Key::line(&series.name, color, &[]));
        drawn.push(Line {
            points: series
                .points
                .iter()
                .filter_map(|p| {
                    let date = NaiveDate::parse_from_str(&p.date, "%Y-%m-%d").ok()?;
                    Some((date, value(&p.value)))
                })
                .collect(),
            color,
            dash: &[],
        });
    }
    let marks = dated(&lines.goals);
    if !marks.is_empty() {
        names.push(Key::diamond("Milestones", INK));
    }
    // The target never stretches the amount axis far.
    let highest = drawn
        .iter()
        .flat_map(|l| l.points.iter())
        .chain(&marks)
        .map(|p| p.1)
        .max();
    let mut above = None;
    if let (Some(target), Some(highest)) = (&lines.target, highest) {
        let v = value(target);
        if v <= highest * Decimal::new(125, 2) {
            names.push(Key::line(&format!("Target {}", short(v)), GREY, &[6, 3]));
            drawn.push(Line {
                points: vec![(from, v), (to, v)],
                color: GREY,
                dash: &[6, 3],
            });
        } else {
            above = Some(format!("The target, {}, is above the chart.", whole(v)));
        }
    }
    legend(c, &names);
    chart(
        c,
        &Chart {
            from,
            to,
            lines: drawn,
            marks,
            height: 290,
        },
    );
    if let Some(text) = above {
        note(c, &text);
    }
    if let Some(text) = &screen.note {
        note(c, text);
    }

    if let Some(target) = &lines.target {
        heading(c, &format!("Reach {}", whole(value(target))), "");
        let table = Table::new(&[160]);
        for (name, reach) in [
            ("Still saving", &screen.reach_saving),
            ("Coasting (no more saving)", &screen.reach_coast),
            ("On the trend line", &screen.reach_trend),
        ] {
            if let Some(reach) = reach {
                table.row(c, RowStyle::Plain, &[cell(name), cell(reach).bold()]);
            }
        }
        let input = &screen.input;
        let saving = whole(
            input
                .saving
                .replace(',', "")
                .parse()
                .unwrap_or(Decimal::ZERO),
        );
        note(
            c,
            &format!(
                "Saving {saving} a year, growth {}% a year. Inflation not included.",
                input.growth
            ),
        );
    }
    Ok(())
}

pub fn changes(c: &mut Canvas, db: &Db, currency: &str, today: NaiveDate) -> ScreenResult<()> {
    let why = screens::why_screen(db, today, None, None, currency)?;
    let (Some(from), Some(start), Some(end), Some(delta)) =
        (&why.from, &why.start, &why.end, &why.change)
    else {
        if let Some(text) = &why.note {
            c.section();
            heading(c, "What changed", "");
            note(c, text);
        }
        return Ok(());
    };
    c.section();
    heading(
        c,
        "What changed",
        &format!(
            "Since the snapshot of {}. {}",
            day(from),
            why.display_currency
        ),
    );
    c.advance(24);
    c.text_at(
        LEFT,
        c.y,
        true,
        24,
        gain_color(value(delta)),
        &signed(value(delta)),
    );
    c.advance(8);
    let table = Table::new(&[110]);
    table.row(
        c,
        RowStyle::Plain,
        &[cell(format!("Net worth {}", day(from))), money(start)],
    );
    for cause in &why.causes {
        let name = if cause.estimated {
            format!("{} (estimate)", cause.label)
        } else {
            cause.label.clone()
        };
        table.row(c, RowStyle::Top, &[cell(name), change(Some(&cause.amount))]);
        for account in &cause.accounts {
            table.row(
                c,
                RowStyle::Sub,
                &[cell(&account.name), change(Some(&account.amount))],
            );
        }
    }
    table.row(
        c,
        RowStyle::Total,
        &[cell(format!("Net worth {}", day(&why.to))), money(end)],
    );
    Ok(())
}

const CLASS_COLORS: [Color; 8] = [BLUE, ORANGE, BRIGHT, PURPLE, AMBER, WINE, RED, INK];

/// A top-level class's colour, by its place in the list; grey for
/// Unclassified, which has none.
pub(super) fn class_color(index: Option<u32>) -> Color {
    index.map_or(GREY, |i| CLASS_COLORS[i as usize % CLASS_COLORS.len()])
}

pub fn allocation(c: &mut Canvas, db: &Db, currency: &str, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::allocation_screen(db, None, currency, today)?;
    if screen.rows.is_empty() && screen.missing_rate.is_none() {
        return Ok(());
    }
    c.section();
    // With a rate missing the screen doesn't say which targets are in force.
    let targets = match &screen.targets {
        Some(t) => format!("Targets set {}.", day(&t.effective_on)),
        None if screen.missing_rate.is_some() => String::new(),
        None => "No targets set.".to_string(),
    };
    heading(
        c,
        "Allocation",
        &format!("All amounts in {}. {targets}", screen.currency),
    );
    if let Some(text) = &screen.missing_rate {
        note(c, text);
        return Ok(());
    }
    let table =
        Table::new(&[82, 82, 78]).head(&["Class", "You have", "Target", "Against target"], c);
    for row in &screen.rows {
        let against = match (&row.gauge, &row.to_move) {
            (Some(gauge), Some(to_move)) => {
                let v = value(to_move);
                if gauge.status == TargetStatus::On {
                    cell("On target").color(GREEN).bold()
                } else {
                    let color = if gauge.status == TargetStatus::Near {
                        AMBER
                    } else {
                        RED
                    };
                    let word = if v > Decimal::ZERO { "under" } else { "over" };
                    cell(whole(v.abs())).sub(word).color(color).bold()
                }
            }
            _ => cell(""),
        };
        let target = match &row.target_amount {
            Some(a) => money(a).sub(row.target_share_text.clone().unwrap_or_default()),
            None => cell("-").color(MUTED),
        };
        let style = if row.depth == 0 {
            RowStyle::Top
        } else {
            RowStyle::Sub
        };
        table.row(
            c,
            style,
            &[
                cell(&row.label),
                money(&row.amount).sub(row.share_text.clone().unwrap_or_default()),
                target,
                against,
            ],
        );
    }
    if let Some(net) = &screen.net_worth {
        table.row(
            c,
            RowStyle::Total,
            &[cell("Net worth"), money(net), cell(""), cell("")],
        );
    }
    note(
        c,
        "A class inside another is a share of what that one holds.",
    );
    let pie = screens::charts_screen(db, "all", "all", currency, today)?
        .extra_charts
        .allocation_pie;
    let slices: Vec<_> = pie
        .iter()
        .flat_map(|p| &p.slices)
        .map(|s| {
            (
                s.label.clone(),
                value(&s.amount),
                class_color(s.color_index),
            )
        })
        .collect();
    if !slices.is_empty() {
        c.need(170);
        heading(c, "Today's mix", "");
        ring(c, &slices);
    }
    Ok(())
}

pub fn milestones(c: &mut Canvas, db: &Db, today: NaiveDate) -> ScreenResult<()> {
    let screen = screens::milestones_screen(db, today)?;
    if let Some(text) = &screen.missing_rate {
        c.section();
        heading(c, "Milestones", "");
        note(c, text);
        return Ok(());
    }
    if screen.columns.is_empty() {
        return Ok(());
    }
    c.section();
    let next = screen
        .columns
        .iter()
        .position(|m| m.kind == MilestoneKind::Next);
    if let Some(at) = next {
        let column = &screen.columns[at];
        heading(
            c,
            "Next milestone by class",
            &format!(
                "{} · target {} · {}",
                day(&column.date),
                dollars(&column.target),
                column.headline
            ),
        );
        let table = Table::new(&[82, 82, 78]).head(&["Class", "Target", "Actual", "Gap"], c);
        for row in &screen.rows {
            let figures = &row.cells[at];
            let style = match row.kind {
                screens::MilestoneRowKind::Part => RowStyle::Sub,
                screens::MilestoneRowKind::NetWorth => RowStyle::Total,
                _ => RowStyle::Top,
            };
            let gap = gap_color(&figures.gap);
            table.row(
                c,
                style,
                &[
                    cell(&row.label),
                    cell(dollars(&figures.target)),
                    cell(dollars(&figures.actual)),
                    cell(dollars(&figures.gap)).color(gap),
                ],
            );
        }
        note(c, "Gap is actual minus target.");
    }

    let Some(net) = screen
        .rows
        .iter()
        .find(|r| r.kind == screens::MilestoneRowKind::NetWorth)
    else {
        return Ok(());
    };
    heading(c, "All milestones", "Newest first");
    let table = Table::new(&[82, 82, 78]).head(&["Date", "Target", "Actual", "Gap"], c);
    for (column, figures) in screen.columns.iter().zip(&net.cells) {
        let gap = gap_color(&figures.gap);
        let sub = if column.kind == MilestoneKind::Next {
            "next"
        } else {
            ""
        };
        table.row(
            c,
            RowStyle::Plain,
            &[
                cell(day(&column.date)).sub(sub),
                cell(dollars(&figures.target)),
                cell(dollars(&figures.actual)),
                cell(dollars(&figures.gap)).color(gap),
            ],
        );
    }
    Ok(())
}
