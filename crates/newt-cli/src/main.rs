//! `newt-cli`: NeWT's command-line tool.
//!
//! It only parses arguments, calls `newt-core` and prints the result. No
//! rules live here (see AGENTS.md).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::NaiveDate;
use clap::{Parser, Subcommand};
use newt_core::calc::RollupBy;
use newt_core::calc::RollupKey;
use newt_core::fx::{BankOfCanada, FetchOutcome, fetch_usd_cad};
use newt_core::import::{
    ImportMap, compare_with_history, import_workbook, propose_map, read_workbook,
};
use newt_core::model::{FxRate, FxSource};
use newt_core::{Currency, Db, Decimal, Ledger, Money, Queries};

/// The app's bundle identifier, which names its data folder on every platform.
const APP_ID: &str = "io.github.danbujak.newt";

/// NeWT, the net worth tracker.
#[derive(Parser)]
#[command(name = "newt-cli", version = newt_core::version(), about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Draft a map of the spreadsheet's account names to NeWT accounts, to
    /// check and edit before importing.
    ImportMap {
        /// The spreadsheet (.xlsx).
        workbook: PathBuf,
        /// Where to write the map (TOML). Keep it outside the repository.
        #[arg(short, long)]
        out: PathBuf,
        /// Replace the map file if it already exists.
        #[arg(long)]
        force: bool,
    },
    /// Import the spreadsheet's history into the database.
    Import {
        /// The spreadsheet (.xlsx).
        workbook: PathBuf,
        /// The map file made by `newt-cli import-map` and checked by you.
        #[arg(short, long)]
        map: PathBuf,
        #[command(flatten)]
        db: DbArg,
        /// Afterwards, compare every History tab total with NeWT's.
        #[arg(long)]
        check: bool,
    },
    /// Print net worth as of a date, with totals by account type.
    Networth {
        /// The date (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        as_of: Option<NaiveDate>,
        /// The currency to show amounts in.
        #[arg(long, default_value = "CAD")]
        currency: String,
        #[command(flatten)]
        db: DbArg,
    },
    /// List accounts grouped by type, then institution, with their balances.
    Accounts {
        /// The date to show balances for (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        as_of: Option<NaiveDate>,
        /// The currency to show values in.
        #[arg(long, default_value = "CAD")]
        currency: String,
        /// Also list closed accounts and accounts with no entry yet.
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// Summarize one date: net worth, totals, appreciation and growth.
    Growth {
        /// The date to summarize (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        as_of: Option<NaiveDate>,
        #[arg(long, default_value = "CAD")]
        currency: String,
        #[command(flatten)]
        db: DbArg,
    },
    /// Print net worth and growth metrics at every check-in.
    History {
        #[arg(long, default_value = "CAD")]
        currency: String,
        #[command(flatten)]
        db: DbArg,
    },
    /// Rename accounts from a file of `[[rename]]` entries (from, to, and
    /// optionally institution and number_hint), all or none.
    RenameAccounts {
        /// The rename file (TOML).
        file: PathBuf,
        #[command(flatten)]
        db: DbArg,
    },
    /// Fetch, type or show FX rates.
    Fx {
        #[command(subcommand)]
        action: FxCommand,
    },
    /// Write a backup of the whole database to a file, or today's daily backup.
    Backup {
        /// Where to write the backup (.sqlite).
        #[arg(required_unless_present = "daily", conflicts_with = "daily")]
        file: Option<PathBuf>,
        /// Write today's daily backup to the backup folder if it is missing,
        /// and prune old ones.
        #[arg(long)]
        daily: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// Replace all data with a backup, after saving a copy of the current data.
    Restore {
        /// The backup file.
        file: PathBuf,
        /// Don't ask before replacing.
        #[arg(long)]
        yes: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// Export every record to read in another tool.
    Export {
        #[command(subcommand)]
        format: ExportFormat,
    },
}

#[derive(Subcommand)]
enum ExportFormat {
    /// One JSON file.
    Json {
        file: PathBuf,
        #[command(flatten)]
        db: DbArg,
    },
    /// A new folder of CSV files inside the given folder.
    Csv {
        folder: PathBuf,
        #[command(flatten)]
        db: DbArg,
    },
}

#[derive(Subcommand)]
enum FxCommand {
    /// Fetch the USD to CAD rate from the Bank of Canada and save it.
    Fetch {
        /// The date the rate is for (YYYY-MM-DD). Defaults to today. Weekends
        /// and holidays get the previous business day's rate.
        #[arg(long)]
        date: Option<NaiveDate>,
        #[command(flatten)]
        db: DbArg,
        /// Fetch from another server instead of the Bank of Canada (for tests).
        #[arg(long, hide = true)]
        valet_url: Option<String>,
    },
    /// Save a USD to CAD rate you type, overriding a fetched one, or when offline.
    Set {
        /// 1 USD in CAD, for example 1.3750.
        #[arg(long)]
        rate: Decimal,
        /// The date the rate is for (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        date: Option<NaiveDate>,
        #[command(flatten)]
        db: DbArg,
    },
    /// Show the USD to CAD rate a date uses, with its source and date.
    Show {
        /// The date (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        date: Option<NaiveDate>,
        #[command(flatten)]
        db: DbArg,
    },
}

#[derive(clap::Args)]
struct DbArg {
    /// The database file. Defaults to newt.db in NeWT's data folder, the same
    /// file the app uses.
    #[arg(long)]
    db: Option<PathBuf>,
}

impl DbArg {
    fn path(&self) -> Result<PathBuf, String> {
        match &self.db {
            Some(path) => Ok(path.clone()),
            None => default_db_path(),
        }
    }

    fn open(&self) -> Result<Db, String> {
        let path = self.path()?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("can't create {}: {e}", parent.display()))?;
        }
        Db::open(&path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// `newt.db` in the platform's data folder: on macOS
/// `~/Library/Application Support/io.github.danbujak.newt`, on Windows
/// `%APPDATA%\io.github.danbujak.newt`.
fn default_db_path() -> Result<PathBuf, String> {
    dirs::data_dir()
        .map(|dir| dir.join(APP_ID).join("newt.db"))
        .ok_or_else(|| "can't find this computer's data folder: pass --db".to_string())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        None => {
            println!(
                "newt-cli {}. Run `newt-cli --help` for commands.",
                newt_core::version()
            );
            Ok(())
        }
        Some(Command::ImportMap {
            workbook,
            out,
            force,
        }) => import_map(&workbook, &out, force),
        Some(Command::Import {
            workbook,
            map,
            db,
            check,
        }) => import(&workbook, &map, &db, check),
        Some(Command::Networth {
            as_of,
            currency,
            db,
        }) => networth(as_of, &currency, &db),
        Some(Command::History { currency, db }) => history(&currency, &db),
        Some(Command::Accounts {
            as_of,
            currency,
            all,
            db,
        }) => accounts(as_of, &currency, all, &db),
        Some(Command::Growth {
            as_of,
            currency,
            db,
        }) => growth(as_of, &currency, &db),
        Some(Command::RenameAccounts { file, db }) => rename_accounts(&file, &db),
        Some(Command::Fx { action }) => fx(action),
        Some(Command::Backup { file, daily, db }) => backup(file.as_deref(), daily, &db),
        Some(Command::Restore { file, yes, db }) => restore(&file, yes, &db),
        Some(Command::Export { format }) => export(format),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("newt-cli: {message}");
            ExitCode::FAILURE
        }
    }
}

fn import_map(workbook: &Path, out: &Path, force: bool) -> Result<(), String> {
    if out.exists() && !force {
        return Err(format!(
            "{} already exists: pass --force to replace it",
            out.display()
        ));
    }
    let book = read_workbook(workbook).map_err(|e| e.to_string())?;
    let map = propose_map(&book);
    let header = "# NeWT import map. Check every account before importing:\n\
                  # merge accounts whose names changed by moving their names into one\n\
                  # `rows` list, and fix names, types, currencies and tax treatments.\n\
                  # Keep this file outside the repository: it names real accounts.\n\n";
    let body = map.to_toml().map_err(|e| e.to_string())?;
    std::fs::write(out, format!("{header}{body}"))
        .map_err(|e| format!("can't write {}: {e}", out.display()))?;
    println!(
        "Wrote {} accounts from {} snapshots to {}",
        map.accounts.len(),
        book.snapshots.len(),
        out.display()
    );
    Ok(())
}

fn import(workbook: &Path, map_path: &Path, db: &DbArg, check: bool) -> Result<(), String> {
    let book = read_workbook(workbook).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(map_path)
        .map_err(|e| format!("can't read {}: {e}", map_path.display()))?;
    let map = ImportMap::parse(&text).map_err(|e| e.to_string())?;
    let mut db = db.open()?;
    let report = db
        .write(|w| import_workbook(w, &book, &map))
        .map_err(|e| e.to_string())?;
    println!(
        "Imported {} snapshots: {} accounts created, {} check-ins created, {} entries and {} FX rates saved, {} notes added ({} changes written).",
        report.snapshots,
        report.accounts_created,
        report.checkins_created,
        report.entries_saved,
        report.fx_rates_saved,
        report.annotations_created,
        report.changes_written
    );
    if report.entries_removed > 0 || report.accounts_removed > 0 {
        println!(
            "Removed {} entries and {} accounts that the map no longer produces.",
            report.entries_removed, report.accounts_removed
        );
    }
    for warning in &report.warnings {
        println!("  warning: {warning}");
    }
    if check {
        let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
        let rows = compare_with_history(&ledger, &book.history).map_err(|e| e.to_string())?;
        println!(
            "\n{:<12} {:>18} {:<12} {:>18} {:>12}",
            "History", "History total", "Check-in", "NeWT total", "Difference"
        );
        let (mut bad, mut accepted) = (0, 0);
        for r in &rows {
            let mark = if r.matches() {
                ""
            } else if map.accepts(r) {
                accepted += 1;
                "  (accepted)"
            } else {
                bad += 1;
                "  <-- differs"
            };
            println!(
                "{:<12} {:>18} {:<12} {:>18} {:>12}{mark}",
                r.history_date.to_string(),
                r.history_net_worth.round_dp(2).to_string(),
                r.checkin_date.map_or("none".to_string(), |d| d.to_string()),
                r.newt_net_worth
                    .map_or("-".to_string(), |n| n.round_dp(2).to_string()),
                r.difference()
                    .map_or("-".to_string(), |d| d.round_dp(2).to_string()),
            );
        }
        if bad > 0 {
            return Err(format!(
                "{bad} of {} History totals don't match",
                rows.len()
            ));
        }
        if accepted > 0 {
            println!(
                "All {} History totals match, {accepted} with an accepted difference.",
                rows.len()
            );
        } else {
            println!("All {} History totals match.", rows.len());
        }
    }
    Ok(())
}

fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn rename_accounts(file: &Path, db: &DbArg) -> Result<(), String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let renames = newt_core::rename::RenameFile::parse(&text).map_err(|e| e.to_string())?;
    let mut db = db.open()?;
    let report = db
        .write(|w| newt_core::rename::rename_accounts(w, &renames.renames))
        .map_err(|e| e.to_string())?;
    println!(
        "Renamed {} accounts ({} already had their new name).",
        report.renamed, report.unchanged
    );
    Ok(())
}

fn fx(action: FxCommand) -> Result<(), String> {
    match action {
        FxCommand::Fetch {
            date,
            db,
            valet_url,
        } => {
            let date = date.unwrap_or_else(today);
            let mut db = db.open()?;
            let source =
                valet_url.map_or_else(BankOfCanada::new, |url| BankOfCanada::with_base_url(&url));
            let fetched = fetch_usd_cad(&mut db, &source, date).map_err(|e| match e {
                newt_core::Error::Fetch(_) => {
                    format!("{e}, with `newt-cli fx set --rate <rate>`")
                }
                other => other.to_string(),
            })?;
            let stored = &fetched.stored;
            let result = match fetched.outcome {
                FetchOutcome::Saved => "Saved.".to_string(),
                FetchOutcome::Updated => "Updated: the Bank of Canada revised it.".to_string(),
                FetchOutcome::Unchanged => "Already saved.".to_string(),
                FetchOutcome::KeptExisting => format!(
                    "Kept: the Bank of Canada's {} wasn't saved over it.",
                    fetched.bank_rate
                ),
            };
            println!(
                "USD to CAD for {date}: {} ({}, {}). {result}",
                stored.rate,
                stored.source.label(),
                stored.date
            );
            let in_force = &fetched.in_force;
            if in_force.id != stored.id {
                println!(
                    "{date} uses a later rate: {} ({}, {}).",
                    in_force.rate,
                    in_force.source.label(),
                    in_force.date
                );
            }
            Ok(())
        }
        FxCommand::Set { rate, date, db } => {
            let date = date.unwrap_or_else(today);
            let (from, to) = (Currency::USD, Currency::CAD);
            let mut db = db.open()?;
            let r = FxRate::new(date, from, to, rate, FxSource::Manual);
            db.write(|w| w.save_fx_rate(&r))
                .map_err(|e| e.to_string())?;
            println!(
                "Saved {from} to {to} {rate} for {date} ({}).",
                FxSource::Manual.label()
            );
            Ok(())
        }
        FxCommand::Show { date, db } => {
            let date = date.unwrap_or_else(today);
            let (from, to) = (Currency::USD, Currency::CAD);
            let db = db.open()?;
            match db
                .fx_rate_in_force(date, from, to)
                .map_err(|e| e.to_string())?
            {
                Some(r) => println!(
                    "{from} to {to} as of {date}: {} ({}, {})",
                    r.rate,
                    r.source.label(),
                    r.date
                ),
                None => println!(
                    "No {from} to {to} rate on or before {date}. Fetch one with `newt-cli fx fetch` or type one with `newt-cli fx set`."
                ),
            }
            Ok(())
        }
    }
}

fn currency(code: &str) -> Result<Currency, String> {
    Currency::new(&code.to_uppercase()).map_err(|e| e.to_string())
}

fn networth(as_of: Option<NaiveDate>, code: &str, db: &DbArg) -> Result<(), String> {
    let currency = currency(code)?;
    let date = as_of.unwrap_or_else(|| chrono::Local::now().date_naive());
    let db = db.open()?;
    let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
    let v = ledger
        .net_worth(date, currency)
        .map_err(|e| e.to_string())?;
    println!(
        "Net worth on {date}: {currency} {}",
        v.net_worth.amount.round_dp(2)
    );
    let types = db.account_types().map_err(|e| e.to_string())?;
    for (key, total) in v.rollup(RollupBy::AccountType) {
        if let RollupKey::AccountType(id) = key {
            let name = types
                .iter()
                .find(|t| t.id == id)
                .map_or("(unknown type)", |t| t.name.as_str());
            println!("  {name:<16} {:>18}", total.amount.round_dp(2).to_string());
        }
    }
    Ok(())
}

fn history(code: &str, db: &DbArg) -> Result<(), String> {
    let currency = currency(code)?;
    let db = db.open()?;
    let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
    let rows = ledger.history(currency).map_err(|e| e.to_string())?;
    let show = |m: Option<Money>| m.map_or("-".to_string(), |m| m.amount.round_dp(2).to_string());
    println!(
        "{:<12} {:>16} {:>14} {:>14} {:>8} {:>12} {:>12} {:>12}",
        "Date", "Net worth", "Since last", "YoY", "YoY %", "Avg/month", "2y/month", "Now/month"
    );
    for r in rows {
        println!(
            "{:<12} {:>16} {:>14} {:>14} {:>8} {:>12} {:>12} {:>12}",
            r.date.to_string(),
            r.net_worth.amount.round_dp(2).to_string(),
            show(r.change_since_previous),
            show(r.yoy_change),
            r.yoy_percent.map_or("-".to_string(), |p| format!(
                "{}%",
                (p * Decimal::ONE_HUNDRED).round_dp(1)
            )),
            show(r.avg_monthly_since_start),
            show(r.avg_monthly_2y),
            show(r.current_monthly),
        );
    }
    Ok(())
}

/// An amount rounded to cents, with thousands separators: `-1,234.50`.
fn money_text(amount: Decimal) -> String {
    newt_core::screens::money_text(amount)
}

fn percent_text(fraction: Decimal) -> String {
    format!(
        "{}%",
        (fraction * Decimal::ONE_HUNDRED).round_dp(1).normalize()
    )
}

fn accounts(as_of: Option<NaiveDate>, code: &str, all: bool, db: &DbArg) -> Result<(), String> {
    let currency = currency(code)?;
    let date = as_of.unwrap_or_else(|| chrono::Local::now().date_naive());
    let db = db.open()?;
    let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
    let valuation = ledger
        .net_worth(date, currency)
        .map_err(|e| e.to_string())?;
    let values: std::collections::HashMap<_, _> = valuation
        .accounts()
        .into_iter()
        .map(|v| (v.account_id, v))
        .collect();
    let types = db.account_types().map_err(|e| e.to_string())?;
    let mut list: Vec<_> = db
        .accounts()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|a| all || values.contains_key(&a.id))
        .collect();
    let type_of = |a: &newt_core::model::Account| types.iter().find(|t| t.id == a.type_id);
    list.sort_by(|a, b| {
        let key = |x: &newt_core::model::Account| {
            (
                type_of(x).map_or(i64::MAX, |t| t.sort_order),
                type_of(x).map(|t| t.name.clone()),
                x.institution.clone().unwrap_or_default().to_lowercase(),
                x.institution.clone().unwrap_or_default(),
                x.sort_order,
                x.name.to_lowercase(),
            )
        };
        key(a).cmp(&key(b))
    });
    println!("Accounts on {date}, values in {currency}");
    if list.is_empty() {
        println!("  (no accounts)");
    }
    let mut current_type: Option<String> = None;
    let mut current_institution: Option<String> = None;
    let mut type_total = Decimal::ZERO;
    let print_total = |name: &str, total: Decimal| {
        println!(
            "  {:<38} {:>44}",
            format!("Total {name}"),
            money_text(total)
        );
    };
    for a in &list {
        let type_name = type_of(a).map_or("(unknown type)".to_string(), |t| t.name.clone());
        if current_type.as_deref() != Some(type_name.as_str()) {
            if let Some(previous) = &current_type {
                print_total(previous, type_total);
            }
            println!("\n{type_name}");
            current_type = Some(type_name.clone());
            current_institution = None;
            type_total = Decimal::ZERO;
        }
        let institution = a
            .institution
            .clone()
            .unwrap_or_else(|| "No institution".into());
        if current_institution.as_deref() != Some(institution.as_str()) {
            println!("  {institution}");
            current_institution = Some(institution);
        }
        let name = match &a.number_hint {
            Some(hint) => format!("{} ({hint})", a.name),
            None => a.name.clone(),
        };
        match values.get(&a.id) {
            Some(v) => {
                type_total += v.net.amount;
                let held = v
                    .parts
                    .iter()
                    .map(|m| format!("{} {}", m.currency, money_text(m.amount)))
                    .collect::<Vec<_>>()
                    .join(" + ");
                let share = if v.ownership == Decimal::ONE {
                    String::new()
                } else {
                    format!(" x {}", percent_text(v.ownership))
                };
                println!(
                    "    {name:<34} {:<10} {:>28} {:>15}",
                    v.entry_date.to_string(),
                    format!("{held}{share}"),
                    money_text(v.net.amount)
                );
            }
            None => {
                let status = match a.closed_on {
                    Some(closed) if closed <= date => format!("closed {closed}"),
                    _ => "no entry yet".to_string(),
                };
                println!("    {name:<34} {status}");
            }
        }
    }
    if let Some(previous) = &current_type {
        print_total(previous, type_total);
    }
    println!(
        "\nNet worth: {currency} {}",
        money_text(valuation.net_worth.amount)
    );
    Ok(())
}

fn growth(as_of: Option<NaiveDate>, code: &str, db: &DbArg) -> Result<(), String> {
    let currency = currency(code)?;
    let date = as_of.unwrap_or_else(|| chrono::Local::now().date_naive());
    let db = db.open()?;
    let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
    let v = ledger
        .net_worth(date, currency)
        .map_err(|e| e.to_string())?;
    let line = |label: &str, amount: Decimal| {
        println!("  {label:<28} {:>18}", money_text(amount));
    };
    println!("{date}, in {currency}");
    line("Net worth", v.net_worth.amount);
    line("Assets", v.assets().amount);
    line("Liabilities (owed)", v.liabilities().amount);
    line("Book value", v.book_value().amount);
    line("Appreciation", v.appreciation().amount);

    let types = db.account_types().map_err(|e| e.to_string())?;
    println!("\nBy type");
    let mut by_type: Vec<_> = v
        .rollup(RollupBy::AccountType)
        .into_iter()
        .filter_map(|(key, total)| match key {
            RollupKey::AccountType(id) => Some((types.iter().find(|t| t.id == id), total)),
            _ => None,
        })
        .collect();
    by_type.sort_by_key(|(t, _)| t.map(|t| (t.sort_order, t.name.clone())));
    for (t, total) in by_type {
        line(
            t.map_or("(unknown type)", |t| t.name.as_str()),
            total.amount,
        );
    }
    let treatments = db.tax_treatments().map_err(|e| e.to_string())?;
    println!("\nBy tax treatment");
    for (key, total) in v.rollup(RollupBy::TaxTreatment) {
        if let RollupKey::TaxTreatment(id) = key {
            let name = id
                .and_then(|id| treatments.iter().find(|t| t.id == id))
                .map_or("None", |t| t.name.as_str());
            line(name, total.amount);
        }
    }

    println!("\nGrowth");
    match ledger.growth(date, currency).map_err(|e| e.to_string())? {
        None => println!("  No check-in on or before {date} yet."),
        Some(g) => {
            let show = |label: &str, m: Option<Money>| match m {
                Some(m) => line(label, m.amount),
                None => println!("  {label:<28} {:>18}", "-"),
            };
            println!("  {:<28} {:>18}", "Latest check-in", g.date.to_string());
            show("Since the check-in before", g.change_since_previous);
            show("Year over year", g.yoy_change);
            println!(
                "  {:<28} {:>18}",
                "Year over year %",
                g.yoy_percent.map_or("-".to_string(), percent_text)
            );
            show("Per month since the start", g.avg_monthly_since_start);
            show("Per month, last 2 years", g.avg_monthly_2y);
            show("Per month, latest period", g.current_monthly);
        }
    }
    Ok(())
}

fn backup(file: Option<&Path>, daily: bool, db: &DbArg) -> Result<(), String> {
    let mut db = db.open()?;
    if daily {
        let outcome = newt_core::backup::run_daily(
            &mut db,
            newt_core::screens::today(),
            newt_core::screens::now_local(),
        )
        .map_err(|e| e.to_string())?;
        match outcome {
            newt_core::backup::DailyOutcome::Written(path) => {
                println!("Wrote {}", path.display());
            }
            newt_core::backup::DailyOutcome::AlreadyDone => {
                println!("Today's backup is already in the backup folder.");
            }
        }
    } else if let Some(file) = file {
        newt_core::backup::write_backup(&db, file).map_err(|e| e.to_string())?;
        println!("Backed up to {}", file.display());
    }
    Ok(())
}

fn confirm(question: &str) -> Result<bool, String> {
    use std::io::Write;
    print!("{question} [y/N] ");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes" | "Yes"))
}

fn restore(file: &Path, yes: bool, db: &DbArg) -> Result<(), String> {
    use newt_core::backup;
    let summary = backup::inspect(file).map_err(|e| e.to_string())?;
    let path = db.path()?;
    println!(
        "{}: {} accounts, {} entries, {} check-ins, newest change {}.",
        file.display(),
        summary.accounts,
        summary.entries,
        summary.checkins,
        summary.newest_change.as_deref().unwrap_or("none")
    );
    let now = newt_core::screens::now_local();
    let report = match Db::open(&path) {
        Ok(mut open) => {
            if !yes
                && !confirm(&format!(
                    "Replace all data in {} with this backup?",
                    path.display()
                ))?
            {
                println!("Nothing changed.");
                return Ok(());
            }
            backup::restore(&mut open, file, now)
        }
        Err(error) if backup::is_unusable_file(&error) => {
            println!(
                "The database can't be opened ({error}); restoring over it. Close NeWT first."
            );
            if !yes && !confirm(&format!("Replace {} with this backup?", path.display()))? {
                println!("Nothing changed.");
                return Ok(());
            }
            backup::restore_unopenable(&path, file, now)
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }
    .map_err(|e| e.to_string())?;
    println!(
        "Restored. A copy of the previous data is in {}",
        report.safety_copy.display()
    );
    Ok(())
}

fn export(format: ExportFormat) -> Result<(), String> {
    match format {
        ExportFormat::Json { file, db } => {
            let db = db.open()?;
            newt_core::export::write_json(&db, &file, chrono::Utc::now())
                .map_err(|e| e.to_string())?;
            println!("Wrote {}", file.display());
        }
        ExportFormat::Csv { folder, db } => {
            let db = db.open()?;
            let made = newt_core::export::write_csv(&db, &folder, newt_core::screens::today())
                .map_err(|e| e.to_string())?;
            println!("Wrote {}", made.display());
        }
    }
    Ok(())
}
