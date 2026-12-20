//! The NeWT desktop app: a thin Tauri shell around `newt-core`.
//!
//! Each Tauri command here only calls the core and returns its result. No
//! rules live in this crate (see AGENTS.md).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use newt_core::Db;
use newt_core::fx::BankOfCanada;
use newt_core::screens::{
    self, AccountChart, AccountDetail, AccountInput, AccountsOverview, DashboardScreen, EntryForm,
    EntryInput, FormChoices, GroupInput, GroupRow, Grouping, RateBox, RateView, RowCheck, RowInput,
    RowSaved, RowUndo, RowUndone, ScreenError, ScreenResult, SnapshotCheck, SnapshotRecorded,
    UpdateAllScreen,
};
use specta_typescript::Typescript;
use tauri::{Manager, State};
use tauri_specta::{Builder, collect_commands};

/// The open database, or why it couldn't be opened. Commands run one at a
/// time, because the mutex lets only one use the database at once.
struct Database(Mutex<Result<Db, String>>);

impl Database {
    /// Runs `f` on the database, or returns the error it couldn't be opened with.
    fn with<T>(&self, f: impl FnOnce(&mut Db) -> ScreenResult<T>) -> ScreenResult<T> {
        let mut guard = self.0.lock().map_err(|_| {
            ScreenError::general("the database is unavailable after an error: restart NeWT")
        })?;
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
    display_currency: String,
) -> Result<SnapshotCheck, ScreenError> {
    db.with(|db| screens::snapshot_check(db, &date, screens::today(), &display_currency))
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
            update_all_screen,
            check_update_row,
            save_update_row,
            save_unchanged_row,
            undo_update_row,
            rate_view,
            fetch_update_rate,
            dashboard_screen,
            account_chart,
            dashboard_currency,
            set_dashboard_currency,
            snapshot_check,
            record_snapshot,
            undo_snapshot,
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
        .setup(|app| {
            // newt.db lives in the OS app-data folder for NeWT's identifier:
            // the same file the CLI uses by default (spec 007).
            let db = match app.path().app_data_dir() {
                Ok(dir) => open_database(&dir),
                Err(error) => Err(format!(
                    "can't find this computer's app-data folder: {error}"
                )),
            };
            app.manage(Database(Mutex::new(db)));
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

    #[test]
    fn commands_use_the_opened_database() {
        let dir = std::env::temp_dir().join(format!("newt-app-test-{}", std::process::id()));
        let db = Database(Mutex::new(open_database(&dir.join("data"))));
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
        let db = Database(Mutex::new(Err("can't open newt.db: too new".to_string())));
        let error = db.with(|db| screens::form_choices(db)).unwrap_err();
        assert_eq!(error.message, "can't open newt.db: too new");
        assert_eq!(error.field, None);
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
