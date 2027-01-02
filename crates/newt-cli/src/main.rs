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
use newt_core::calc::{Allocation, AllocationClass};
use newt_core::fx::{
    BankOfCanada, FetchOutcome, bank_rate_for, dates_without_rate, fetch_usd_cad, save_bank_rates,
};
use newt_core::ids::RetirementRunId;
use newt_core::import::{
    ImportMap, compare_with_history, import_workbook, propose_map, read_workbook,
};
use newt_core::model::{AssetClass, FxRate, FxSource, PartKind};
use newt_core::past_mix::PastMixPeriod;
use newt_core::restate::{Selection, dates_to_restate, preview_restate, restate};
use newt_core::retirement_plans::{self, InvestedAs, Plan, SavedRun};
use newt_core::screens::{IncomeRatesWanted, fetch_income_rates, save_income_rates};
use newt_core::simulation;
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
    /// List the asset classes, with the classes below each.
    AssetClasses {
        #[command(flatten)]
        db: DbArg,
    },
    /// List the securities (funds, stocks, cash) holdings can use.
    Securities {
        #[command(flatten)]
        db: DbArg,
    },
    /// Show what an account held on its latest entry on or before a date.
    Holdings {
        /// The account's name.
        #[arg(long)]
        account: String,
        /// Only the account with this institution.
        #[arg(long)]
        institution: Option<String>,
        /// The date (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        as_of: Option<NaiveDate>,
        #[command(flatten)]
        db: DbArg,
    },
    /// Show net worth split by asset class.
    Allocation {
        /// The date (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        as_of: Option<NaiveDate>,
        #[arg(long, default_value = "CAD")]
        currency: String,
        /// Also compare with the targets in force on the date.
        #[arg(long)]
        targets: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// List the sets of target shares.
    Targets {
        #[command(flatten)]
        db: DbArg,
    },
    /// Fold one account into another, with its history (after a safety backup).
    MergeAccounts {
        /// The account to fold in (it is removed).
        #[arg(long = "from")]
        from: String,
        /// The account it goes into.
        #[arg(long = "into")]
        into: String,
        #[arg(long)]
        from_institution: Option<String>,
        #[arg(long)]
        into_institution: Option<String>,
        /// Show what would change without saving anything.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// Change the old CAD figures of USD accounts to USD, keeping each number
    /// (after a safety backup). See spec 034.
    RestateUsd {
        /// The last entry date to change (YYYY-MM-DD).
        #[arg(long)]
        through: NaiveDate,
        /// The first entry date to change.
        #[arg(long)]
        from: Option<NaiveDate>,
        /// Only this kind of balance (cash, invested or other); repeat for
        /// more. Every kind if left out.
        #[arg(long = "kind", value_parser = ["cash", "invested", "other"])]
        kinds: Vec<String>,
        /// Only this account; repeat for more. Every USD asset account if left
        /// out; a debt changes only when its account is named.
        #[arg(long = "account")]
        accounts: Vec<String>,
        /// Show what would change without saving anything.
        #[arg(long)]
        dry_run: bool,
        /// Where to fetch the rates from.
        #[arg(long, hide = true)]
        valet_url: Option<String>,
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
    /// Bring in goal targets and past actuals from a file (after a safety
    /// backup). The listed years' figures are replaced.
    ImportGoals {
        /// The goals file (TOML). Keep it outside the repository.
        file: PathBuf,
        /// Also create the buckets the file names that aren't there.
        #[arg(long)]
        create_buckets: bool,
        /// Show what would change without saving anything.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// Set up blank income rows to fill in, from a file (after a safety
    /// backup). No amount is written or changed.
    AddIncomeRows {
        /// The rows file (TOML). Keep it outside the repository.
        file: PathBuf,
        /// Show what would change without saving anything.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// Bring in yearly income figures and lines from a file (after a safety
    /// backup). The listed years' figures and lines are replaced.
    ImportIncome {
        /// The income file (TOML). Keep it outside the repository.
        file: PathBuf,
        /// Show what would change without saving anything.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        db: DbArg,
        /// Another Bank of Canada Valet address (for tests).
        #[arg(long, value_name = "URL", hide = true)]
        valet_url: Option<String>,
    },
    /// Replace the past asset mix with a file's (after a safety backup).
    ImportPastMix {
        /// The past mix file (TOML). Keep it outside the repository.
        file: PathBuf,
        /// Show what would change without saving anything.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        db: DbArg,
    },
    /// Show the projection chart's fields, or save the ones given.
    Projection {
        #[command(flatten)]
        fields: ProjectionArgs,
        #[command(flatten)]
        db: DbArg,
    },
    /// Show the retirement levels, sources and what a year pays (spec 031).
    Retirement {
        #[command(flatten)]
        db: DbArg,
    },
    /// Simulate a retirement plan (spec 048). Fields given here change the
    /// run, and are kept only with --save-plan.
    Simulate {
        #[command(flatten)]
        plan: PlanArgs,
        #[command(flatten)]
        db: DbArg,
    },
    /// Replace the retirement levels, sources and home with a file's.
    ImportRetirement {
        /// The TOML file. Keep it outside the repository.
        file: PathBuf,
        /// Say what would be saved and save nothing.
        #[arg(long)]
        dry_run: bool,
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
    /// Fetch a rate for every snapshot and entry date that has none (after a
    /// safety backup).
    Fill {
        /// Show the rates without saving them.
        #[arg(long)]
        dry_run: bool,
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

/// Amounts are a year, in today's CAD; rates are percents.
#[derive(clap::Args)]
struct PlanArgs {
    /// The saved plan to start from, by name. Defaults to the first one.
    #[arg(long)]
    plan: Option<String>,
    #[arg(long)]
    retire_at: Option<u32>,
    /// The age the money must last to.
    #[arg(long)]
    last_age: Option<u32>,
    /// Must-have spending, after tax.
    #[arg(long)]
    must: Option<Decimal>,
    /// Nice-to-have spending, after tax.
    #[arg(long)]
    nice: Option<Decimal>,
    /// Saved each year until retiring; the projection's saving if never set.
    #[arg(long)]
    saving: Option<Decimal>,
    #[arg(long)]
    tax: Option<Decimal>,
    /// How much of nice-to-have is cut in bad times.
    #[arg(long)]
    cut_by: Option<Decimal>,
    /// How far below their high savings are when it is cut.
    #[arg(long)]
    cut_below: Option<Decimal>,
    #[arg(long)]
    no_cuts: bool,
    /// Invested as the target allocation rather than today's mix.
    #[arg(long)]
    targets: bool,
    /// How much lower than history returns are, a year.
    #[arg(long)]
    lower: Option<Decimal>,
    /// Also show retiring into this year of history.
    #[arg(long)]
    year: Option<i32>,
    /// Keep the plan with the fields given here.
    #[arg(long)]
    save_plan: bool,
    /// Keep the result under the saved plan.
    #[arg(long)]
    save_result: bool,
}

/// The Projection fields (spec 030). Amounts are CAD and growth is a percent.
/// An empty value clears a field.
#[derive(clap::Args)]
struct ProjectionArgs {
    #[arg(long)]
    target: Option<String>,
    #[arg(long, allow_hyphen_values = true)]
    saving: Option<String>,
    #[arg(long, allow_hyphen_values = true)]
    growth: Option<String>,
    #[arg(long)]
    birth_year: Option<String>,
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
        Some(Command::AssetClasses { db }) => asset_classes(&db),
        Some(Command::Securities { db }) => securities(&db),
        Some(Command::Holdings {
            account,
            institution,
            as_of,
            db,
        }) => holdings(&account, institution.as_deref(), as_of, &db),
        Some(Command::Allocation {
            as_of,
            currency,
            targets,
            db,
        }) => allocation(as_of, &currency, targets, &db),
        Some(Command::Targets { db }) => targets(&db),
        Some(Command::MergeAccounts {
            from,
            into,
            from_institution,
            into_institution,
            dry_run,
            db,
        }) => merge_accounts(
            (&from, from_institution.as_deref()),
            (&into, into_institution.as_deref()),
            dry_run,
            &db,
        ),
        Some(Command::RestateUsd {
            through,
            from,
            kinds,
            accounts,
            dry_run,
            valet_url,
            db,
        }) => {
            let kinds = kinds
                .iter()
                .map(|k| match k.as_str() {
                    "cash" => PartKind::Cash,
                    "invested" => PartKind::Invested,
                    _ => PartKind::Other,
                })
                .collect();
            let selection = Selection {
                from,
                through,
                kinds,
                accounts,
            };
            restate_usd(selection, dry_run, valet_url, &db)
        }
        Some(Command::RenameAccounts { file, db }) => rename_accounts(&file, &db),
        Some(Command::ImportGoals {
            file,
            create_buckets,
            dry_run,
            db,
        }) => import_goals(&file, create_buckets, dry_run, &db),
        Some(Command::ImportIncome {
            file,
            dry_run,
            db,
            valet_url,
        }) => import_income(&file, dry_run, &db, valet_url),
        Some(Command::AddIncomeRows { file, dry_run, db }) => add_income_rows(&file, dry_run, &db),
        Some(Command::ImportPastMix { file, dry_run, db }) => import_past_mix(&file, dry_run, &db),
        Some(Command::Projection { fields, db }) => projection(fields, &db),
        Some(Command::Retirement { db }) => retirement(&db),
        Some(Command::Simulate { plan, db }) => simulate(plan, &db),
        Some(Command::ImportRetirement { file, dry_run, db }) => {
            import_retirement(&file, dry_run, &db)
        }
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
    if check && newt_core::import::import_is_blocked(&db).map_err(|e| e.to_string())? {
        println!(
            "This database has holdings or merged accounts, so nothing is imported; comparing what is stored with the spreadsheet's history."
        );
    } else {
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

fn asset_classes(db: &DbArg) -> Result<(), String> {
    let db = db.open()?;
    let classes = db.asset_classes().map_err(|e| e.to_string())?;
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        println!("{}", top.name);
        for child in classes.iter().filter(|c| c.parent_id == Some(top.id)) {
            println!("  {}", child.name);
        }
    }
    Ok(())
}

fn securities(db: &DbArg) -> Result<(), String> {
    let db = db.open()?;
    let classes = db.asset_classes().map_err(|e| e.to_string())?;
    println!(
        "{:<8} {:<9} {:<28} {:<10} {:<4} Class",
        "Symbol", "Exchange", "Name", "Kind", "Cur."
    );
    for s in db.securities().map_err(|e| e.to_string())? {
        let class = classes
            .iter()
            .find(|c| c.id == s.asset_class_id)
            .map_or("?", |c| c.name.as_str());
        println!(
            "{:<8} {:<9} {:<28} {:<10} {:<4} {}",
            s.symbol.as_deref().unwrap_or("-"),
            s.exchange.as_deref().unwrap_or("-"),
            s.name,
            s.kind,
            s.currency,
            class
        );
    }
    Ok(())
}

fn holdings(
    account: &str,
    institution: Option<&str>,
    as_of: Option<NaiveDate>,
    db: &DbArg,
) -> Result<(), String> {
    let db = db.open()?;
    let date = as_of.unwrap_or_else(today);
    let account = newt_core::merge::find_account(&db, account, institution, None)
        .map_err(|e| e.to_string())?;
    let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
    let Some(entry) = ledger.latest_entry(account.id, date) else {
        println!("{} has no entry on or before {date}.", account.name);
        return Ok(());
    };
    println!("{}  {}", entry.date, account.name);
    let parts = entry
        .parts
        .iter()
        .map(|p| format!("{} {}", p.kind, money(p.value)))
        .collect::<Vec<_>>()
        .join(", ");
    if entry.holdings.is_empty() {
        println!("No holdings recorded. Parts: {parts}");
        return Ok(());
    }
    let securities = db.securities().map_err(|e| e.to_string())?;
    let general = db.general_securities().map_err(|e| e.to_string())?;
    for h in &entry.holdings {
        if let Some((kind, currency)) = general.get(&h.security_id) {
            println!(
                "{:<6} {:<28} {:>14} {currency}",
                "",
                format!("General {kind}"),
                money_text(h.value)
            );
            continue;
        }
        let s = securities.iter().find(|s| s.id == h.security_id);
        println!(
            "{:<6} {:<28} {:>14} {}{}",
            s.and_then(|s| s.symbol.as_deref()).unwrap_or(""),
            s.map_or("?", |s| s.name.as_str()),
            money_text(h.value),
            s.map_or(String::new(), |s| s.currency.to_string()),
            h.quantity
                .map_or(String::new(), |q| format!("   {} units", q.normalize()))
        );
    }
    println!("Parts: {parts}");
    Ok(())
}

fn money(m: Money) -> String {
    format!("{} {}", money_text(m.amount), m.currency)
}

fn allocation(
    as_of: Option<NaiveDate>,
    code: &str,
    with_targets: bool,
    db: &DbArg,
) -> Result<(), String> {
    use newt_core::calc::{ClassAmount, compare_with_targets};
    let currency = currency(code)?;
    let date = as_of.unwrap_or_else(today);
    let db = db.open()?;
    let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
    let alloc = ledger
        .allocation_with_past_mix(date, currency, today())
        .map_err(|e| e.to_string())?;
    let set = if with_targets {
        db.target_set_in_force(date).map_err(|e| e.to_string())?
    } else {
        None
    };
    let comparison = compare_with_targets(&alloc, set.as_ref());
    let name = |c: AllocationClass| class_label(&alloc.classes, c);
    let share = |s: Option<Decimal>| s.map_or(String::new(), percent_text);
    let line = |indent: &str, c: &ClassAmount| {
        let target = match c.class {
            AllocationClass::Class(id) => comparison.lines.iter().find(|l| l.class == id),
            _ => None,
        };
        println!(
            "{:<28} {:>16} {:>7} {:>7} {:>16}",
            format!("{indent}{}", name(c.class)),
            marked(c.estimated, money_text(c.amount.amount)),
            share(c.share),
            target.map_or(String::new(), |t| percent_text(t.target_share.value())),
            target
                .and_then(|t| t.to_move)
                .map_or(String::new(), |m| marked(
                    c.estimated,
                    signed_text(m.amount)
                ))
        );
    };
    if with_targets && set.is_none() {
        println!("No targets are in force on {date}.");
    }
    println!(
        "{:<28} {:>16} {:>7} {:>7} {:>16}",
        "Class", "Amount", "Share", "Target", "Move"
    );
    for row in &alloc.rows {
        line("", &row.top);
        for child in &row.children {
            line("  ", child);
        }
    }
    // Targets for classes that have no value yet.
    for t in &comparison.lines {
        let shown = alloc.rows.iter().any(|r| {
            r.top.class == AllocationClass::Class(t.class)
                || r.children
                    .iter()
                    .any(|c| c.class == AllocationClass::Class(t.class))
        });
        if !shown {
            println!(
                "{:<28} {:>16} {:>7} {:>7} {:>16}",
                format!(
                    "{}{}",
                    if t.level == 2 { "  " } else { "" },
                    alloc
                        .classes
                        .iter()
                        .find(|c| c.id == t.class)
                        .map_or("?", |c| c.name.as_str())
                ),
                money_text(t.actual_amount.amount),
                "",
                percent_text(t.target_share.value()),
                t.to_move.map_or(String::new(), |m| signed_text(m.amount))
            );
        }
    }
    println!(
        "{:<28} {:>16}",
        "Net worth",
        money_text(alloc.net_worth.amount)
    );
    if alloc.rows.iter().any(|r| r.top.estimated) {
        println!("≈ Estimate");
    }
    Ok(())
}

fn class_label(classes: &[AssetClass], class: AllocationClass) -> String {
    let name_of = |id| {
        classes
            .iter()
            .find(|c| c.id == id)
            .map_or("?", |c| c.name.as_str())
    };
    match class {
        AllocationClass::Class(id) => name_of(id).to_string(),
        AllocationClass::NotSplit(id) => format!("{} (not split)", name_of(id)),
        AllocationClass::Unclassified => "Unclassified".to_string(),
    }
}

/// "≈ " before an amount that includes money placed by the past mix.
fn marked(estimated: bool, amount: String) -> String {
    if estimated {
        format!("≈ {amount}")
    } else {
        amount
    }
}

/// Each snapshot date in a range, split as it is now and as the file's mix
/// would make it.
fn preview_past_mix(db: &Db, periods: &[PastMixPeriod]) -> Result<(), String> {
    let today = today();
    let ledger = Ledger::load(db)
        .map_err(|e| e.to_string())?
        .with_past_mix(periods.to_vec());
    let dates = ledger
        .checkin_dates()
        .iter()
        .filter(|&&d| d < today && periods.iter().any(|p| p.from <= d && d <= p.to));
    for &date in dates {
        let split = ledger.allocation(date, Currency::CAD).and_then(|before| {
            let after = ledger.allocation_with_past_mix(date, Currency::CAD, today)?;
            Ok((before, after))
        });
        let (before, after) = match split {
            Ok(split) => split,
            Err(e) => {
                println!("\n{date}: {e}");
                continue;
            }
        };
        println!(
            "\n{date}  net worth {} CAD",
            money_text(after.net_worth.amount)
        );
        println!("{:<28} {:>16} {:>18}", "Class", "Before", "After");
        let lines = |a: &Allocation| -> Vec<(AllocationClass, bool, Decimal, bool)> {
            a.rows
                .iter()
                .flat_map(|r| {
                    std::iter::once((&r.top, false)).chain(r.children.iter().map(|c| (c, true)))
                })
                .map(|(c, below)| (c.class, below, c.amount.amount, c.estimated))
                .collect()
        };
        let (old, new) = (lines(&before), lines(&after));
        // The new lines, then any class that no longer has money.
        let gone = old.iter().filter(|o| new.iter().all(|n| n.0 != o.0));
        for &(class, below, ..) in new.iter().chain(gone) {
            let was = old.iter().find(|l| l.0 == class);
            let is = new.iter().find(|l| l.0 == class);
            println!(
                "{:<28} {:>16} {:>18}",
                format!(
                    "{}{}",
                    if below { "  " } else { "" },
                    class_label(&after.classes, class)
                ),
                money_text(was.map_or(Decimal::ZERO, |l| l.2)),
                is.map_or_else(
                    || money_text(Decimal::ZERO),
                    |l| marked(l.3, money_text(l.2))
                )
            );
        }
    }
    Ok(())
}

/// An amount with an explicit sign: `+50,000.00`, `-35,000.00`.
fn signed_text(amount: Decimal) -> String {
    let text = money_text(amount);
    if amount > Decimal::ZERO {
        format!("+{text}")
    } else {
        text
    }
}

fn targets(db: &DbArg) -> Result<(), String> {
    let db = db.open()?;
    let classes = db.asset_classes().map_err(|e| e.to_string())?;
    let sets = db.target_sets().map_err(|e| e.to_string())?;
    if sets.is_empty() {
        println!("No targets are set.");
        return Ok(());
    }
    let describe = |parent: Option<newt_core::ids::AssetClassId>,
                    set: &newt_core::model::TargetSet| {
        classes
            .iter()
            .filter(|c| c.parent_id == parent)
            .filter_map(|c| {
                set.lines
                    .iter()
                    .find(|l| l.asset_class_id == c.id)
                    .map(|l| format!("{} {}", c.name, percent_text(l.share.value())))
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    println!("{:<12} Lines", "Effective");
    for set in &sets {
        let mut text = describe(None, set);
        let below: Vec<String> = classes
            .iter()
            .filter(|c| c.parent_id.is_none())
            .filter_map(|top| {
                let kids: Vec<String> = classes
                    .iter()
                    .filter(|c| c.parent_id == Some(top.id))
                    .filter_map(|c| {
                        set.lines
                            .iter()
                            .find(|l| l.asset_class_id == c.id)
                            .map(|l| format!("{} {}", c.name, percent_text(l.share.value())))
                    })
                    .collect();
                (!kids.is_empty()).then(|| format!("{}: {}", top.name, kids.join(", ")))
            })
            .collect();
        if !below.is_empty() {
            text.push_str(&format!(" ({})", below.join("; ")));
        }
        println!("{:<12} {text}", set.effective_on);
    }
    Ok(())
}

fn merge_accounts(
    from: (&str, Option<&str>),
    into: (&str, Option<&str>),
    dry_run: bool,
    db: &DbArg,
) -> Result<(), String> {
    use newt_core::merge::{find_account, merge_accounts};
    let mut db = db.open()?;
    let source = find_account(&db, from.0, from.1, None).map_err(|e| e.to_string())?;
    let target = find_account(&db, into.0, into.1, None).map_err(|e| e.to_string())?;
    let report = if dry_run {
        newt_core::merge::preview_merge(&mut db, source.id, target.id).map_err(|e| e.to_string())?
    } else {
        let copy = newt_core::backup::write_safety_copy(
            &db,
            "before-merge",
            newt_core::screens::now_local(),
        )
        .map_err(|e| e.to_string())?;
        println!("Safety backup: {}", copy.display());
        db.write(|w| merge_accounts(w, source.id, target.id))
            .map_err(|e| e.to_string())?
    };
    println!(
        "{}Merging \"{}\" into \"{}\":",
        if dry_run { "Dry run. " } else { "" },
        source.name,
        target.name
    );
    let list = |parts: &[Money]| {
        if parts.is_empty() {
            "nothing".to_string()
        } else {
            parts
                .iter()
                .map(|m| money(*m))
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    for d in &report.dates {
        println!("  {}  {}  ->  {}", d.date, list(&d.before), list(&d.after));
    }
    println!(
        "{} entries added, {} updated, {} removed with the old account.",
        report.entries_added, report.entries_updated, report.entries_deleted
    );
    if report.target_has_book_value {
        println!(
            "Note: the account merged into has a cost basis, which was kept, so its appreciation goes up by the cash merged in."
        );
    }
    if dry_run {
        println!("Nothing was saved.");
    } else {
        println!("Net worth and the totals by kind are unchanged on every date.");
    }
    Ok(())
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

fn projection(given: ProjectionArgs, db: &DbArg) -> Result<(), String> {
    use newt_core::screens;
    let mut db = db.open()?;
    let mut input = screens::projection_input(&db).map_err(|e| e.message)?;
    let mut shown = input.clone();
    let mut changed = false;
    for (field, was, value) in [
        (&mut input.target, &mut shown.target, given.target),
        (&mut input.saving, &mut shown.saving, given.saving),
        (&mut input.growth, &mut shown.growth, given.growth),
        (
            &mut input.birth_year,
            &mut shown.birth_year,
            given.birth_year,
        ),
    ] {
        if let Some(value) = value {
            // A figure given here is stored as given, in CAD.
            if !value.is_empty() {
                was.clear();
            }
            *field = value;
            changed = true;
        }
    }
    if changed {
        screens::save_projection(&mut db, &input, &shown, "CAD", screens::today())
            .map_err(|e| format!("{}: {}", e.field.unwrap_or_default(), e.message))?;
        input = screens::projection_input(&db).map_err(|e| e.message)?;
    }
    for (name, value) in [
        ("target", input.target),
        ("saving", input.saving),
        ("growth", input.growth),
        ("birth-year", input.birth_year),
    ] {
        println!("{name}: {value}");
    }
    Ok(())
}

fn retirement(db: &DbArg) -> Result<(), String> {
    use newt_core::screens;
    let db = db.open()?;
    let screen = screens::retirement_screen(&db, screens::today()).map_err(|e| e.message)?;
    println!("Amounts in {}.", screen.currency);
    if let Some(note) = &screen.missing_rate {
        println!("{note}");
    }
    println!("Levels:");
    for l in &screen.levels {
        println!(
            "  {}  {}  {}",
            l.name,
            l.income,
            l.status.as_deref().unwrap_or("-")
        );
    }
    println!("Sources:");
    for s in &screen.sources {
        println!(
            "  {}  {}  total {}%  cash {}%",
            s.name, s.value, s.total_rate, s.cash_rate
        );
    }
    if !screen.incomes.is_empty() {
        println!("Pensions and other income:");
        for i in &screen.incomes {
            let until = i
                .end_age
                .map_or_else(String::new, |a| format!(" until {a}"));
            println!(
                "  {}  {} from age {}{until}  today {}",
                i.name,
                i.amount,
                i.start_age,
                i.counts.as_deref().unwrap_or("-")
            );
        }
    }
    if !screen.moved.is_empty() {
        println!("Check the source of: {}.", screen.moved.join(", "));
    }
    println!("A year pays:");
    for step in &screen.steps {
        println!("  {}  {}", step.name, step.total);
    }
    if let Some(later) = screen.current.as_ref().and_then(|c| c.later.as_ref()) {
        println!("With pensions from {}: {} a year.", later.age, later.yearly);
    }
    Ok(())
}

/// The plan to run: the saved one asked for, with the fields given changed.
/// Also says whether it is exactly as saved.
fn plan_to_run(db: &Db, args: &PlanArgs) -> Result<(Plan, bool), String> {
    let mut saved = retirement_plans::plans(db).map_err(|e| e.to_string())?;
    let found = match &args.plan {
        Some(name) => saved
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(name.trim())),
        None => (!saved.is_empty()).then_some(0),
    };
    let stored = found.map(|at| saved[at].clone());
    let mut plan = match found {
        Some(at) => saved.swap_remove(at),
        None => {
            let name = args.plan.clone().unwrap_or_else(|| "Plan 1".to_string());
            if args.plan.is_some() && !args.save_plan {
                return Err(format!("no plan called \"{name}\""));
            }
            Plan {
                // After the plans there are, so the default stays the first.
                sort_order: saved.iter().map(|p| p.sort_order + 1).max().unwrap_or(0),
                ..Plan::new(name)
            }
        }
    };
    let cad = |v| Money::new(v, Currency::CAD);
    let fraction = |v: Decimal| v / Decimal::ONE_HUNDRED;
    plan.retire_age = args.retire_at.or(plan.retire_age);
    plan.last_age = args.last_age.unwrap_or(plan.last_age);
    plan.must = args.must.map(cad).or(plan.must);
    plan.nice = args.nice.map_or(plan.nice, cad);
    plan.saving = args.saving.map(cad).or(plan.saving);
    plan.tax_rate = args.tax.map_or(plan.tax_rate, fraction);
    plan.cut_by = args.cut_by.map_or(plan.cut_by, fraction);
    plan.cut_below = args.cut_below.map_or(plan.cut_below, fraction);
    if args.no_cuts {
        plan.cut_on = false;
    } else if args.cut_by.is_some() || args.cut_below.is_some() {
        plan.cut_on = true;
    }
    if args.targets {
        plan.invested_as = InvestedAs::Targets;
    }
    plan.lower_returns = args.lower.map_or(plan.lower_returns, fraction);
    let unchanged = stored.as_ref() == Some(&plan);
    Ok((plan, unchanged))
}

fn simulate(args: PlanArgs, db: &DbArg) -> Result<(), String> {
    use newt_core::screens;
    let mut db = db.open()?;
    let (plan, as_saved) = plan_to_run(&db, &args)?;
    if args.save_plan {
        db.write(|w| w.save_plan(&plan))
            .map_err(|e| e.to_string())?;
    }
    if args.save_result && !(as_saved || args.save_plan) {
        return Err("a result is kept under the plan as saved: add --save-plan".to_string());
    }
    let currency = match screens::dashboard_currency(&db)
        .map_err(|e| e.message)?
        .as_str()
    {
        "USD" => Currency::USD,
        _ => Currency::CAD,
    };
    let today = screens::today();
    let ledger = Ledger::load(&db).map_err(|e| e.to_string())?;
    let prepared = retirement_plans::prepare(&db, &ledger, &plan, today, currency)
        .map_err(|e| e.to_string())?
        .map_err(|missing| missing.message().to_string())?;
    let inputs = &prepared.inputs;
    let history = simulation::history();
    let outcome = simulation::simulate(inputs, &history, simulation::RUNS)
        .ok_or("there is no year to simulate")?;

    let money = |v: Decimal| v.round_dp(0).to_string();
    // Rounded down, so 100% means every run.
    let percent = |v: Decimal| format!("{}%", (v * Decimal::ONE_HUNDRED).floor());
    let path = |p: &simulation::Path| match p.out_at {
        Some(age) => format!("runs out at {age}"),
        None => format!("{} left", money(p.left())),
    };
    println!(
        "{}: amounts in {currency}, today's money. Age {}, retiring at {}, to {}.",
        plan.name, inputs.age, inputs.retire_age, inputs.last_age
    );
    println!(
        "Starting savings {}, saving {} a year, spending {} and {} a year.",
        money(inputs.savings),
        money(inputs.saving),
        money(inputs.must),
        money(inputs.nice)
    );
    for (behaviour, share) in &inputs.mix.shares {
        let share = (*share * Decimal::ONE_HUNDRED).round_dp(0);
        println!("  {}  {share}%", behaviour.as_str());
    }
    for (class, amount) in &prepared.left_out {
        println!("  left out: {class}  {}", money(*amount));
    }
    let random = &outcome.random;
    println!(
        "Random markets: the money lasts in {} of runs ({} without cuts).",
        percent(random.chance),
        percent(random.chance_without_cuts)
    );
    println!(
        "  Typical years with cuts {}, longest run of them {}.",
        random.cut_years, random.longest_cut
    );
    if let Some(age) = random.out_at {
        println!("  When it runs out, it is typically at {age}.");
    }
    println!(
        "  Savings at retirement, typical: {}.",
        money(random.at_retirement)
    );
    let past = &outcome.past;
    println!(
        "Past markets: lasts {} years in {} of {} starting years ({} without cuts).",
        past.years,
        past.lasted,
        past.runs.len(),
        past.lasted_without_cuts
    );
    for (name, run) in [
        ("best", past.best()),
        ("middle", past.middle()),
        ("bad", past.bad()),
        ("worst", past.worst()),
    ] {
        if let Some(run) = run {
            println!("  {name}: {}  {}", run.year, path(&run.path));
        }
    }
    if let Some(year) = args.year {
        let run = simulation::picked_year(inputs, &history, year, random.at_retirement)
            .ok_or_else(|| format!("history has no year {year}"))?;
        println!(
            "  picked: {}  {}  ({} years covered)",
            run.year,
            path(&run.path),
            run.covered
        );
    }
    println!("Chance by retirement age (down) and spending a year (across):");
    let grid = simulation::grid(inputs, &history, simulation::CELL_RUNS);
    if let Some(row) = grid.first() {
        let heads: Vec<String> = row.iter().map(|c| money(c.spending)).collect();
        println!("  age  {}", heads.join("  "));
    }
    for row in &grid {
        let cells: Vec<String> = row
            .iter()
            .map(|c| c.chance.map_or_else(|| "-".to_string(), percent))
            .collect();
        if let Some(cell) = row.first() {
            println!("  {}  {}", cell.retire_age, cells.join("  "));
        }
    }
    if args.save_result {
        let run = SavedRun {
            id: RetirementRunId::new(),
            plan_id: plan.id,
            plan_name: plan.name.clone(),
            date: today,
            savings: Money::new(inputs.savings, currency),
            chance: random.chance,
            chance_without_cuts: random.chance_without_cuts,
        };
        db.write(|w| w.save_run(&run)).map_err(|e| e.to_string())?;
        println!("Result saved.");
    }
    Ok(())
}

fn import_retirement(file: &Path, dry_run: bool, db: &DbArg) -> Result<(), String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let mut db = db.open()?;
    let read = newt_core::retirement::read_file(&db, &text).map_err(|e| e.to_string())?;
    println!(
        "{} levels, {} sources, {} asset classes placed, {} home accounts.",
        read.levels.len(),
        read.sources.len(),
        read.classes.len(),
        read.home.len()
    );
    // Refused before any backup is written.
    newt_core::retirement::check_replace(&mut db, &read).map_err(|e| e.to_string())?;
    if dry_run {
        println!("Dry run: nothing saved.");
        return Ok(());
    }
    let copy = newt_core::backup::write_safety_copy(
        &db,
        "before-retirement-import",
        newt_core::screens::now_local(),
    )
    .map_err(|e| e.to_string())?;
    println!("Safety backup: {}", copy.display());
    db.write(|w| w.replace_retirement(&read))
        .map_err(|e| e.to_string())?;
    println!("Saved.");
    Ok(())
}

fn import_past_mix(file: &Path, dry_run: bool, db: &DbArg) -> Result<(), String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let mut db = db.open()?;
    let plan = newt_core::past_mix_import::plan_past_mix(&db, &text).map_err(|e| e.to_string())?;
    let classes = db.asset_classes().map_err(|e| e.to_string())?;
    for p in &plan.periods {
        println!("{} to {}", p.from, p.to);
        for (id, share) in &p.shares {
            let name = classes
                .iter()
                .find(|c| c.id == *id)
                .map(|c| c.name.as_str());
            println!(
                "  {}  {}%",
                name.unwrap_or("?"),
                (share * Decimal::ONE_HUNDRED).normalize()
            );
        }
    }
    if dry_run {
        preview_past_mix(&db, &plan.periods)?;
    }
    println!(
        "{} ranges in the file, {} stored now.",
        plan.periods.len(),
        plan.stored
    );
    if dry_run {
        println!("Dry run: nothing saved.");
        return Ok(());
    }
    if plan.unchanged {
        println!("Nothing to change.");
        return Ok(());
    }
    let copy = newt_core::backup::write_safety_copy(
        &db,
        "before-past-mix-import",
        newt_core::screens::now_local(),
    )
    .map_err(|e| e.to_string())?;
    println!("Safety backup: {}", copy.display());
    db.write(|w| w.replace_past_mix(&plan.periods))
        .map_err(|e| e.to_string())?;
    println!("Saved.");
    Ok(())
}

fn import_income(
    file: &Path,
    dry_run: bool,
    db: &DbArg,
    valet_url: Option<String>,
) -> Result<(), String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let mut db = db.open()?;
    let plan = newt_core::income_import::plan_income(&db, &text).map_err(|e| e.to_string())?;
    if dry_run {
        println!("Dry run.");
    }
    let figure = |amount: Option<Decimal>| amount.map_or("nothing".to_string(), |a| a.to_string());
    for c in &plan.changes {
        println!(
            "  {}  {}: {} -> {}",
            c.year,
            c.what,
            figure(c.old),
            figure(c.new)
        );
    }
    println!("{} figures to change.", plan.changes.len());
    print_income_lines(&plan);
    let unanswered = plan.unanswered();
    if unanswered > 0 {
        println!("{unanswered} line(s) need a sign answer before this can be imported.");
    }
    if dry_run {
        println!("Nothing was saved.");
        return Ok(());
    }
    // Refused before any backup is written.
    if unanswered > 0 {
        return Err("add sign = \"as-typed\" or \"opposite\" to those lines".to_string());
    }
    if plan.is_empty() {
        println!("Nothing to change.");
        return Ok(());
    }
    let copy = newt_core::backup::write_safety_copy(
        &db,
        "before-income-import",
        newt_core::screens::now_local(),
    )
    .map_err(|e| e.to_string())?;
    println!("Safety backup: {}", copy.display());
    db.write(|w| w.import_income(&plan))
        .map_err(|e| e.to_string())?;
    println!("Saved.");
    fetch_year_rates(&mut db, valet_url);
    Ok(())
}

fn add_income_rows(file: &Path, dry_run: bool, db: &DbArg) -> Result<(), String> {
    use newt_core::income_rows::{RowOutcome, plan_rows};
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let mut db = db.open()?;
    let plan = plan_rows(&db, &text).map_err(|e| e.to_string())?;
    if dry_run {
        println!("Dry run.");
    }
    for row in &plan.rows {
        let what = match row.outcome {
            RowOutcome::Added => "add     ",
            RowOutcome::Described => "describe",
            RowOutcome::Kept => "keep    ",
        };
        let amount = row.amount.as_deref().unwrap_or("blank");
        println!("  {what}  {}  {amount}", row.label);
    }
    for entry in &plan.unmatched {
        println!("  not in the file, left alone  {entry}");
    }
    if dry_run {
        println!("Nothing was saved.");
        return Ok(());
    }
    if plan.is_empty() {
        println!("Nothing to change.");
        return Ok(());
    }
    let copy = newt_core::backup::write_safety_copy(
        &db,
        "before-income-rows",
        newt_core::screens::now_local(),
    )
    .map_err(|e| e.to_string())?;
    println!("Safety backup: {}", copy.display());
    db.write(|w| w.add_income_rows(&plan))
        .map_err(|e| e.to_string())?;
    println!("Saved.");
    Ok(())
}

fn print_income_lines(plan: &newt_core::income_import::IncomePlan) {
    use newt_core::income_import::{Against, PlannedLine, Sign};

    let names = |list: &[(newt_core::income_lines::CategoryType, String)]| {
        list.iter()
            .map(|(kind, name)| format!("{} \"{name}\"", kind.name()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !plan.matched.is_empty() {
        println!("Categories matched: {}.", names(&plan.matched));
    }
    if !plan.created.is_empty() {
        println!("Categories to create: {}.", names(&plan.created));
    }
    for (kind, name, counts_as) in &plan.recounted {
        println!(
            "Category {} \"{name}\" now counts as {}.",
            kind.name(),
            counts_as.name()
        );
    }
    for year in &plan.line_years {
        println!(
            "  {}  lines: {} to add, {} to remove",
            year.year, year.added, year.removed
        );
        for t in &year.totals {
            println!(
                "  {}  {} total: {} {}",
                year.year,
                t.kind.name(),
                t.total,
                t.currency
            );
        }
    }
    let describe = |l: &PlannedLine| {
        format!(
            "  {}  {}  {} \"{}\"  {} {}",
            l.year,
            l.date,
            l.kind.name(),
            l.category,
            l.typed,
            l.currency
        )
    };
    let list = |title: &str, pick: &dyn Fn(&PlannedLine) -> bool| {
        let picked: Vec<_> = plan.lines.iter().filter(|l| pick(l)).collect();
        if !picked.is_empty() {
            println!("{title}:");
            for line in picked {
                println!("{}", describe(line));
            }
        }
    };
    if !plan.removed.is_empty() {
        println!("Stored lines to remove:");
        for line in &plan.removed {
            println!("{}", describe(line));
        }
    }
    list("Whole-year totals", &|l| l.whole_year);
    list("Dated 31 December but not marked whole year", &|l| {
        !l.whole_year && l.date.format("%m-%d").to_string() == "12-31"
    });
    list("Money back", &|l| l.against == Some(Against::MoneyBack));
    let against: Vec<_> = plan
        .lines
        .iter()
        .filter_map(|l| {
            let answer = match l.against? {
                Against::MoneyBack => return None,
                Against::Answered(Sign::AsTyped) => "as-typed".to_string(),
                Against::Answered(Sign::Opposite) => "opposite".to_string(),
                Against::NeedsAnswer { as_typed, opposite } => format!(
                    "needs an answer ({} {} total: {as_typed} as typed, {opposite} opposite)",
                    l.year,
                    l.kind.name()
                ),
            };
            Some(format!("{}  {answer}", describe(l)))
        })
        .collect();
    if !against.is_empty() {
        println!("Against the usual direction:");
        for line in against {
            println!("{line}");
        }
    }
}

/// Fetches the average rate of each year with a USD line that lacks one. A
/// failure is said in a line: the Income screen asks again.
fn fetch_year_rates(db: &mut Db, valet_url: Option<String>) {
    let source = valet_url.map_or_else(BankOfCanada::new, |url| BankOfCanada::with_base_url(&url));
    let years = match newt_core::income::years_needing_average(db, today(), Currency::CAD) {
        Ok(years) => years,
        Err(e) => return println!("{e}"),
    };
    let wanted = IncomeRatesWanted { years };
    let (rates, failed) = fetch_income_rates(&source, &wanted, today());
    if let Err(e) = save_income_rates(db, &rates) {
        println!("Couldn't save the rates: {}", e.message);
    }
    if let Some(failed) = failed {
        println!("{failed}");
    }
}

fn import_goals(
    file: &Path,
    create_buckets: bool,
    dry_run: bool,
    db: &DbArg,
) -> Result<(), String> {
    use newt_core::goals_import::plan_goals;
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let mut db = db.open()?;
    let today = newt_core::screens::today();
    let plan = plan_goals(&db, &text, today).map_err(|e| e.to_string())?;
    if dry_run {
        println!("Dry run.");
    }
    let quoted = |names: &mut dyn Iterator<Item = &str>| {
        let all: Vec<String> = names.map(|n| format!("\"{n}\"")).collect();
        if all.is_empty() {
            "none".to_string()
        } else {
            all.join(", ")
        }
    };
    println!(
        "Buckets matched by name: {}.",
        quoted(&mut plan.matched.iter().map(String::as_str))
    );
    println!(
        "In the file but not in NeWT: {}.",
        quoted(&mut plan.missing.iter().map(|b| b.name.as_str()))
    );
    println!(
        "In NeWT but not in the file: {}.",
        quoted(&mut plan.unnamed.iter().map(String::as_str))
    );
    for difference in &plan.differences {
        println!("Left as it is: {difference}.");
    }
    let figure = |amount: Option<Decimal>| amount.map_or("nothing".to_string(), money_text);
    for c in &plan.changes {
        println!(
            "  {}  {}: {}{} -> {}",
            newt_core::goals_import::set_name(c.date),
            c.what,
            if c.old_usd { "USD " } else { "" },
            figure(c.old),
            figure(c.new)
        );
    }
    println!("{} figures to change.", plan.changes.len());
    let refused = !plan.missing.is_empty() && !create_buckets;
    if dry_run {
        if refused {
            println!(
                "Without --create-buckets this import would be refused. Rename the buckets so they match, or pass it to create them."
            );
        }
        println!("Nothing was saved.");
        return Ok(());
    }
    if refused {
        return Err(
            "nothing was saved: some buckets aren't in NeWT. Rename them so they match, or pass --create-buckets to create them."
                .to_string(),
        );
    }
    if plan.is_empty() {
        println!("Nothing to change.");
        return Ok(());
    }
    let copy = newt_core::backup::write_safety_copy(
        &db,
        "before-goals-import",
        newt_core::screens::now_local(),
    )
    .map_err(|e| e.to_string())?;
    println!("Safety backup: {}", copy.display());
    db.write(|w| w.import_goals(&plan, create_buckets))
        .map_err(|e| e.to_string())?;
    println!("Saved.");
    Ok(())
}

fn restate_usd(
    selection: Selection,
    dry_run: bool,
    valet_url: Option<String>,
    db: &DbArg,
) -> Result<(), String> {
    let mut db = db.open()?;
    let dates = dates_to_restate(&db, &selection).map_err(|e| e.to_string())?;
    if dates.is_empty() {
        println!("Nothing to change.");
        return Ok(());
    }
    let source = valet_url.map_or_else(BankOfCanada::new, |url| BankOfCanada::with_base_url(&url));
    let rates = dates
        .iter()
        .map(|&date| bank_rate_for(&source, date).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let report = if dry_run {
        preview_restate(&mut db, &selection, &rates).map_err(|e| e.to_string())?
    } else {
        let copy = newt_core::backup::write_safety_copy(
            &db,
            "before-restate-usd",
            newt_core::screens::now_local(),
        )
        .map_err(|e| e.to_string())?;
        println!("Safety backup: {}", copy.display());
        db.write(|w| restate(w, &selection, &rates))
            .map_err(|e| e.to_string())?
    };
    if dry_run {
        println!("Dry run.");
    }
    println!("CAD to USD, keeping the number:");
    for f in &report.figures {
        println!(
            "  {}  {}  {}  {}{}",
            f.date,
            f.account,
            f.kind.as_str(),
            f.amount,
            if f.sets_cost_basis {
                "  (also its cost basis)"
            } else {
                ""
            }
        );
    }
    let total = |t: Option<Decimal>| t.map_or("no rate".to_string(), |t| t.round_dp(2).to_string());
    println!("Net worth in CAD, before and after:");
    for t in &report.totals {
        println!("  {}  {}  ->  {}", t.date, total(t.before), total(t.after));
    }
    if dry_run {
        println!("Nothing was saved.");
    }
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
        FxCommand::Fill {
            dry_run,
            db,
            valet_url,
        } => {
            let mut db = db.open()?;
            let dates = dates_without_rate(&db).map_err(|e| e.to_string())?;
            if dates.is_empty() {
                println!("Every date has a rate.");
                return Ok(());
            }
            let source =
                valet_url.map_or_else(BankOfCanada::new, |url| BankOfCanada::with_base_url(&url));
            let mut rates = Vec::new();
            for date in dates {
                let (published, rate) = bank_rate_for(&source, date).map_err(|e| e.to_string())?;
                println!("  {date}  {rate}  (published {published})");
                rates.push((published, rate));
            }
            if dry_run {
                println!("Nothing was saved.");
                return Ok(());
            }
            let copy = newt_core::backup::write_safety_copy(
                &db,
                "before-rates",
                newt_core::screens::now_local(),
            )
            .map_err(|e| e.to_string())?;
            println!("Safety backup: {}", copy.display());
            let saved = save_bank_rates(&mut db, &rates).map_err(|e| e.to_string())?;
            println!("Saved {saved} rates.");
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
    line("Cost basis", v.book_value().amount);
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
