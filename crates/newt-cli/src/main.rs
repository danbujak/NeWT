//! `newt`: NeWT's command-line tool.
//!
//! It only parses arguments, calls `newt-core` and prints the result. No
//! rules live here (see AGENTS.md).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::NaiveDate;
use clap::{Parser, Subcommand};
use newt_core::calc::RollupBy;
use newt_core::calc::RollupKey;
use newt_core::import::{
    ImportMap, compare_with_history, import_workbook, propose_map, read_workbook,
};
use newt_core::{Currency, Db, Decimal, Ledger, Money, Queries};

/// The app's bundle identifier, which names its data folder on every platform.
const APP_ID: &str = "io.github.danbujak.newt";

/// NeWT, the net worth tracker.
#[derive(Parser)]
#[command(name = "newt", version = newt_core::version(), about)]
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
        /// The map file made by `newt import-map` and checked by you.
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
    /// Print net worth and growth metrics at every check-in.
    History {
        #[arg(long, default_value = "CAD")]
        currency: String,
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
    fn open(&self) -> Result<Db, String> {
        let path = match &self.db {
            Some(path) => path.clone(),
            None => default_db_path()?,
        };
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
                "newt {}. Run `newt --help` for commands.",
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
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("newt: {message}");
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
