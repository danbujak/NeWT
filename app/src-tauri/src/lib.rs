//! The NeWT desktop app: a thin Tauri shell around `newt-core`.
//!
//! Each Tauri command here only calls the core and returns its result. No
//! rules live in this crate (see AGENTS.md).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use newt_core::Db;
use newt_core::fx::BankOfCanada;
use newt_core::screens::{
    self, AccountChart, AccountDetail, AccountInput, AccountsOverview, AllocationScreen,
    ClassInput, DashboardScreen, DatabaseInfo, EntryForm, EntryInput, FormChoices, GroupInput,
    GroupRow, Grouping, HoldingInput, HoldingsPreview, ListsScreen, MarkedUnchanged, PasteApplied,
    PasteApply, PasteReview, RateBox, RateView, RestorePreview, RowCheck, RowInput, RowSaved,
    RowUndo, RowUndone, ScreenError, ScreenResult, SecuritiesScreen, SecurityChoice, SecurityInput,
    SettingsScreen, SnapshotCheck, SnapshotInput, SnapshotRecorded, SnapshotsScreen,
    SuggestedPaths, TaxTreatmentInput, TypeInput, UpdateAllScreen,
};
use specta_typescript::Typescript;
use tauri::{Manager, State};
use tauri_specta::{Builder, collect_commands};

/// Which file is open, and why (spec 021).
struct Source {
    /// The open file. `None` only when the app-data folder can't be found.
    path: Option<PathBuf>,
    /// True when the open file holds the made-up sample data.
    sample: bool,
    /// Why the remembered file wasn't opened at start, if it wasn't.
    notice: Option<String>,
}

/// The open database, or why it couldn't be opened. Commands run one at a
/// time, because the mutex lets only one use the database at once.
struct Database {
    db: Mutex<Result<Db, String>>,
    /// Where NeWT's own `newt.db` is (the default file), kept so a database
    /// that failed to open can still be restored over (spec 008).
    path: Option<PathBuf>,
    /// The file that is open now. Only changed while `db` is locked, so it
    /// always matches what is open. Only one file is open at a time: while
    /// another one is, NeWT's own file is closed and nothing can write to it.
    source: Mutex<Source>,
}

/// Why backups and restores are off in the sample (spec 021).
const NOT_IN_SAMPLE: &str = "Backups and restores are switched off while you are using the \
    sample data. Go back to your own data first.";

/// The file that remembers which database to open at start (spec 021).
const LAST_FILE: &str = "last-database.txt";

impl Database {
    fn new(db: Result<Db, String>, path: Option<PathBuf>) -> Database {
        let source = Source {
            path: path.clone(),
            sample: false,
            notice: None,
        };
        Database {
            db: Mutex::new(db),
            path,
            source: Mutex::new(source),
        }
    }

    fn lock(&self) -> ScreenResult<std::sync::MutexGuard<'_, Result<Db, String>>> {
        self.db.lock().map_err(|_| {
            ScreenError::general("the database is unavailable after an error: restart NeWT")
        })
    }

    fn source(&self) -> std::sync::MutexGuard<'_, Source> {
        self.source.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn in_sample(&self) -> bool {
        self.source().sample
    }

    /// True when the open file is NeWT's own (the default).
    fn is_own_file(&self) -> bool {
        let source = self.source();
        match (&source.path, &self.path) {
            (Some(open), Some(own)) => newt_core::files::same_file(open, own),
            (None, _) => true,
            // A file is open but NeWT's own can't be found: not own data.
            (Some(_), None) => false,
        }
    }

    /// Refuses to go on while the sample is open. Call with the lock held.
    fn deny_in_sample(&self) -> ScreenResult<()> {
        if self.in_sample() {
            Err(ScreenError::general(NOT_IN_SAMPLE))
        } else {
            Ok(())
        }
    }

    /// Where the sample database lives: a `sample` folder beside NeWT's own
    /// file, so the two are different files.
    fn sample_path(&self) -> ScreenResult<PathBuf> {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .map(|dir| dir.join("sample").join("newt-sample.db"))
            .ok_or_else(|| ScreenError::general("this computer's app-data folder can't be found"))
    }

    /// Whether `db` at `path` is treated as the sample. NeWT's own file never
    /// is, even if a restored backup carried the sample marker into it, so
    /// the sample's rules (and reset) can't be pointed at it.
    fn counts_as_sample(&self, db: &Db, path: &Path) -> bool {
        newt_core::sample::is_sample(db)
            && !self
                .path
                .as_deref()
                .is_some_and(|own| newt_core::files::same_file(own, path))
    }

    /// Refuses a backup or export target that is NeWT's own file (or one
    /// beside it) while another file is open: the open file's own check only
    /// covers the open file.
    fn deny_own_file_target(&self, target: &str) -> ScreenResult<()> {
        match self.path.as_deref() {
            Some(own) => newt_core::backup::refuse_files_of(own, Path::new(target))
                .map_err(|e| ScreenError::general(e.to_string())),
            None => Ok(()),
        }
    }

    /// Which file is open, for the banner and the Settings screen.
    fn info(&self) -> ScreenResult<DatabaseInfo> {
        let sample_path = self.sample_path()?;
        let source = self.source();
        let open = source
            .path
            .clone()
            .ok_or_else(|| ScreenError::general("no database file is open"))?;
        Ok(DatabaseInfo::new(
            &open,
            self.path.as_deref(),
            source.sample,
            &sample_path,
            source.notice.clone(),
        ))
    }

    /// Remembers the open file for the next start; NeWT's own file is
    /// remembered by having no entry. Failing to remember isn't an error.
    fn remember(&self, open: &Path) {
        let Some(own) = self.path.as_deref() else {
            return;
        };
        let Some(dir) = own.parent() else { return };
        let file = dir.join(LAST_FILE);
        let result = if newt_core::files::same_file(open, own) {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            std::fs::write(&file, open.to_string_lossy().as_bytes())
        };
        if let Err(error) = result {
            eprintln!("Could not remember the open database: {error}");
        }
    }

    /// Makes `opened` the open database. The old one is closed only now, so a
    /// file that failed to open changes nothing.
    fn switch(&self, opened: newt_core::Result<(Db, PathBuf)>) -> ScreenResult<()> {
        let mut guard = self.lock()?;
        let (db, path) = opened.map_err(|e| ScreenError::general(e.to_string()))?;
        let sample = self.counts_as_sample(&db, &path);
        *guard = Ok(db);
        *self.source() = Source {
            path: Some(path.clone()),
            sample,
            notice: None,
        };
        self.remember(&path);
        Ok(())
    }

    /// Opens a database file the user picked.
    fn open_file(&self, path: &str) -> ScreenResult<()> {
        let path = PathBuf::from(path);
        self.switch(newt_core::files::open_existing(&path).map(|db| (db, path)))
    }

    /// Makes a new empty database file the user named, and opens it.
    fn new_file(&self, path: &str) -> ScreenResult<()> {
        let path = PathBuf::from(path);
        self.switch(newt_core::files::create_new(&path).map(|db| (db, path)))
    }

    /// Opens the sample, making it the first time.
    fn open_sample(&self) -> ScreenResult<()> {
        let path = self.sample_path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                ScreenError::general(format!("can't create {}: {e}", dir.display()))
            })?;
        }
        let opened = if path.exists() {
            newt_core::files::open_existing(&path)
        } else {
            newt_core::sample::create_at(&path, screens::today())
        };
        self.switch(opened.map(|db| (db, path)))
    }

    /// Throws the open sample away and makes a fresh one in the same file.
    /// Only while the sample is open, so nothing else can be deleted.
    fn reset_sample(&self) -> ScreenResult<()> {
        let mut guard = self.lock()?;
        if !self.in_sample() {
            return Err(ScreenError::general("The sample data isn't open."));
        }
        let path = self
            .source()
            .path
            .clone()
            .ok_or_else(|| ScreenError::general("no database file is open"))?;
        // Only the sample file itself is ever rebuilt.
        if !newt_core::files::same_file(&path, &self.sample_path()?) {
            return Err(ScreenError::general("Only the sample data can be reset."));
        }
        // The connection must go before the file can be replaced.
        *guard = Err("the sample is being rebuilt".to_string());
        match newt_core::sample::create_at(&path, screens::today()) {
            Ok(db) => {
                *guard = Ok(db);
                Ok(())
            }
            Err(error) => Err(ScreenError::general(format!(
                "can't rebuild the sample data: {error}. \
                 Go back to your own data and try again"
            ))),
        }
    }

    /// Closes the open file and opens NeWT's own again.
    fn open_own(&self) -> ScreenResult<()> {
        let mut guard = self.lock()?;
        let own = self.path.clone().ok_or_else(|| {
            ScreenError::general("this computer's app-data folder can't be found")
        })?;
        if self.is_own_file() {
            return Ok(());
        }
        let dir = own
            .parent()
            .ok_or_else(|| ScreenError::general("can't find the database folder"))?;
        *guard = open_database(dir);
        *self.source() = Source {
            path: Some(own.clone()),
            sample: false,
            notice: None,
        };
        self.remember(&own);
        Ok(())
    }

    /// At start: opens the remembered file, or NeWT's own when there is none
    /// or it can't be opened (saying so).
    fn open_remembered(&self) {
        let Some(own) = self.path.as_deref() else {
            return;
        };
        let Some(dir) = own.parent() else { return };
        let Ok(text) = std::fs::read_to_string(dir.join(LAST_FILE)) else {
            return;
        };
        let remembered = PathBuf::from(text.trim());
        if text.trim().is_empty() || newt_core::files::same_file(&remembered, own) {
            return;
        }
        match newt_core::files::open_existing(&remembered) {
            Ok(db) => {
                let sample = self.counts_as_sample(&db, &remembered);
                if let Ok(mut guard) = self.db.lock() {
                    *guard = Ok(db);
                }
                *self.source() = Source {
                    path: Some(remembered),
                    sample,
                    notice: None,
                };
            }
            Err(error) => {
                self.source().notice = Some(format!(
                    "Couldn't open {}: {error}. Your own data is open instead.",
                    remembered.display()
                ));
                let _ = std::fs::remove_file(dir.join(LAST_FILE));
            }
        }
    }

    /// Restores a backup. With the database open, it is restored in place. If
    /// the database failed to open, restore is the way out: the file is
    /// replaced (no connection is held, so nothing is in the way) and then
    /// opened again.
    fn restore(&self, backup: &str) -> ScreenResult<String> {
        let mut guard = self.lock()?;
        self.deny_in_sample()?;
        let now = screens::now_local();
        match guard.as_mut() {
            Ok(db) => screens::restore_backup(db, backup, now),
            Err(_) => {
                let path = self.path.clone().ok_or_else(|| {
                    ScreenError::general("this computer's app-data folder can't be found")
                })?;
                let safety = screens::restore_unopenable_backup(&path, backup, now)?;
                *guard = match path.parent() {
                    Some(dir) => open_database(dir),
                    None => Err("can't find the database folder".to_string()),
                };
                match &*guard {
                    Ok(_) => Ok(safety),
                    // The file was replaced, so say where the old one went.
                    Err(message) => Err(ScreenError::general(format!(
                        "The backup was restored, but the database still can't be opened: \
                         {message}. A copy of the previous file is in {safety}"
                    ))),
                }
            }
        }
    }

    /// Checks a picked backup. When the database failed to open there is
    /// nothing to compare with, but the check must still work: restoring is
    /// the way out.
    fn inspect(&self, backup: &str) -> ScreenResult<RestorePreview> {
        let guard = self.lock()?;
        self.deny_in_sample()?;
        match guard.as_ref() {
            Ok(db) => screens::inspect_backup(db, backup),
            Err(_) => {
                let path = self.path.as_deref().ok_or_else(|| {
                    ScreenError::general("this computer's app-data folder can't be found")
                })?;
                screens::inspect_backup_unopened(path, backup)
            }
        }
    }

    /// Writes today's daily backup if it is missing. The core holds the
    /// database for the whole backup, so no write is half done in the copy.
    /// Nothing is written when the database failed to open.
    fn run_daily_backup(&self) {
        let Ok(mut guard) = self.lock() else { return };
        // Daily backups are for NeWT's own file only: other files (and the
        // sample) would mix into its backup folder.
        if !self.is_own_file() {
            return;
        }
        if let Ok(db) = guard.as_mut()
            && let Err(error) =
                newt_core::backup::run_daily(db, screens::today(), screens::now_local())
        {
            eprintln!("Daily backup failed: {error}");
        }
    }

    /// Runs `f` on the database, or returns the error it couldn't be opened with.
    fn with<T>(&self, f: impl FnOnce(&mut Db) -> ScreenResult<T>) -> ScreenResult<T> {
        let mut guard = self.lock()?;
        match guard.as_mut() {
            Ok(db) => f(db),
            Err(message) => Err(ScreenError::general(message.clone())),
        }
    }
}

/// Opens (creating if needed) `newt.db` in `dir`, the folder the CLI uses too.
fn open_database(dir: &Path) -> Result<Db, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    let path = dir.join("newt.db");
    Db::open(&path).map_err(|e| format!("can't open {}: {e}", path.display()))
}

/// Returns NeWT's version, as reported by the core.
#[tauri::command]
fn app_version() -> String {
    newt_core::version().to_string()
}

/// The accounts list as of today, with shares in `display_currency`.
#[tauri::command]
fn accounts_overview(
    db: State<'_, Database>,
    display_currency: String,
    grouping: Grouping,
    show_closed: bool,
) -> Result<AccountsOverview, ScreenError> {
    db.with(|db| {
        screens::accounts_overview(
            db,
            screens::today(),
            &display_currency,
            grouping,
            show_closed,
        )
    })
}

/// One account and its entries, newest first.
#[tauri::command]
fn account_detail(
    db: State<'_, Database>,
    id: String,
    display_currency: String,
) -> Result<AccountDetail, ScreenError> {
    db.with(|db| screens::account_detail(db, &id, &display_currency, screens::today()))
}

/// The lists the account and entry forms choose from.
#[tauri::command]
fn form_choices(db: State<'_, Database>) -> Result<FormChoices, ScreenError> {
    db.with(|db| screens::form_choices(db))
}

/// The account form for account `id`, or for a new account.
#[tauri::command]
fn account_form(db: State<'_, Database>, id: Option<String>) -> Result<AccountInput, ScreenError> {
    db.with(|db| screens::account_form(db, id.as_deref()))
}

/// Saves the account form; returns the account's ID.
#[tauri::command]
fn save_account(db: State<'_, Database>, input: AccountInput) -> Result<String, ScreenError> {
    db.with(|db| screens::save_account(db, &input))
}

/// Closes an account on `date`.
#[tauri::command]
fn close_account(db: State<'_, Database>, id: String, date: String) -> Result<(), ScreenError> {
    db.with(|db| screens::close_account(db, &id, &date))
}

/// Clears an account's closing date.
#[tauri::command]
fn reopen_account(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::reopen_account(db, &id))
}

/// Deletes an account entered by mistake, with its entries.
#[tauri::command]
fn delete_account(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_account(db, &id))
}

/// The entry form for an account: entry `entry_id`, or a new entry dated today.
#[tauri::command]
fn entry_form(
    db: State<'_, Database>,
    account_id: String,
    entry_id: Option<String>,
) -> Result<EntryForm, ScreenError> {
    db.with(|db| screens::entry_form(db, &account_id, entry_id.as_deref(), screens::today()))
}

/// Saves the entry form; returns the entry's ID.
#[tauri::command]
fn save_entry(db: State<'_, Database>, input: EntryInput) -> Result<String, ScreenError> {
    db.with(|db| screens::save_entry(db, &input))
}

/// Deletes an entry.
#[tauri::command]
fn delete_entry(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_entry(db, &id))
}

/// Every account group, with how many accounts are in it.
#[tauri::command]
fn groups_list(db: State<'_, Database>) -> Result<Vec<GroupRow>, ScreenError> {
    db.with(|db| screens::groups_list(db))
}

/// Adds or renames a group; returns its ID.
#[tauri::command]
fn save_group(db: State<'_, Database>, input: GroupInput) -> Result<String, ScreenError> {
    db.with(|db| screens::save_group(db, &input))
}

/// Deletes a group no account is in.
#[tauri::command]
fn delete_group(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_group(db, &id))
}

// Account type and tax treatment lists (spec 013).
#[tauri::command]
fn lists_screen(db: State<'_, Database>) -> Result<ListsScreen, ScreenError> {
    db.with(|db| screens::lists_screen(db))
}

#[tauri::command]
fn save_account_type(db: State<'_, Database>, input: TypeInput) -> Result<String, ScreenError> {
    db.with(|db| screens::save_account_type(db, &input))
}

#[tauri::command]
fn delete_account_type(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_account_type(db, &id))
}

#[tauri::command]
fn move_account_type(
    db: State<'_, Database>,
    id: String,
    direction: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::move_account_type(db, &id, &direction))
}

/// The Securities and asset classes screen (spec 019).
#[tauri::command]
fn securities_screen(db: State<'_, Database>) -> Result<SecuritiesScreen, ScreenError> {
    db.with(|db| screens::securities_screen(db))
}

#[tauri::command]
fn save_asset_class(db: State<'_, Database>, input: ClassInput) -> Result<String, ScreenError> {
    db.with(|db| screens::save_asset_class(db, &input))
}

#[tauri::command]
fn delete_asset_class(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_asset_class(db, &id))
}

#[tauri::command]
fn move_asset_class(
    db: State<'_, Database>,
    id: String,
    direction: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::move_asset_class(db, &id, &direction))
}

#[tauri::command]
fn save_security(db: State<'_, Database>, input: SecurityInput) -> Result<String, ScreenError> {
    db.with(|db| screens::save_security(db, &input))
}

#[tauri::command]
fn delete_security(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_security(db, &id))
}

/// The sentence saying how an account's value will be classified.
#[tauri::command]
fn classification_note(
    db: State<'_, Database>,
    input: AccountInput,
) -> Result<String, ScreenError> {
    db.with(|db| screens::classification_note(db, &input))
}

/// Every live security as a choice for a holdings table.
#[tauri::command]
fn security_choices(db: State<'_, Database>) -> Result<Vec<SecurityChoice>, ScreenError> {
    db.with(|db| screens::security_choices(db))
}

/// What an entry's parts will be from the holdings typed so far.
#[tauri::command]
fn holdings_preview(
    db: State<'_, Database>,
    account_id: String,
    holdings: Vec<HoldingInput>,
) -> Result<HoldingsPreview, ScreenError> {
    db.with(|db| screens::holdings_preview(db, &account_id, &holdings))
}

/// The prompt the owner pastes into their own LLM above a statement.
#[tauri::command]
fn holdings_paste_prompt() -> String {
    screens::holdings_paste_prompt()
}

/// Reads a paste of holdings JSON. Writes nothing.
#[tauri::command]
fn read_pasted_holdings(
    db: State<'_, Database>,
    account_id: String,
    text: String,
    current: Vec<HoldingInput>,
    date: String,
) -> Result<PasteReview, ScreenError> {
    db.with(|db| screens::read_pasted_holdings(db, &account_id, &text, &current, &date))
}

/// Creates the paste's new securities and returns the lines to fill in.
#[tauri::command]
fn apply_pasted_holdings(
    db: State<'_, Database>,
    account_id: String,
    input: PasteApply,
) -> Result<PasteApplied, ScreenError> {
    db.with(|db| screens::apply_pasted_holdings(db, &account_id, &input))
}

/// Deletes an entry's holdings, leaving its parts.
#[tauri::command]
fn clear_entry_holdings(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::clear_entry_holdings(db, &id))
}

#[tauri::command]
fn save_tax_treatment(
    db: State<'_, Database>,
    input: TaxTreatmentInput,
) -> Result<String, ScreenError> {
    db.with(|db| screens::save_tax_treatment(db, &input))
}

#[tauri::command]
fn delete_tax_treatment(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_tax_treatment(db, &id))
}

#[tauri::command]
fn move_tax_treatment(
    db: State<'_, Database>,
    id: String,
    direction: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::move_tax_treatment(db, &id, &direction))
}

/// Update all for `date`: every open account with its latest balance.
#[tauri::command]
fn update_all_screen(
    db: State<'_, Database>,
    date: String,
    display_currency: String,
) -> Result<UpdateAllScreen, ScreenError> {
    db.with(|db| screens::update_all_screen(db, &date, screens::today(), &display_currency))
}

/// Reads a typed row: differences, errors and whether it changed.
#[tauri::command]
fn check_update_row(
    db: State<'_, Database>,
    date: String,
    row: RowInput,
    rate: RateBox,
    display_currency: String,
) -> Result<RowCheck, ScreenError> {
    db.with(|db| {
        screens::check_update_row(db, &date, &row, &rate, screens::today(), &display_currency)
    })
}

/// Saves one row as an entry dated `date`.
#[tauri::command]
fn save_update_row(
    db: State<'_, Database>,
    date: String,
    row: RowInput,
    rate: RateBox,
    display_currency: String,
) -> Result<RowSaved, ScreenError> {
    db.with(|db| {
        screens::save_update_row(db, &date, &row, &rate, screens::today(), &display_currency)
    })
}

/// Saves a copy of the account's latest entry dated `date` (Balance unchanged).
#[tauri::command]
fn save_unchanged_row(
    db: State<'_, Database>,
    date: String,
    account_id: String,
    display_currency: String,
) -> Result<RowSaved, ScreenError> {
    db.with(|db| {
        screens::save_unchanged_row(db, &date, &account_id, screens::today(), &display_currency)
    })
}

/// Puts back a row saved in this visit.
#[tauri::command]
fn undo_update_row(
    db: State<'_, Database>,
    date: String,
    undo: RowUndo,
    display_currency: String,
) -> Result<RowUndone, ScreenError> {
    db.with(|db| screens::undo_update_row(db, &date, &undo, screens::today(), &display_currency))
}

/// The rate box for `date`, with its tag.
#[tauri::command]
fn rate_view(date: String, rate: RateBox) -> Result<RateView, ScreenError> {
    screens::rate_view(&date, &rate)
}

/// Fetches the USD to CAD rate for `date` from the Bank of Canada, then
/// stores it and returns the rate box. The request runs on a background
/// thread without holding the database, so the window and other commands
/// keep working while it waits (spec 010).
#[tauri::command]
async fn fetch_update_rate(
    db: State<'_, Database>,
    date: String,
    rate: RateBox,
) -> Result<RateView, ScreenError> {
    let asked = date.clone();
    let fetched = tauri::async_runtime::spawn_blocking(move || {
        screens::fetch_update_rate(&BankOfCanada::new(), &asked)
    })
    .await
    .map_err(|e| ScreenError::general(format!("the rate fetch stopped: {e}")))??;
    db.with(|db| screens::apply_update_rate(db, &date, &rate, &fetched))
}

/// The dashboard, charting `range` in `display_currency` (CAD or USD).
#[tauri::command]
fn dashboard_screen(
    db: State<'_, Database>,
    range: String,
    display_currency: String,
) -> Result<DashboardScreen, ScreenError> {
    db.with(|db| screens::dashboard_screen(db, &range, &display_currency, screens::today()))
}

/// The allocation tab: net worth by asset class on `date` (`None` is today)
/// in `display_currency` (CAD or USD).
#[tauri::command]
fn allocation_screen(
    db: State<'_, Database>,
    date: Option<String>,
    display_currency: String,
) -> Result<AllocationScreen, ScreenError> {
    db.with(|db| {
        screens::allocation_screen(db, date.as_deref(), &display_currency, screens::today())
    })
}

/// The value-over-time chart of one account.
#[tauri::command]
fn account_chart(db: State<'_, Database>, id: String) -> Result<AccountChart, ScreenError> {
    db.with(|db| screens::account_chart(db, &id))
}

/// The currency the dashboard opens in.
#[tauri::command]
fn dashboard_currency(db: State<'_, Database>) -> Result<String, ScreenError> {
    db.with(|db| screens::dashboard_currency(db))
}

/// Remembers the dashboard's currency on this computer.
#[tauri::command]
fn set_dashboard_currency(db: State<'_, Database>, currency: String) -> Result<(), ScreenError> {
    db.with(|db| screens::set_dashboard_currency(db, &currency))
}

/// What recording a snapshot on `date` would do.
#[tauri::command]
fn snapshot_check(
    db: State<'_, Database>,
    date: String,
    skip: Vec<String>,
    display_currency: String,
) -> Result<SnapshotCheck, ScreenError> {
    db.with(|db| screens::snapshot_check(db, &date, &skip, screens::today(), &display_currency))
}

/// Marks every stale account with a balance (except `skip`) Balance unchanged.
#[tauri::command]
fn mark_unchanged(
    db: State<'_, Database>,
    date: String,
    skip: Vec<String>,
    display_currency: String,
) -> Result<MarkedUnchanged, ScreenError> {
    db.with(|db| screens::mark_unchanged(db, &date, &skip, screens::today(), &display_currency))
}

/// Deletes the entries `mark_unchanged` saved.
#[tauri::command]
fn undo_mark_unchanged(
    db: State<'_, Database>,
    date: String,
    entry_ids: Vec<String>,
    skip: Vec<String>,
    display_currency: String,
) -> Result<SnapshotCheck, ScreenError> {
    db.with(|db| {
        screens::undo_mark_unchanged(
            db,
            &date,
            &entry_ids,
            &skip,
            screens::today(),
            &display_currency,
        )
    })
}

/// Records a snapshot on `date`.
#[tauri::command]
fn record_snapshot(
    db: State<'_, Database>,
    date: String,
    rate: RateBox,
    display_currency: String,
) -> Result<SnapshotRecorded, ScreenError> {
    db.with(|db| screens::record_snapshot(db, &date, &rate, screens::today(), &display_currency))
}

/// Deletes a snapshot just recorded.
#[tauri::command]
fn undo_snapshot(db: State<'_, Database>, checkin_id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::undo_snapshot(db, &checkin_id))
}

/// What the Snapshots screen shows (spec 014).
#[tauri::command]
fn snapshots_screen(
    db: State<'_, Database>,
    display_currency: String,
) -> Result<SnapshotsScreen, ScreenError> {
    db.with(|db| screens::snapshots_screen(db, screens::today(), &display_currency))
}

/// Changes a snapshot's notes or date.
#[tauri::command]
fn update_snapshot(
    db: State<'_, Database>,
    input: SnapshotInput,
    display_currency: String,
) -> Result<SnapshotsScreen, ScreenError> {
    db.with(|db| screens::update_snapshot(db, &input, screens::today(), &display_currency))
}

/// Deletes a snapshot, keeping its balances.
#[tauri::command]
fn delete_snapshot(
    db: State<'_, Database>,
    id: String,
    display_currency: String,
) -> Result<SnapshotsScreen, ScreenError> {
    db.with(|db| screens::delete_snapshot(db, &id, screens::today(), &display_currency))
}

/// What the Settings screen shows.
#[tauri::command]
fn settings_screen(db: State<'_, Database>) -> Result<SettingsScreen, ScreenError> {
    db.with(|db| screens::settings_screen(db))
}

/// Chooses the backup folder, or `None` to go back to the default.
#[tauri::command]
fn set_backup_folder(db: State<'_, Database>, folder: Option<String>) -> Result<(), ScreenError> {
    db.with(|db| screens::set_backup_folder(db, folder.as_deref()))
}

/// Where the save dialogs should start.
#[tauri::command]
fn suggested_paths(db: State<'_, Database>) -> Result<SuggestedPaths, ScreenError> {
    db.with(|db| screens::suggested_paths(db, screens::today()))
}

/// Writes a backup to `path`.
#[tauri::command]
fn back_up_now(db: State<'_, Database>, path: String) -> Result<String, ScreenError> {
    db.with(|d| {
        db.deny_in_sample()?;
        db.deny_own_file_target(&path)?;
        screens::back_up_now(d, &path)
    })
}

/// Checks a picked backup and shows it next to the current data.
#[tauri::command]
fn inspect_backup(db: State<'_, Database>, path: String) -> Result<RestorePreview, ScreenError> {
    db.inspect(&path)
}

/// Replaces all data with the backup at `path`; returns the safety copy.
#[tauri::command]
fn restore_backup(db: State<'_, Database>, path: String) -> Result<String, ScreenError> {
    db.restore(&path)
}

/// Exports every record to a JSON file.
#[tauri::command]
fn export_json(db: State<'_, Database>, path: String) -> Result<String, ScreenError> {
    db.with(|d| {
        db.deny_own_file_target(&path)?;
        screens::export_json(d, &path)
    })
}

/// Exports every record as CSV files into a new folder inside `parent`.
#[tauri::command]
fn export_csv(db: State<'_, Database>, parent: String) -> Result<String, ScreenError> {
    db.with(|db| screens::export_csv(db, &parent, screens::today()))
}

/// Which database file is open.
#[tauri::command]
fn database_info(db: State<'_, Database>) -> Result<DatabaseInfo, ScreenError> {
    db.info()
}

/// Opens a NeWT database file the user picked.
#[tauri::command]
fn open_database_file(db: State<'_, Database>, path: String) -> Result<(), ScreenError> {
    db.open_file(&path)
}

/// Makes a new empty database at `path` and opens it.
#[tauri::command]
fn new_database_file(db: State<'_, Database>, path: String) -> Result<(), ScreenError> {
    db.new_file(&path)
}

/// Opens the made-up sample database, making it the first time.
#[tauri::command]
fn open_sample_database(db: State<'_, Database>) -> Result<(), ScreenError> {
    db.open_sample()
}

/// Throws the open sample away and makes a fresh one.
#[tauri::command]
fn reset_sample_database(db: State<'_, Database>) -> Result<(), ScreenError> {
    db.reset_sample()
}

/// Closes the open file and goes back to NeWT's own data.
#[tauri::command]
fn use_own_database(db: State<'_, Database>) -> Result<(), ScreenError> {
    db.open_own()
}

/// The list of commands the UI can call. Adding a command means adding it here.
///
/// Serde "phases" are off, so each Rust struct becomes one TypeScript type
/// (an `Option` field is `field?: T | null`) instead of separate shapes for
/// sending and receiving.
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .disable_serde_phases()
        .commands(collect_commands![
            app_version,
            accounts_overview,
            account_detail,
            form_choices,
            account_form,
            save_account,
            close_account,
            reopen_account,
            delete_account,
            entry_form,
            save_entry,
            delete_entry,
            groups_list,
            save_group,
            delete_group,
            lists_screen,
            save_account_type,
            delete_account_type,
            move_account_type,
            securities_screen,
            save_asset_class,
            delete_asset_class,
            move_asset_class,
            save_security,
            delete_security,
            classification_note,
            holdings_preview,
            holdings_paste_prompt,
            read_pasted_holdings,
            apply_pasted_holdings,
            security_choices,
            clear_entry_holdings,
            save_tax_treatment,
            delete_tax_treatment,
            move_tax_treatment,
            update_all_screen,
            check_update_row,
            save_update_row,
            save_unchanged_row,
            undo_update_row,
            rate_view,
            fetch_update_rate,
            dashboard_screen,
            allocation_screen,
            account_chart,
            dashboard_currency,
            set_dashboard_currency,
            snapshot_check,
            record_snapshot,
            undo_snapshot,
            mark_unchanged,
            undo_mark_unchanged,
            snapshots_screen,
            update_snapshot,
            delete_snapshot,
            settings_screen,
            set_backup_folder,
            suggested_paths,
            back_up_now,
            inspect_backup,
            restore_backup,
            export_json,
            export_csv,
            database_info,
            open_database_file,
            new_database_file,
            open_sample_database,
            reset_sample_database,
            use_own_database,
        ])
}

/// Where the generated TypeScript bindings live: `app/src/lib/bindings.ts`.
pub fn bindings_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src")
        .join("lib")
        .join("bindings.ts")
}

/// Writes the TypeScript bindings for every command to `path`.
pub fn export_bindings(path: &Path) -> Result<(), specta_typescript::Error> {
    specta_builder().export(Typescript::default(), path)
}

/// Writes the TypeScript bindings to `path` only when they differ from what
/// is there, and says whether it wrote. A debug launch calls this, so the dev
/// server doesn't see the file change (and reload the page) on every start.
pub fn write_bindings_if_changed(path: &Path) -> Result<bool, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fresh = std::env::temp_dir().join(format!("newt-bindings-{}-{name}", std::process::id()));
    export_bindings(&fresh).map_err(|e| e.to_string())?;
    let generated = std::fs::read_to_string(&fresh).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&fresh);
    let generated = generated?;
    let on_disk = std::fs::read_to_string(path).unwrap_or_default();
    if on_disk == generated {
        return Ok(false);
    }
    std::fs::write(path, generated).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Checks once at start and then once an hour whether today's daily backup
/// exists, on a background thread (spec 008).
fn start_daily_backups(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        loop {
            handle.state::<Database>().run_daily_backup();
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    });
}

/// Starts the desktop app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    // While developing, keep the bindings in step with the commands.
    #[cfg(debug_assertions)]
    if let Err(error) = write_bindings_if_changed(&bindings_path()) {
        eprintln!("Could not write TypeScript bindings: {error}");
    }

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // newt.db lives in the OS app-data folder for NeWT's identifier:
            // the same file the CLI uses by default (spec 007).
            let state = match app.path().app_data_dir() {
                Ok(dir) => Database::new(open_database(&dir), Some(dir.join("newt.db"))),
                Err(error) => Database::new(
                    Err(format!(
                        "can't find this computer's app-data folder: {error}"
                    )),
                    None,
                ),
            };
            state.open_remembered();
            app.manage(state);
            start_daily_backups(app.handle().clone());
            Ok(())
        })
        .invoke_handler(builder.invoke_handler())
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("NeWT stopped with an error: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use newt_core::Queries;

    #[test]
    fn commands_use_the_opened_database() {
        let dir = std::env::temp_dir().join(format!("newt-app-test-{}", std::process::id()));
        let db = Database::new(open_database(&dir.join("data")), None);
        let types = db
            .with(|db| screens::form_choices(db))
            .expect("form choices")
            .types;
        assert!(types.iter().any(|t| t.name == "Cash"));
        assert!(dir.join("data").join("newt.db").exists());
        let dashboard = db
            .with(|db| screens::dashboard_screen(db, "all", "CAD", screens::today()))
            .expect("dashboard");
        assert!(!dashboard.has_accounts);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn commands_report_a_database_that_did_not_open() {
        let db = Database::new(Err("can't open newt.db: too new".to_string()), None);
        let error = db.with(|db| screens::form_choices(db)).unwrap_err();
        assert_eq!(error.message, "can't open newt.db: too new");
        assert_eq!(error.field, None);
    }

    #[test]
    fn restore_works_on_the_open_database_and_commands_keep_working() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = Database::new(open_database(dir.path()), Some(dir.path().join("newt.db")));
        let file = dir.path().join("b.sqlite");
        let file_text = file.to_str().expect("UTF-8 path").to_string();
        state
            .with(|db| screens::back_up_now(db, &file_text))
            .expect("back up");
        let safety = state.restore(&file_text).expect("restore");
        assert!(Path::new(&safety).exists());
        assert!(state.with(|db| screens::form_choices(db)).is_ok());
        // A file that isn't a backup is refused and the database still works.
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "hello").expect("write");
        assert!(state.restore(text.to_str().expect("UTF-8 path")).is_err());
        assert!(state.with(|db| screens::form_choices(db)).is_ok());
    }

    #[test]
    fn a_database_that_did_not_open_is_restored_and_then_works() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("newt.db");
        let good = dir.path().join("good.sqlite");
        {
            let db = open_database(dir.path()).expect("open");
            newt_core::backup::write_backup(&db, &good).expect("back up");
        }
        std::fs::write(&path, "this is not a database").expect("break it");
        let _ = std::fs::remove_file(dir.path().join("newt.db-wal"));
        let _ = std::fs::remove_file(dir.path().join("newt.db-shm"));
        let state = Database::new(open_database(dir.path()), Some(path.clone()));
        assert!(state.with(|db| screens::form_choices(db)).is_err());

        let safety = state
            .restore(good.to_str().expect("UTF-8 path"))
            .expect("restore");
        assert!(safety.ends_with("-unreadable.sqlite"));
        assert!(state.with(|db| screens::form_choices(db)).is_ok());
    }

    /// A made-up own database in a temp folder, with one account in it.
    fn own_state(dir: &Path) -> Database {
        let state = Database::new(open_database(dir), Some(dir.join("newt.db")));
        add_account(&state, "Own account");
        state
    }

    fn add_account(state: &Database, name: &str) {
        state
            .with(|db| {
                let account = newt_core::model::Account::new(
                    name,
                    db.account_types().expect("types")[0].id,
                    newt_core::Currency::CAD,
                );
                db.write(|w| w.create_account(&account)).expect("account");
                Ok(())
            })
            .expect("add account");
    }

    fn account_names(state: &Database) -> Vec<String> {
        state
            .with(|db| {
                Ok(db
                    .accounts()
                    .expect("accounts")
                    .into_iter()
                    .map(|a| a.name)
                    .collect())
            })
            .expect("accounts")
    }

    fn kind(state: &Database) -> String {
        state.info().expect("info").kind
    }

    #[test]
    fn the_sample_is_a_separate_file_and_the_own_one_is_not_written() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let own = dir.path().join("newt.db");
        assert_eq!(kind(&state), "own");

        state.open_sample().expect("sample");
        assert_eq!(kind(&state), "sample");
        assert!(dir.path().join("sample").join("newt-sample.db").exists());
        let names = account_names(&state);
        assert!(names.len() > 3 && !names.contains(&"Own account".to_string()));

        // Writing in the sample can't reach the own file: compare its bytes.
        let before = std::fs::read(&own).expect("read own");
        add_account(&state, "Scratch");
        assert_eq!(std::fs::read(&own).expect("read own"), before);

        // A reset forgets the scratch account; the own data is still there.
        state.reset_sample().expect("reset");
        assert_eq!(kind(&state), "sample");
        assert!(!account_names(&state).contains(&"Scratch".to_string()));
        state.open_own().expect("back");
        assert_eq!(kind(&state), "own");
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn another_open_file_cannot_back_up_or_export_over_the_own_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let own = dir.path().join("newt.db");
        let own_text = own.to_str().expect("UTF-8 path").to_string();
        let other = dir.path().join("Other.db");
        state
            .new_file(other.to_str().expect("UTF-8 path"))
            .expect("new");
        let before = std::fs::read(&own).expect("read own");
        assert!(state.deny_own_file_target(&own_text).is_err());
        let wal = format!("{own_text}-wal");
        assert!(state.deny_own_file_target(&wal).is_err());
        assert!(
            state
                .deny_own_file_target(dir.path().join("fine.sqlite").to_str().expect("path"))
                .is_ok()
        );
        assert_eq!(std::fs::read(&own).expect("read own"), before);
    }

    #[test]
    fn a_sample_marker_inside_the_own_file_does_not_make_it_a_sample() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        state
            .with(|db| {
                db.write(|w| w.set_setting("sample_data", "true"))
                    .expect("mark");
                Ok(())
            })
            .expect("mark the own file");
        state.open_sample().expect("sample");
        state.open_own().expect("back");
        let own = dir.path().join("newt.db");
        state
            .open_file(own.to_str().expect("UTF-8 path"))
            .expect("open own");
        assert_eq!(kind(&state), "own");
        assert!(!state.in_sample());
        assert!(state.reset_sample().is_err());
        assert_eq!(account_names(&state), vec!["Own account"]);
        assert!(own.exists());
    }

    #[test]
    fn reset_only_works_on_the_sample() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        assert!(state.reset_sample().is_err());
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn backups_and_restores_are_off_in_the_sample() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let file = dir.path().join("b.sqlite");
        let file_text = file.to_str().expect("UTF-8 path").to_string();
        state
            .with(|db| screens::back_up_now(db, &file_text))
            .expect("back up the own data");
        state.open_sample().expect("sample");
        assert!(state.restore(&file_text).is_err());
        assert!(state.inspect(&file_text).is_err());
        assert!(
            state
                .with(|d| {
                    state.deny_in_sample()?;
                    screens::back_up_now(d, &file_text)
                })
                .is_err()
        );
        state.run_daily_backup();
        assert!(account_names(&state).len() > 3);
        state.open_own().expect("back");
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn new_and_open_switch_files_and_the_last_one_is_remembered() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let other = dir.path().join("Other.db");
        let other_text = other.to_str().expect("UTF-8 path").to_string();

        state.new_file(&other_text).expect("new");
        assert_eq!(kind(&state), "other");
        assert!(account_names(&state).is_empty());
        add_account(&state, "In other");
        // Making a file never replaces one that is there.
        assert!(state.new_file(&other_text).is_err());
        assert_eq!(account_names(&state), vec!["In other"]);

        // A restart opens the remembered file.
        let next = Database::new(open_database(dir.path()), Some(dir.path().join("newt.db")));
        next.open_remembered();
        assert_eq!(kind(&next), "other");
        assert_eq!(account_names(&next), vec!["In other"]);
        drop(next);

        // Going back to the own file forgets the other one.
        state.open_own().expect("own");
        let next = Database::new(open_database(dir.path()), Some(dir.path().join("newt.db")));
        next.open_remembered();
        assert_eq!(kind(&next), "own");
        assert_eq!(account_names(&next), vec!["Own account"]);
        // Open picks the file again.
        state.open_file(&other_text).expect("open");
        assert_eq!(account_names(&state), vec!["In other"]);
    }

    #[test]
    fn a_file_that_is_not_a_database_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let text = dir.path().join("notes.db");
        std::fs::write(&text, "hello").expect("write");
        let text_path = text.to_str().expect("UTF-8 path");
        assert!(state.open_file(text_path).is_err());
        assert!(state.open_file("/no/such/file.db").is_err());
        assert_eq!(std::fs::read(&text).expect("read"), b"hello");
        assert_eq!(kind(&state), "own");
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn a_remembered_file_that_is_gone_falls_back_with_a_notice() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join(LAST_FILE), "/no/such/Other.db").expect("write");
        let state = own_state(dir.path());
        state.open_remembered();
        assert_eq!(kind(&state), "own");
        assert!(state.info().expect("info").notice.is_some());
        assert!(!dir.path().join(LAST_FILE).exists());
    }

    #[test]
    fn app_version_comes_from_the_core() {
        assert_eq!(app_version(), newt_core::version());
    }

    /// Fails when a command changed but `bindings.ts` was not regenerated.
    #[test]
    fn bindings_are_current() {
        let fresh = std::env::temp_dir().join(format!("newt-bindings-{}.ts", std::process::id()));
        export_bindings(&fresh).expect("bindings export");
        let generated = std::fs::read_to_string(&fresh).expect("read generated bindings");
        let _ = std::fs::remove_file(&fresh);
        let committed = std::fs::read_to_string(bindings_path()).unwrap_or_default();
        assert!(
            generated.replace("\r\n", "\n") == committed.replace("\r\n", "\n"),
            "app/src/lib/bindings.ts is out of date. Regenerate it with:\n  \
             cargo test -p newt-app -- --ignored write_bindings"
        );
    }

    #[test]
    fn bindings_are_rewritten_only_when_they_changed() {
        let dir = std::env::temp_dir().join(format!("newt-bindings-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("bindings.ts");
        assert!(write_bindings_if_changed(&path).expect("first write"));
        let first = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .expect("modified time");
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!write_bindings_if_changed(&path).expect("second write"));
        let second = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .expect("modified time");
        assert_eq!(first, second);
        std::fs::write(&path, "stale").expect("make it stale");
        assert!(write_bindings_if_changed(&path).expect("third write"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Regenerates `bindings.ts`. Ignored by default; run it on purpose.
    #[test]
    #[ignore = "writes app/src/lib/bindings.ts; run on purpose to regenerate it"]
    fn write_bindings() {
        export_bindings(&bindings_path()).expect("bindings export");
    }
}
