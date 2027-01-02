//! The NeWT desktop app: a thin Tauri shell around `newt-core`.
//!
//! Each Tauri command here only calls the core and returns its result. No
//! rules live in this crate (see AGENTS.md).

mod assistant;
mod focus;
mod freeze;

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use assistant::Assistant;
use newt_core::Db;
use newt_core::fx::BankOfCanada;
use newt_core::recent::RecentEntry;
use newt_core::report;
use newt_core::screens::{
    self, AccountChart, AccountDetail, AccountInput, AccountSort, AccountsOverview,
    AllocationScreen, ClassInput, DashboardScreen, DatabaseInfo, DeleteCheck, EntryForm,
    EntryInput, FormChoices, GroupInput, GroupRow, Grouping, HistoryScreen, HoldingField,
    HoldingInput, HoldingSolved, HoldingsPreview, IncomeBankInput, IncomeCategoryInput,
    IncomeEditor, IncomeInput, IncomeLineInput, IncomeLinesScreen, IncomeRates, IncomeScreen,
    IncomeSectionInput, IncomeSectionTotal, IncomeYearInput, InlineSaved, KeptResult, LevelInput,
    ListsScreen, MarkedUnchanged, MilestoneEdit, MilestonesScreen, PasteApplied, PasteApply,
    PasteReview, PlanForm, PlanHoldInput, PlanScreen, PlanStepInput, ProjectionInput,
    ProjectionScreen, RateBox, RateView, RestorePreview, RetirementScreen, RowUndo, ScreenError,
    ScreenResult, SecuritiesScreen, SecurityChoice, SecurityInput, SeriesInput, SettingsScreen,
    SimulationRun, SimulationScreen, SnapshotCheck, SnapshotInput, SnapshotRecorded,
    SnapshotsScreen, SourcesEdit, StatementCheck, SuggestedPaths, TargetEditor, TargetsCheck,
    TargetsInput, TaxTreatmentInput, TodayRate, TypeColour, TypeInput, WhyScreen,
};
use specta_typescript::Typescript;
use tauri::{Manager, State};
use tauri_specta::{Builder, collect_commands};

/// The open database and where its file is.
struct Open {
    db: Db,
    path: PathBuf,
}

/// The open database, if any (spec 025). Commands run one at a time, because
/// the mutex lets only one use the database at once. Only one file is ever
/// open, and exactly one connection holds it.
struct Database {
    open: Mutex<Option<Open>>,
    /// The app-data folder: where the recent list lives and where new
    /// databases are suggested. `None` when it can't be found.
    dir: Option<PathBuf>,
    /// Why the remembered file wasn't opened at start, if it wasn't.
    notice: Mutex<Option<String>>,
    /// What to tell the user while the last database is still being opened at
    /// start (spec 025, "While NeWT is busy"); `None` once that has finished.
    starting: Mutex<Option<String>>,
    /// Held while the daily backup copies, and while a restore replaces the
    /// data under it. Taken before `open`, never while holding it.
    backing_up: Mutex<()>,
    /// Counts the databases opened, closed and restored, so that a chat never
    /// carries over from one to another (spec 039). Changed only while `open`
    /// is held.
    opening: AtomicU64,
}

const NO_DATABASE: &str = "No database is open. Open or create one first.";

impl Database {
    /// Starts with nothing open.
    fn new(dir: Option<PathBuf>) -> Database {
        Database {
            open: Mutex::new(None),
            dir,
            notice: Mutex::new(None),
            starting: Mutex::new(None),
            backing_up: Mutex::new(()),
            opening: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> ScreenResult<std::sync::MutexGuard<'_, Option<Open>>> {
        self.open.lock().map_err(|_| {
            ScreenError::general("the database is unavailable after an error: restart NeWT")
        })
    }

    fn set_notice(&self, notice: Option<String>) {
        *self.notice.lock().unwrap_or_else(|e| e.into_inner()) = notice;
    }

    fn notice(&self) -> Option<String> {
        self.notice
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Remembers the open file in the recent list. Failing to remember isn't
    /// an error the user can act on.
    fn remember(&self, path: &Path, name: &str, open: bool) {
        let Some(dir) = self.dir.as_deref() else {
            return;
        };
        let result = if open {
            newt_core::recent::push(dir, path, name)
        } else {
            Ok(())
        }
        .and_then(|()| newt_core::recent::set_open(dir, open.then_some(path)));
        if let Err(error) = result {
            eprintln!("Could not remember the open database: {error}");
        }
    }

    /// Makes `opened` the open database. The old one is closed only now, so a
    /// file that failed to open changes nothing.
    fn switch(&self, opened: newt_core::Result<Db>) -> ScreenResult<()> {
        let mut guard = self.lock()?;
        let db = opened.map_err(|e| ScreenError::general(e.to_string()))?;
        let path = db
            .path()
            .map(Path::to_path_buf)
            .ok_or_else(|| ScreenError::general("the database has no file"))?;
        let name = screens::display_name(&db)?;
        *guard = Some(Open {
            db,
            path: path.clone(),
        });
        self.changed();
        self.set_notice(None);
        self.remember(&path, &name, true);
        Ok(())
    }

    /// Opens a database file the user picked.
    fn open_file(&self, path: &str) -> ScreenResult<()> {
        self.switch(newt_core::files::open_existing(Path::new(path)))
    }

    /// Makes a new empty database file the user named, and opens it.
    fn new_file(&self, path: &str) -> ScreenResult<()> {
        self.switch(newt_core::files::create_new(Path::new(path)))
    }

    /// Builds the sample at the file the user named, and opens it.
    fn load_sample(&self, path: &str) -> ScreenResult<()> {
        self.switch(newt_core::sample::create_at(
            Path::new(path),
            screens::today(),
        ))
    }

    /// Saves the open database under a new name and switches to the copy.
    fn save_as(&self, path: &str) -> ScreenResult<()> {
        let mut guard = self.lock()?;
        let open = guard
            .as_ref()
            .ok_or_else(|| ScreenError::general(NO_DATABASE))?;
        let copy = newt_core::files::save_as(&open.db, Path::new(path))
            .map_err(|e| ScreenError::general(e.to_string()))?;
        let name = screens::display_name(&copy)?;
        let copy_path = Path::new(path).to_path_buf();
        *guard = Some(Open {
            db: copy,
            path: copy_path.clone(),
        });
        self.changed();
        self.remember(&copy_path, &name, true);
        Ok(())
    }

    /// Closes the open database. It stays in the recent list.
    fn close(&self) -> ScreenResult<()> {
        let mut guard = self.lock()?;
        if let Some(open) = guard.take() {
            self.changed();
            self.remember(&open.path, "", false);
        }
        self.set_notice(None);
        Ok(())
    }

    /// Renames the open database and keeps the recent list in step.
    fn rename(&self, name: &str) -> ScreenResult<String> {
        let mut guard = self.lock()?;
        let open = guard
            .as_mut()
            .ok_or_else(|| ScreenError::general(NO_DATABASE))?;
        let shown = screens::rename_database(&mut open.db, name)?;
        if let Some(dir) = self.dir.as_deref()
            && let Err(error) = newt_core::recent::rename(dir, &open.path, &shown)
        {
            eprintln!("Could not update the recent list: {error}");
        }
        Ok(shown)
    }

    fn recent(&self) -> Vec<newt_core::recent::RecentEntry> {
        self.dir
            .as_deref()
            .map(newt_core::recent::list)
            .unwrap_or_default()
    }

    fn remove_recent(&self, path: &str) -> ScreenResult<()> {
        match self.dir.as_deref() {
            Some(dir) => newt_core::recent::remove(dir, Path::new(path))
                .map_err(|e| ScreenError::general(e.to_string())),
            None => Ok(()),
        }
    }

    /// Says that the start is under way, before [`Database::start`] runs on
    /// another thread, so the window never sees "no database" meanwhile.
    fn begin_start(&self) {
        let last = self.dir.as_deref().and_then(|dir| {
            // Seeded first, so an install from before the recent list is told
            // about its update too.
            if let Err(error) = newt_core::recent::seed(dir) {
                eprintln!("Could not read the earlier database list: {error}");
            }
            newt_core::recent::last_open(dir)
        });
        let message = match last {
            Some(last) => opening_message(Some(Path::new(&last))),
            None => "Starting NeWT…".to_string(),
        };
        self.set_starting(Some(message));
    }

    fn set_starting(&self, message: Option<String>) {
        *self.starting.lock().unwrap_or_else(|e| e.into_inner()) = message;
    }

    fn starting(&self) -> Option<String> {
        self.starting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Runs the start and takes its message down, even if opening panics, so
    /// the window is never left waiting.
    fn finish_start(&self) {
        if std::panic::catch_unwind(AssertUnwindSafe(|| self.start())).is_err() {
            self.set_notice(Some(
                "Couldn't open the last database: NeWT hit an error".to_string(),
            ));
        }
        self.set_starting(None);
    }

    fn backup_lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.backing_up.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// At start: seeds the recent list from an earlier version, then opens
    /// the newest entry if a database was open at the last quit. A file that
    /// can't be opened is explained and nothing else is opened in its place.
    fn start(&self) {
        let Some(dir) = self.dir.as_deref() else {
            self.set_notice(Some(
                "can't find this computer's app-data folder".to_string(),
            ));
            return;
        };
        if let Err(error) = newt_core::recent::seed(dir) {
            eprintln!("Could not read the earlier database list: {error}");
        }
        let Some(last) = newt_core::recent::last_open(dir) else {
            return;
        };
        match newt_core::files::open_existing(Path::new(&last)) {
            Ok(db) => {
                if let Ok(mut guard) = self.open.lock() {
                    *guard = Some(Open {
                        db,
                        path: PathBuf::from(&last),
                    });
                }
            }
            Err(error) => self.set_notice(Some(format!("Couldn't open {last}: {error}"))),
        }
    }

    /// Which database is open, or that none is.
    fn info(&self) -> ScreenResult<DatabaseInfo> {
        let guard = self.lock()?;
        match guard.as_ref() {
            Some(open) => screens::database_info(&open.db, self.notice()),
            None => Ok(screens::closed_info(self.notice())),
        }
    }

    /// Restores a backup into the open database.
    fn restore(&self, backup: &str) -> ScreenResult<String> {
        let _backup = self.backup_lock();
        let mut guard = self.lock()?;
        let open = guard
            .as_mut()
            .ok_or_else(|| ScreenError::general(NO_DATABASE))?;
        let safety = screens::restore_backup(&mut open.db, backup, screens::now_local())?;
        self.changed();
        // A restore can bring back another name; keep the recent list in step.
        if let (Some(dir), Ok(name)) = (self.dir.as_deref(), screens::display_name(&open.db))
            && let Err(error) = newt_core::recent::rename(dir, &open.path, &name)
        {
            eprintln!("Could not update the recent list: {error}");
        }
        Ok(safety)
    }

    /// Writes today's daily backup of the open database if it is missing. It
    /// copies through a connection of its own, so no command (and so not the
    /// window) waits for it; SQLite gives the copy one consistent view. Nothing
    /// happens while no database is open.
    fn run_daily_backup(&self) {
        let _backup = self.backup_lock();
        let path = match self.lock() {
            Ok(guard) => guard.as_ref().map(|open| open.path.clone()),
            Err(_) => None,
        };
        let Some(path) = path else { return };
        let result = newt_core::files::open_existing(&path).and_then(|mut db| {
            newt_core::backup::run_daily(&mut db, screens::today(), screens::now_local())
        });
        if let Err(error) = result {
            eprintln!("Daily backup failed: {error}");
        }
    }

    fn changed(&self) {
        self.opening.fetch_add(1, Ordering::SeqCst);
    }

    /// Which opening is current.
    fn opening(&self) -> u64 {
        self.opening.load(Ordering::SeqCst)
    }

    /// Runs `f` on the database of the opening `opening`, or returns `None`
    /// when another file, or none, is open now.
    fn for_chat<T>(&self, opening: u64, f: impl FnOnce(&Db) -> T) -> Option<T> {
        let guard = self.lock().ok()?;
        let open = guard.as_ref().filter(|_| self.opening() == opening)?;
        Some(f(&open.db))
    }

    /// As [`Database::for_chat`], for the user's OK or undo of a draft card.
    fn for_chat_mut<T>(&self, opening: u64, f: impl FnOnce(&mut Db) -> T) -> Option<T> {
        let mut guard = self.lock().ok()?;
        let open = guard.as_mut().filter(|_| self.opening() == opening)?;
        Some(f(&mut open.db))
    }

    /// Runs `f` on the open database, or says that none is open.
    fn with<T>(&self, f: impl FnOnce(&mut Db) -> ScreenResult<T>) -> ScreenResult<T> {
        let mut guard = self.lock()?;
        match guard.as_mut() {
            Some(open) => f(&mut open.db),
            None => Err(ScreenError::general(NO_DATABASE)),
        }
    }
}

/// The words shown while the database at `path` opens.
fn opening_message(path: Option<&Path>) -> String {
    if path.is_some_and(newt_core::files::needs_update) {
        "Updating your database. This happens once.".to_string()
    } else {
        "Opening your database…".to_string()
    }
}

/// The message to show while the last database is still opening at start, or
/// `None` once NeWT is ready. Never waits for the database.
#[tauri::command]
fn startup_message(db: State<'_, Database>) -> Option<String> {
    db.starting()
}

/// The message to show while the database at `path` opens.
#[tauri::command(async)]
fn database_opening_message(path: String) -> String {
    opening_message(Some(Path::new(&path)))
}

/// Where the freeze recorder takes its events, once it has started.
#[derive(Default)]
struct Recorder(OnceLock<Sender<freeze::Event>>);

impl Recorder {
    fn send(&self, event: freeze::Event) {
        if let Some(events) = self.0.get() {
            // The recorder stopping must not disturb the app.
            let _ = events.send(event);
        }
    }
}

/// The page's once-a-second report to the freeze recorder (spec 035). Each one
/// is also when NeWT looks for the launch fault that leaves it deaf to clicks.
#[tauri::command]
fn freeze_beat(
    window: tauri::WebviewWindow,
    recorder: State<'_, Recorder>,
    deafness: State<'_, Mutex<focus::Deafness>>,
    beat: freeze::PageBeat,
) {
    recorder.send(freeze::Event::Beat(beat, window.is_focused().ok()));
    let repair = deafness
        .lock()
        .is_ok_and(|mut d| d.look(focus::is_active(), focus::is_deaf(), Instant::now()));
    if repair {
        let passed = focus::hand_to_dock();
        recorder.send(freeze::Event::Note(format!(
            "repair: in front but not active; asked the Dock to take focus: {passed}"
        )));
        if passed {
            take_focus_back(window);
        }
    }
}

/// Takes the front back once the Dock has it, asking again until NeWT is active,
/// and logs how it ended: left with the Dock, NeWT would be worse off than before.
fn take_focus_back(window: tauri::WebviewWindow) {
    std::thread::spawn(move || {
        let (answers, answered) = std::sync::mpsc::channel();
        let mut passed = false;
        // Two seconds, well past what a switch of apps takes.
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(100));
            let (again, answers) = (window.clone(), answers.clone());
            let asked = window.run_on_main_thread(move || {
                let front = focus::front();
                let step = focus::take_back_step(front, focus::is_active(), passed);
                if step == focus::Step::Ask {
                    // A window that has gone away has no focus to take.
                    let _ = again.set_focus();
                }
                let _ = answers.send((front, step));
            });
            let Some((front, step)) = asked.ok().and_then(|()| answered.recv().ok()) else {
                return;
            };
            passed |= front == focus::Front::Dock;
            if step == focus::Step::Stop {
                break;
            }
        }
        let again = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let Some(recorder) = again.try_state::<Recorder>() {
                recorder.send(freeze::Event::Note(format!(
                    "repair: ended with the Dock seen: {passed}, front: {:?}, active: {}",
                    focus::front(),
                    focus::is_active()
                )));
            }
        });
    });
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
    type_name: Option<String>,
    less_loans: bool,
    sort: Option<AccountSort>,
) -> Result<AccountsOverview, ScreenError> {
    db.with(|db| {
        screens::accounts_overview_sorted(
            db,
            screens::today(),
            &display_currency,
            grouping,
            show_closed,
            type_name.as_deref(),
            less_loans,
            sort,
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

/// The entry form opened by Update: dated today, started from the latest
/// entry, with the pencil's typed `amount` carried into a single part.
#[tauri::command]
fn entry_form_from_update(
    db: State<'_, Database>,
    account_id: String,
    amount: Option<String>,
) -> Result<EntryForm, ScreenError> {
    db.with(|db| {
        screens::entry_form_from_update(db, &account_id, amount.as_deref(), screens::today())
    })
}

/// The typed statement total against the typed holdings (never blocks a save).
#[tauri::command]
fn statement_check(
    db: State<'_, Database>,
    account_id: String,
    holdings: Vec<HoldingInput>,
    date: String,
    statement_total: String,
) -> Result<StatementCheck, ScreenError> {
    db.with(|db| screens::statement_check(db, &account_id, &holdings, &date, &statement_total))
}

/// Units, price per unit and total on a holding line: any two give the third.
#[tauri::command]
fn solve_holding(
    edited: Option<HoldingField>,
    target: Option<HoldingField>,
    units: String,
    price: String,
    total: String,
) -> Option<HoldingSolved> {
    screens::solve_holding(edited, target, &units, &price, &total)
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
fn type_colours(db: State<'_, Database>) -> Result<Vec<TypeColour>, ScreenError> {
    db.with(|db| screens::type_colours(db))
}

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
    db.with(|db| screens::security_choices(db, newt_core::Currency::CAD))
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

/// Saves one balance from the Accounts list, dated today (spec 026).
#[tauri::command]
fn save_inline_balance(
    db: State<'_, Database>,
    account_id: String,
    amount: String,
    display_currency: String,
) -> Result<InlineSaved, ScreenError> {
    db.with(|db| {
        screens::save_inline_balance(
            db,
            &account_id,
            &amount,
            screens::today(),
            &display_currency,
        )
    })
}

/// Puts back a balance saved from the Accounts list.
#[tauri::command]
fn undo_inline_balance(db: State<'_, Database>, undo: RowUndo) -> Result<(), ScreenError> {
    db.with(|db| screens::undo_inline_balance(db, &undo))
}

/// Stores a USD to CAD rate typed for `date`, as `manual`.
#[tauri::command]
fn save_manual_rate(
    db: State<'_, Database>,
    date: String,
    rate: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_manual_rate(db, &date, &rate))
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

/// The rate the sidebar shows (spec 032).
#[tauri::command]
fn today_rate(db: State<'_, Database>) -> Result<Option<TodayRate>, ScreenError> {
    db.with(|db| screens::today_rate(db, screens::today()))
}

/// Fetches today's rate and stores it; true when it wrote one. As with
/// [`fetch_update_rate`], the database isn't held while the request runs.
#[tauri::command]
async fn fetch_today_rate(db: State<'_, Database>) -> Result<bool, ScreenError> {
    let today = screens::today();
    let opening = db.opening();
    let fetched = tauri::async_runtime::spawn_blocking(move || {
        screens::fetch_today_rate(&BankOfCanada::new(), today)
    })
    .await
    .map_err(|e| ScreenError::general(format!("the rate fetch stopped: {e}")))??;
    // Not into a file opened while the request ran.
    db.for_chat_mut(opening, |db| screens::save_today_rate(db, fetched))
        .unwrap_or(Ok(false))
}

/// The dashboard in `display_currency` (CAD or USD), with the large chart over
/// `range` and the Trends cards over `trends_range`.
#[tauri::command]
fn dashboard_screen(
    db: State<'_, Database>,
    range: String,
    trends_range: String,
    display_currency: String,
) -> Result<DashboardScreen, ScreenError> {
    db.with(|db| {
        screens::dashboard_screen(
            db,
            &range,
            &trends_range,
            &display_currency,
            screens::today(),
        )
    })
}

/// The Charts screen's dashboard charts: every card, hidden or not.
#[tauri::command]
fn charts_screen(
    db: State<'_, Database>,
    range: String,
    trends_range: String,
    display_currency: String,
) -> Result<DashboardScreen, ScreenError> {
    db.with(|db| {
        screens::charts_screen(
            db,
            &range,
            &trends_range,
            &display_currency,
            screens::today(),
        )
    })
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

/// The target editor for an effective date (`None` is today).
#[tauri::command]
fn target_editor(
    db: State<'_, Database>,
    effective_on: Option<String>,
) -> Result<TargetEditor, ScreenError> {
    db.with(|db| screens::target_editor(db, effective_on.as_deref(), screens::today()))
}

/// The group totals for the shares typed in the target editor.
#[tauri::command]
fn check_targets(
    db: State<'_, Database>,
    input: TargetsInput,
) -> Result<TargetsCheck, ScreenError> {
    db.with(|db| screens::check_targets(db, &input))
}

/// Saves a set of targets; returns the set's ID.
#[tauri::command]
fn save_targets(db: State<'_, Database>, input: TargetsInput) -> Result<String, ScreenError> {
    db.with(|db| screens::save_targets(db, &input, screens::today()))
}

/// Deletes a set of targets.
#[tauri::command]
fn delete_targets(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_targets(db, &id))
}

/// The net worth milestones as of today.
#[tauri::command]
fn milestones_screen(db: State<'_, Database>) -> Result<MilestonesScreen, ScreenError> {
    db.with(|db| screens::milestones_screen(db, screens::today()))
}

/// The milestones as they would be after saving `edit`; writes nothing.
#[tauri::command]
fn preview_milestone(
    db: State<'_, Database>,
    edit: MilestoneEdit,
) -> Result<MilestonesScreen, ScreenError> {
    db.with(|db| screens::preview_milestone(db, &edit, screens::today()))
}

/// Adds or changes one milestone.
#[tauri::command]
fn save_milestone(db: State<'_, Database>, edit: MilestoneEdit) -> Result<(), ScreenError> {
    db.with(|db| screens::save_milestone(db, &edit))
}

/// Deletes a milestone.
#[tauri::command]
fn delete_milestone(db: State<'_, Database>, date: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_milestone(db, &date))
}

/// The Projection screen as of today. `typed` previews fields unsaved.
#[tauri::command]
fn projection_screen(
    db: State<'_, Database>,
    range: String,
    typed: Option<ProjectionInput>,
) -> Result<ProjectionScreen, ScreenError> {
    db.with(|db| screens::projection_screen(db, &range, typed.as_ref(), screens::today()))
}

/// Saves the Projection screen's fields.
#[tauri::command]
fn save_projection(
    db: State<'_, Database>,
    input: ProjectionInput,
    shown: ProjectionInput,
    currency: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_projection(db, &input, &shown, &currency, screens::today()))
}

/// Records a property's assessed value.
#[tauri::command]
fn save_assessment(
    db: State<'_, Database>,
    account_id: String,
    date: String,
    value: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_assessment(db, &account_id, &date, &value, screens::today()))
}

#[tauri::command]
fn delete_assessment(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_assessment(db, &id))
}

/// Sets the target for the value on the books as a percent of assessed.
#[tauri::command]
fn set_assessed_target(db: State<'_, Database>, percent: String) -> Result<(), ScreenError> {
    db.with(|db| screens::set_assessed_target(db, &percent))
}

/// Adds or changes a series on the Projection chart.
#[tauri::command]
fn save_series(
    db: State<'_, Database>,
    input: SeriesInput,
    shown: SeriesInput,
    currency: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_series(db, &input, &shown, &currency))
}

/// Deletes a series and its points.
#[tauri::command]
fn delete_series(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_series(db, &id))
}

/// Switches a chart line on or off.
#[tauri::command]
fn show_line(db: State<'_, Database>, key: String, shown: bool) -> Result<(), ScreenError> {
    db.with(|db| screens::show_line(db, &key, shown))
}

/// Every series, for the Targets screen.
#[tauri::command]
fn series_screen(db: State<'_, Database>) -> Result<screens::SeriesScreen, ScreenError> {
    db.with(|db| screens::series_screen(db, screens::today()))
}

/// The Retirement screen as of today.
#[tauri::command]
fn retirement_screen(db: State<'_, Database>) -> Result<RetirementScreen, ScreenError> {
    db.with(|db| screens::retirement_screen(db, screens::today()))
}

/// "Your plan" and the saved results on Retirement (spec 048).
#[tauri::command]
fn simulation_screen(
    db: State<'_, Database>,
    plan: String,
) -> Result<SimulationScreen, ScreenError> {
    db.with(|db| screens::simulation_screen(db, &plan, screens::today()))
}

/// Saves the fields of a plan and returns its ID.
#[tauri::command]
fn save_retirement_plan(
    db: State<'_, Database>,
    input: PlanForm,
    shown: PlanForm,
    currency: String,
) -> Result<String, ScreenError> {
    db.with(|db| screens::save_retirement_plan(db, &input, &shown, &currency))
}

#[tauri::command]
fn add_retirement_plan(db: State<'_, Database>, from: String) -> Result<String, ScreenError> {
    db.with(|db| screens::add_retirement_plan(db, &from))
}

#[tauri::command]
fn delete_retirement_plan(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_retirement_plan(db, &id))
}

#[tauri::command]
fn set_class_behaviour(
    db: State<'_, Database>,
    class: String,
    behaves: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::set_class_behaviour(db, &class, &behaves))
}

/// Runs a plan. The database is held only while its figures are gathered.
#[tauri::command]
async fn run_retirement_simulation(
    db: State<'_, Database>,
    plan: String,
) -> Result<SimulationRun, ScreenError> {
    let of = db.with(|db| screens::simulation_inputs(db, &plan, screens::today()))?;
    tauri::async_runtime::spawn_blocking(move || screens::run_simulation(&of))
        .await
        .map_err(|e| ScreenError::general(e.to_string()))?
}

#[tauri::command]
fn save_retirement_result(db: State<'_, Database>, kept: KeptResult) -> Result<(), ScreenError> {
    db.with(|db| screens::save_retirement_result(db, &kept, screens::today()))
}

#[tauri::command]
fn delete_retirement_result(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_retirement_result(db, &id))
}

/// The Plan screen as of today (spec 044).
#[tauri::command]
fn plan_screen(db: State<'_, Database>) -> Result<PlanScreen, ScreenError> {
    db.with(|db| screens::plan_screen(db, screens::today()))
}

/// Adds or changes a step of the plan.
#[tauri::command]
fn save_plan_step(db: State<'_, Database>, input: PlanStepInput) -> Result<(), ScreenError> {
    db.with(|db| screens::save_plan_step(db, &input))
}

/// Ticks a step off, or puts it back.
#[tauri::command]
fn set_plan_step_done(db: State<'_, Database>, id: String, done: bool) -> Result<(), ScreenError> {
    db.with(|db| screens::set_plan_step_done(db, &id, done, screens::today()))
}

#[tauri::command]
fn delete_plan_step(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_plan_step(db, &id))
}

/// Adds or changes something not to buy.
#[tauri::command]
fn save_plan_hold(db: State<'_, Database>, input: PlanHoldInput) -> Result<(), ScreenError> {
    db.with(|db| screens::save_plan_hold(db, &input))
}

#[tauri::command]
fn delete_plan_hold(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_plan_hold(db, &id))
}

#[tauri::command]
fn save_plan_notes(db: State<'_, Database>, notes: String) -> Result<(), ScreenError> {
    db.with(|db| screens::save_plan_notes(db, &notes))
}

/// The Income screen as of today (spec 036).
#[tauri::command]
fn income_screen(db: State<'_, Database>) -> Result<IncomeScreen, ScreenError> {
    db.with(|db| screens::income_screen(db, screens::today()))
}

/// Saves the typed income figures that changed.
#[tauri::command]
fn save_income_years(
    db: State<'_, Database>,
    years: Vec<IncomeYearInput>,
    shown: Vec<IncomeYearInput>,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_income_years(db, &years, &shown, screens::today()))
}

/// Deletes a year's typed income figures.
#[tauri::command]
fn delete_income_figures(db: State<'_, Database>, year: i32) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_income_figures(db, year))
}

/// Fetches the rates the Income screen lacks. As with
/// [`fetch_update_rate`], the database isn't held while the requests run.
#[tauri::command]
async fn fetch_income_rates(db: State<'_, Database>) -> Result<IncomeRates, ScreenError> {
    let today = screens::today();
    let wanted = db.with(|db| screens::income_rates_wanted(db, today))?;
    if wanted.is_empty() {
        return Ok(IncomeRates::default());
    }
    let (rates, error) = tauri::async_runtime::spawn_blocking(move || {
        screens::fetch_income_rates(&BankOfCanada::new(), &wanted, today)
    })
    .await
    .map_err(|e| ScreenError::general(format!("the rate fetch stopped: {e}")))?;
    if !rates.is_empty() {
        db.with(|db| screens::save_income_rates(db, &rates))?;
    }
    Ok(IncomeRates {
        saved: !rates.is_empty(),
        error,
    })
}

/// The lines of one section, for the Money flow view.
#[tauri::command]
fn income_lines_screen(
    db: State<'_, Database>,
    section: Option<String>,
) -> Result<IncomeLinesScreen, ScreenError> {
    db.with(|db| screens::income_lines_screen(db, section.as_deref(), screens::today()))
}

/// Saves what is typed about a section's bank balances.
#[tauri::command]
fn save_income_bank(
    db: State<'_, Database>,
    section: String,
    bank: IncomeBankInput,
    shown: IncomeBankInput,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_income_bank(db, &section, &bank, &shown))
}

/// Creates the starting income categories, if there are none.
#[tauri::command]
fn add_starter_categories(db: State<'_, Database>) -> Result<(), ScreenError> {
    db.with(screens::add_starter_categories)
}

/// The one-page editor of a section's income lines.
#[tauri::command]
fn income_section_editor(
    db: State<'_, Database>,
    section: Option<String>,
) -> Result<IncomeEditor, ScreenError> {
    db.with(|db| screens::income_section_editor(db, section.as_deref(), screens::today()))
}

/// Makes an income section, with another's rows if asked.
#[tauri::command]
fn new_income_section(
    db: State<'_, Database>,
    section: IncomeSectionInput,
    copy_from: Option<String>,
) -> Result<String, ScreenError> {
    db.with(|db| screens::new_income_section(db, &section, copy_from.as_deref(), screens::today()))
}

#[tauri::command]
fn delete_income_section(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_income_section(db, &id))
}

/// The totals of the lines being typed.
#[tauri::command]
fn income_year_totals(
    db: State<'_, Database>,
    year: i32,
    lines: Vec<IncomeLineInput>,
) -> Result<Vec<IncomeSectionTotal>, ScreenError> {
    db.with(|db| screens::income_year_totals(db, year, &lines))
}

/// Saves a section and its income lines.
#[tauri::command]
fn save_income_section_lines(
    db: State<'_, Database>,
    section: IncomeSectionInput,
    shown_section: IncomeSectionInput,
    lines: Vec<IncomeLineInput>,
    shown: Vec<IncomeLineInput>,
) -> Result<(), ScreenError> {
    db.with(|db| {
        screens::save_income_section_lines(
            db,
            &section,
            &shown_section,
            &lines,
            &shown,
            screens::today(),
        )
    })
}

#[tauri::command]
fn save_income_category(
    db: State<'_, Database>,
    category: IncomeCategoryInput,
    shown: Option<IncomeCategoryInput>,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_income_category(db, &category, shown.as_ref()))
}

#[tauri::command]
fn move_income_category(db: State<'_, Database>, id: String, up: bool) -> Result<(), ScreenError> {
    db.with(|db| screens::move_income_category(db, &id, up))
}

#[tauri::command]
fn delete_income_category(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_income_category(db, &id))
}

/// Adds or changes a retirement level.
#[tauri::command]
fn save_retirement_level(
    db: State<'_, Database>,
    input: LevelInput,
    shown: LevelInput,
    currency: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_retirement_level(db, &input, &shown, &currency))
}

/// Deletes a retirement level.
#[tauri::command]
fn delete_retirement_level(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_retirement_level(db, &id))
}

/// Adds or changes a pension or other income.
#[tauri::command]
fn save_retirement_income(db: State<'_, Database>, input: IncomeInput) -> Result<(), ScreenError> {
    db.with(|db| screens::save_retirement_income(db, &input))
}

/// Deletes a pension or other income.
#[tauri::command]
fn delete_retirement_income(db: State<'_, Database>, id: String) -> Result<(), ScreenError> {
    db.with(|db| screens::delete_retirement_income(db, &id))
}

/// Saves the year of birth and the inflation the retirement screen uses.
#[tauri::command]
fn save_retirement_assumptions(
    db: State<'_, Database>,
    born: String,
    inflation: String,
) -> Result<(), ScreenError> {
    db.with(|db| screens::save_retirement_assumptions(db, &born, &inflation, screens::today()))
}

/// Saves the retirement sources, which buckets they hold and the home.
#[tauri::command]
fn save_retirement_sources(db: State<'_, Database>, edit: SourcesEdit) -> Result<(), ScreenError> {
    db.with(|db| screens::save_retirement_sources(db, &edit))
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

/// Remembers which dashboard chart cards are hidden on this computer.
#[tauri::command]
fn set_dashboard_hidden_charts(
    db: State<'_, Database>,
    hidden: Vec<String>,
) -> Result<(), ScreenError> {
    db.with(|db| screens::set_dashboard_hidden_charts(db, &hidden))
}

/// Remembers the net worth chart's "Hover values" switch on this computer.
#[tauri::command]
fn set_dashboard_hover_values(db: State<'_, Database>, on: bool) -> Result<(), ScreenError> {
    db.with(|db| screens::set_dashboard_hover_values(db, on))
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

/// What the Why it changed screen shows (spec 041).
#[tauri::command]
fn why_screen(
    db: State<'_, Database>,
    from: Option<String>,
    to: Option<String>,
    display_currency: String,
) -> Result<WhyScreen, ScreenError> {
    db.with(|db| {
        screens::why_screen(
            db,
            screens::today(),
            from.as_deref(),
            to.as_deref(),
            &display_currency,
        )
    })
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

/// What the History screen shows (spec 028).
#[tauri::command]
fn history_screen(
    db: State<'_, Database>,
    display_currency: String,
) -> Result<HistoryScreen, ScreenError> {
    db.with(|db| screens::history_screen(db, screens::today(), &display_currency))
}

/// What deleting these entries would do, without deleting anything.
#[tauri::command]
fn check_delete_entries(
    db: State<'_, Database>,
    ids: Vec<String>,
    display_currency: String,
) -> Result<DeleteCheck, ScreenError> {
    db.with(|db| screens::check_delete_entries(db, &ids, &display_currency))
}

/// Deletes entries in one write; returns their IDs for Undo.
#[tauri::command]
fn delete_entries(db: State<'_, Database>, ids: Vec<String>) -> Result<Vec<String>, ScreenError> {
    db.with(|db| screens::delete_entries(db, &ids))
}

/// Puts back entries deleted by `delete_entries`; returns how many.
#[tauri::command]
fn restore_entries(db: State<'_, Database>, ids: Vec<String>) -> Result<u32, ScreenError> {
    db.with(|db| screens::restore_entries(db, &ids))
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
#[tauri::command(async)]
fn back_up_now(db: State<'_, Database>, path: String) -> Result<String, ScreenError> {
    db.with(|d| screens::back_up_now(d, &path))
}

/// Checks a picked backup and shows it next to the current data.
#[tauri::command(async)]
fn inspect_backup(db: State<'_, Database>, path: String) -> Result<RestorePreview, ScreenError> {
    db.with(|d| screens::inspect_backup(d, &path))
}

/// Replaces all data with the backup at `path`; returns the safety copy.
#[tauri::command(async)]
fn restore_backup(db: State<'_, Database>, path: String) -> Result<String, ScreenError> {
    db.restore(&path)
}

/// Exports every record to a JSON file.
#[tauri::command(async)]
fn export_json(db: State<'_, Database>, path: String) -> Result<String, ScreenError> {
    db.with(|d| screens::export_json(d, &path))
}

/// Exports every record as CSV files into a new folder inside `parent`.
#[tauri::command(async)]
fn export_csv(db: State<'_, Database>, parent: String) -> Result<String, ScreenError> {
    db.with(|db| screens::export_csv(db, &parent, screens::today()))
}

/// Saves the estate summary (spec 042) as a PDF at `path`.
#[tauri::command(async)]
fn export_estate_summary(
    db: State<'_, Database>,
    path: String,
    display_currency: String,
) -> Result<String, ScreenError> {
    db.with(|db| screens::export_estate_summary(db, &path, &display_currency, screens::today()))
}

/// What the save window for the snapshot PDF (spec 045) starts with.
#[tauri::command]
fn snapshot_pdf_suggestion(db: State<'_, Database>, date: String) -> Result<String, ScreenError> {
    db.with(|db| report::suggested_path(db, report::snapshot_date(&date, screens::today())?))
}

/// Saves the snapshot PDF at `path`.
#[tauri::command(async)]
fn export_snapshot_pdf(
    db: State<'_, Database>,
    path: String,
    date: String,
) -> Result<String, ScreenError> {
    db.with(|db| {
        let today = screens::today();
        report::export(db, &path, report::snapshot_date(&date, today)?, today)
    })
}

/// Which database file is open.
#[tauri::command]
fn database_info(db: State<'_, Database>) -> Result<DatabaseInfo, ScreenError> {
    db.info()
}

/// Opens a NeWT database file the user picked.
#[tauri::command(async)]
fn open_database_file(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    path: String,
) -> Result<(), ScreenError> {
    db.open_file(&path)?;
    back_up_soon(app);
    Ok(())
}

/// Makes a new empty database at `path` and opens it.
#[tauri::command(async)]
fn new_database_file(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    path: String,
) -> Result<(), ScreenError> {
    db.new_file(&path)?;
    back_up_soon(app);
    Ok(())
}

/// Builds the made-up sample at `path` and opens it like any database.
#[tauri::command(async)]
fn load_sample_database(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    path: String,
) -> Result<(), ScreenError> {
    db.load_sample(&path)?;
    back_up_soon(app);
    Ok(())
}

/// Saves the open database under a new file name and opens the copy.
#[tauri::command(async)]
fn save_database_as(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    path: String,
) -> Result<(), ScreenError> {
    db.save_as(&path)?;
    back_up_soon(app);
    Ok(())
}

/// Closes the open database; the start screen shows.
#[tauri::command]
fn close_database(
    db: State<'_, Database>,
    assistant: State<'_, Assistant>,
) -> Result<(), ScreenError> {
    assistant.end_chat();
    db.close()
}

/// Renames the open database; returns the name now shown.
#[tauri::command]
fn rename_database(db: State<'_, Database>, name: String) -> Result<String, ScreenError> {
    db.rename(&name)
}

/// The recently opened databases of this computer, newest first.
#[tauri::command]
fn recent_databases(db: State<'_, Database>) -> Vec<RecentEntry> {
    db.recent()
}

/// Forgets a recent database. The file is not touched.
#[tauri::command]
fn remove_recent_database(db: State<'_, Database>, path: String) -> Result<(), ScreenError> {
    db.remove_recent(&path)
}

/// Where the new-file dialogs should start for `file_name`.
#[tauri::command]
fn suggested_database_path(db: State<'_, Database>, file_name: String) -> Option<String> {
    newt_core::files::suggested_new_path(db.dir.as_deref()?, &file_name)
        .map(|path| path.display().to_string())
}

/// Quits NeWT, for the sidebar's Quit button. The open database stays in the
/// recent list as open, so the next start opens it again (spec 025).
#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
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
            save_assessment,
            delete_assessment,
            set_assessed_target,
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
            type_colours,
            lists_screen,
            save_account_type,
            delete_account_type,
            move_account_type,
            securities_screen,
            solve_holding,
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
            save_inline_balance,
            undo_inline_balance,
            save_manual_rate,
            entry_form_from_update,
            statement_check,
            fetch_update_rate,
            today_rate,
            fetch_today_rate,
            dashboard_screen,
            charts_screen,
            milestones_screen,
            preview_milestone,
            save_milestone,
            delete_milestone,
            projection_screen,
            save_projection,
            save_series,
            delete_series,
            show_line,
            series_screen,
            retirement_screen,
            simulation_screen,
            save_retirement_plan,
            add_retirement_plan,
            delete_retirement_plan,
            set_class_behaviour,
            run_retirement_simulation,
            save_retirement_result,
            delete_retirement_result,
            income_screen,
            save_income_years,
            delete_income_figures,
            fetch_income_rates,
            income_lines_screen,
            add_starter_categories,
            income_section_editor,
            new_income_section,
            delete_income_section,
            income_year_totals,
            save_income_section_lines,
            save_income_bank,
            save_income_category,
            move_income_category,
            delete_income_category,
            save_retirement_level,
            delete_retirement_level,
            save_retirement_sources,
            save_retirement_income,
            delete_retirement_income,
            save_retirement_assumptions,
            plan_screen,
            save_plan_step,
            set_plan_step_done,
            delete_plan_step,
            save_plan_hold,
            delete_plan_hold,
            save_plan_notes,
            allocation_screen,
            target_editor,
            check_targets,
            save_targets,
            delete_targets,
            account_chart,
            dashboard_currency,
            set_dashboard_currency,
            set_dashboard_hidden_charts,
            set_dashboard_hover_values,
            snapshot_check,
            record_snapshot,
            undo_snapshot,
            mark_unchanged,
            undo_mark_unchanged,
            snapshots_screen,
            why_screen,
            update_snapshot,
            delete_snapshot,
            history_screen,
            check_delete_entries,
            delete_entries,
            restore_entries,
            settings_screen,
            set_backup_folder,
            suggested_paths,
            back_up_now,
            inspect_backup,
            restore_backup,
            export_json,
            export_csv,
            export_estate_summary,
            snapshot_pdf_suggestion,
            export_snapshot_pdf,
            database_info,
            open_database_file,
            new_database_file,
            load_sample_database,
            save_database_as,
            close_database,
            quit_app,
            rename_database,
            recent_databases,
            remove_recent_database,
            suggested_database_path,
            startup_message,
            database_opening_message,
            freeze_beat,
            assistant::assistant_status,
            assistant::assistant_check,
            assistant::assistant_set_provider,
            assistant::assistant_save_key,
            assistant::assistant_remove_key,
            assistant::assistant_set_model,
            assistant::assistant_set_claude_path,
            assistant::assistant_attach,
            assistant::assistant_send,
            assistant::assistant_stop,
            assistant::assistant_new_chat,
            assistant::assistant_save_drafts,
            assistant::assistant_undo_drafts,
            assistant::assistant_draft_form,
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

/// Writes today's daily backup of the database just opened, on a background
/// thread so the screen doesn't wait for the copy.
fn back_up_soon(app: tauri::AppHandle) {
    std::thread::spawn(move || app.state::<Database>().run_daily_backup());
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

    let commands = builder.invoke_handler();

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Recent databases are remembered in the OS app-data folder for
            // NeWT's identifier. Nothing is created until the user picks a file.
            let state = Database::new(app.path().app_data_dir().ok());
            state.begin_start();
            app.manage(state);
            app.manage(Assistant::default());
            app.manage(Mutex::new(focus::Deafness::default()));
            let recorder = Recorder::default();
            if let Ok(dir) = app.path().app_log_dir() {
                let window = app.handle().clone();
                let _ = recorder.0.set(freeze::start(dir, move |events| {
                    let _ = window.run_on_main_thread(move || {
                        let _ = events.send(freeze::Event::Pong);
                    });
                }));
            }
            app.manage(recorder);
            // Opening can take seconds (an old database is converted), so it
            // runs beside the window, which stays responsive and says so.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                handle.state::<Database>().finish_start();
                start_daily_backups(handle.clone());
                // Looks for Claude Code; nothing is sent to Anthropic.
                handle
                    .state::<Assistant>()
                    .check(handle.state::<Database>().inner());
            });
            Ok(())
        })
        .invoke_handler(move |invoke| {
            // The recorder notes each command's name, and how long the ones
            // that run on the window's thread hold it.
            let name = invoke.message.command().to_string();
            if name == "freeze_beat" {
                return commands(invoke);
            }
            let webview = invoke.message.webview_ref().clone();
            let Some(recorder) = webview.try_state::<Recorder>() else {
                return commands(invoke);
            };
            recorder.send(freeze::Event::CommandStarted(name));
            let handled = commands(invoke);
            recorder.send(freeze::Event::CommandReturned);
            handled
        })
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|handle, event| {
            // Claude Code must not outlive NeWT.
            if let tauri::RunEvent::Exit = event
                && let Some(assistant) = handle.try_state::<Assistant>()
            {
                assistant.shut_down();
            }
        }),
        Err(error) => {
            eprintln!("NeWT stopped with an error: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use newt_core::Queries;

    fn text(path: &Path) -> String {
        path.to_str().expect("UTF-8 path").to_string()
    }

    /// A state with a made-up database `Own.db` open, with one account in it.
    fn own_state(dir: &Path) -> Database {
        let state = Database::new(Some(dir.to_path_buf()));
        state.new_file(&text(&dir.join("Own.db"))).expect("new");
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

    fn shown_name(state: &Database) -> String {
        state.info().expect("info").name
    }

    #[test]
    fn the_start_is_announced_until_it_has_finished() {
        let dir = tempfile::tempdir().expect("temp dir");
        own_state(dir.path());
        let state = Database::new(Some(dir.path().to_path_buf()));
        state.begin_start();
        assert_eq!(state.starting().as_deref(), Some("Opening your database…"));
        state.finish_start();
        assert_eq!(state.starting(), None);
        assert!(state.info().expect("info").open);
    }

    #[test]
    fn the_daily_backup_does_not_hold_the_database() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        // Held as a command would hold it: the backup needs it only to learn
        // the path, then works without it.
        std::thread::scope(|scope| {
            let restoring = state.backup_lock();
            let backup = scope.spawn(|| state.run_daily_backup());
            assert!(state.with(|db| screens::form_choices(db)).is_ok());
            drop(restoring);
            backup.join().expect("backup");
        });
        let screen = state
            .with(|db| screens::settings_screen(db))
            .expect("settings");
        assert!(screen.last_backup.is_some());
    }

    #[test]
    fn nothing_is_open_at_first_and_commands_say_so() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = Database::new(Some(dir.path().to_path_buf()));
        state.start();
        let info = state.info().expect("info");
        assert!(!info.open);
        let error = state.with(|db| screens::form_choices(db)).unwrap_err();
        assert_eq!(error.message, NO_DATABASE);
        // Nothing was created on disk except possibly the (empty) recent list.
        assert!(!dir.path().join("newt.db").exists());
        assert!(state.recent().is_empty());
        // A daily backup with nothing open does nothing.
        state.run_daily_backup();
    }

    #[test]
    fn commands_use_the_opened_database() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let types = state
            .with(|db| screens::form_choices(db))
            .expect("form choices")
            .types;
        assert!(types.iter().any(|t| t.name == "Cash"));
        let info = state.info().expect("info");
        assert!(info.open);
        assert_eq!(info.name, "Own");
    }

    #[test]
    fn restore_works_on_the_open_database_and_commands_keep_working() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let file = dir.path().join("b.sqlite");
        let file_text = text(&file);
        state
            .with(|db| screens::back_up_now(db, &file_text))
            .expect("back up");
        let safety = state.restore(&file_text).expect("restore");
        assert!(Path::new(&safety).exists());
        assert!(state.with(|db| screens::form_choices(db)).is_ok());
        // A file that isn't a backup is refused and the database still works.
        let notes = dir.path().join("notes.txt");
        std::fs::write(&notes, "hello").expect("write");
        assert!(state.restore(&text(&notes)).is_err());
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn the_sample_is_just_another_database() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let own = dir.path().join("Own.db");
        let sample = dir.path().join("Sample.db");
        state.load_sample(&text(&sample)).expect("sample");
        assert_eq!(shown_name(&state), "Sample");
        assert!(account_names(&state).len() > 3);
        // It can be renamed, backed up and restored like any file.
        assert_eq!(state.rename("Practice").expect("rename"), "Practice");
        let backup = dir.path().join("s.sqlite");
        state
            .with(|db| screens::back_up_now(db, &text(&backup)))
            .expect("back up");
        state.restore(&text(&backup)).expect("restore");
        // Loading again at the same file is refused.
        assert!(state.load_sample(&text(&sample)).is_err());
        assert_eq!(shown_name(&state), "Practice");

        // Writing in the sample can't reach the other file: compare its bytes.
        let before = std::fs::read(&own).expect("read own");
        add_account(&state, "Scratch");
        assert!(std::fs::read(&own).expect("read own") == before);
        state.open_file(&text(&own)).expect("open own");
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn rename_shows_everywhere_and_updates_the_recent_list() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        assert_eq!(shown_name(&state), "Own");
        state.rename("  Family plan ").expect("rename");
        assert_eq!(shown_name(&state), "Family plan");
        assert_eq!(state.recent()[0].name, "Family plan");
        assert!(state.rename(&"x".repeat(81)).is_err());
        state.rename("").expect("clear");
        assert_eq!(shown_name(&state), "Own");
        assert_eq!(state.recent()[0].name, "Own");
    }

    #[test]
    fn close_shows_nothing_and_reopening_works() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        state.close().expect("close");
        assert!(!state.info().expect("info").open);
        assert!(state.with(|db| screens::form_choices(db)).is_err());
        // Close keeps the entry in the recent list.
        let recent = state.recent();
        assert_eq!(recent.len(), 1);
        state.open_file(&recent[0].path).expect("reopen");
        assert_eq!(account_names(&state), vec!["Own account"]);
        // Quitting after Close starts on the start screen.
        state.close().expect("close");
        let next = Database::new(Some(dir.path().to_path_buf()));
        next.start();
        assert!(!next.info().expect("info").open);
        assert!(next.info().expect("info").notice.is_none());
    }

    #[test]
    fn save_as_switches_to_the_copy_and_leaves_the_original() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let copy = dir.path().join("Copy.db");
        state.save_as(&text(&copy)).expect("save as");
        assert_eq!(state.info().expect("info").path, text(&copy));
        add_account(&state, "Only in the copy");
        assert_eq!(state.recent()[0].path, text(&copy));
        state
            .open_file(&text(&dir.path().join("Own.db")))
            .expect("open original");
        assert_eq!(account_names(&state), vec!["Own account"]);
        // An existing file is refused and nothing changes.
        assert!(state.save_as(&text(&copy)).is_err());
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn backups_are_named_after_the_database_and_refuse_only_the_open_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let own = dir.path().join("Own.db");
        let other = dir.path().join("Other.db");
        drop(newt_core::Db::open(&other).expect("other"));
        // Only the open file (and its side files) are refused as a target.
        assert!(
            state
                .with(|db| screens::back_up_now(db, &text(&own)))
                .is_err()
        );
        assert!(
            state
                .with(|db| screens::back_up_now(db, &format!("{}-wal", text(&own))))
                .is_err()
        );
        let before = std::fs::read(&other).expect("read");
        assert!(
            state
                .with(|db| screens::export_json(db, &text(&dir.path().join("fine.json"))))
                .is_ok()
        );
        assert_eq!(std::fs::read(&other).expect("read"), before);
        // The daily backup runs for whichever database is open.
        state.run_daily_backup();
        let names: Vec<String> = std::fs::read_dir(dir.path().join("backups"))
            .expect("backups")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("Own-"), "{names:?}");
        assert!(names[0].contains("-daily-"), "{names:?}");
    }

    #[test]
    fn opening_another_file_leaves_the_first_unchanged_and_the_last_is_remembered() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let own = dir.path().join("Own.db");
        let other = dir.path().join("Other.db");
        let other_text = text(&other);

        state.new_file(&other_text).expect("new");
        assert!(account_names(&state).is_empty());
        // Own.db is closed now (its connection is dropped), so its bytes are
        // settled: writing in the other file must not change them.
        let before = std::fs::read(&own).expect("read own");
        add_account(&state, "In other");
        assert!(std::fs::read(&own).expect("read own") == before);
        // Making a file never replaces one that is there.
        assert!(state.new_file(&other_text).is_err());
        assert_eq!(account_names(&state), vec!["In other"]);

        // A restart opens the newest recent file.
        let next = Database::new(Some(dir.path().to_path_buf()));
        next.start();
        assert_eq!(account_names(&next), vec!["In other"]);
        drop(next);
        state.open_file(&text(&own)).expect("open own");
        assert_eq!(account_names(&state), vec!["Own account"]);
        let names: Vec<String> = state.recent().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Own", "Other"]);
    }

    #[test]
    fn a_file_that_is_not_a_database_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let notes = dir.path().join("notes.db");
        std::fs::write(&notes, "hello").expect("write");
        assert!(state.open_file(&text(&notes)).is_err());
        assert!(state.open_file("/no/such/file.db").is_err());
        assert_eq!(std::fs::read(&notes).expect("read"), b"hello");
        assert_eq!(account_names(&state), vec!["Own account"]);
    }

    #[test]
    fn a_remembered_file_that_is_gone_starts_closed_with_a_notice() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = own_state(dir.path());
        let own = dir.path().join("Own.db");
        drop(state);
        std::fs::remove_file(&own).expect("remove");
        let _ = std::fs::remove_file(dir.path().join("Own.db-wal"));
        let _ = std::fs::remove_file(dir.path().join("Own.db-shm"));
        let next = Database::new(Some(dir.path().to_path_buf()));
        next.start();
        let info = next.info().expect("info");
        assert!(!info.open);
        assert!(info.notice.is_some());
        // The entry stays, greyed, so it can be removed.
        assert!(!next.recent()[0].exists);
        next.remove_recent(&next.recent()[0].path).expect("remove");
        assert!(next.recent().is_empty());
    }

    #[test]
    fn an_earlier_install_opens_as_before() {
        let dir = tempfile::tempdir().expect("temp dir");
        {
            let mut db = newt_core::Db::open(&dir.path().join("newt.db")).expect("old file");
            let account = newt_core::model::Account::new(
                "Old account",
                db.account_types().expect("types")[0].id,
                newt_core::Currency::CAD,
            );
            db.write(|w| w.create_account(&account)).expect("account");
        }
        let state = Database::new(Some(dir.path().to_path_buf()));
        state.start();
        assert_eq!(shown_name(&state), "newt");
        assert_eq!(account_names(&state), vec!["Old account"]);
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
