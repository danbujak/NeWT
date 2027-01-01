//! The snapshot PDF (spec 045): where things stand, on phone-shaped pages. It
//! says what the app's screens say, by reading the same [`screens`] functions.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use crate::db::Db;
use crate::error::Error;
use crate::screens::{self, ScreenResult};
use crate::store::Queries;

mod canvas;
mod pages;
mod pages_more;
mod parts;

use canvas::Canvas;

/// The `local_settings` key holding the folder the last PDF was saved in.
const FOLDER_KEY: &str = "snapshot_pdf_folder";

/// The file name offered for the PDF of `today`.
pub fn file_name(today: NaiveDate) -> String {
    format!("NeWT snapshot {today}.pdf")
}

/// What the save window starts with: the file name, in the folder the last PDF
/// went to when that folder is still there.
pub fn suggested_path(db: &Db, today: NaiveDate) -> ScreenResult<String> {
    let folder = db
        .local_setting(FOLDER_KEY)?
        .map(PathBuf::from)
        .filter(|f| f.is_dir());
    let name = file_name(today);
    Ok(match folder {
        Some(folder) => folder.join(name).to_string_lossy().into_owned(),
        None => name,
    })
}

/// The bytes of the PDF as of `today`, in the currency picked in the app.
pub fn render(db: &Db, today: NaiveDate) -> ScreenResult<Vec<u8>> {
    let currency = screens::dashboard_currency(db)?;
    let mut canvas = Canvas::new(format!("NeWT snapshot · {}", today.format("%B %-d, %Y")));
    pages::summary(&mut canvas, db, &currency, today)?;
    pages::projection(&mut canvas, db, today)?;
    pages::changes(&mut canvas, db, &currency, today)?;
    pages::allocation(&mut canvas, db, &currency, today)?;
    pages::milestones(&mut canvas, db, today)?;
    pages_more::snapshots(&mut canvas, db, &currency, today)?;
    pages_more::trends(&mut canvas, db, &currency, today)?;
    pages_more::retirement(&mut canvas, db, today)?;
    pages_more::income(&mut canvas, db, today)?;
    pages_more::accounts(&mut canvas, db, &currency, today)?;
    pages_more::plan(&mut canvas, db, today)?;
    Ok(canvas.finish())
}

/// Writes the PDF at `path`, replacing any file there, and remembers its
/// folder on this computer. Returns the path written.
pub fn export(db: &mut Db, path: &str, today: NaiveDate) -> ScreenResult<String> {
    let bytes = render(db, today)?;
    fs::write(path, bytes).map_err(|source| Error::Io {
        path: path.to_string(),
        source,
    })?;
    if let Some(folder) = Path::new(path).parent().and_then(Path::to_str)
        && !folder.is_empty()
    {
        let folder = folder.to_string();
        db.write(|w| w.set_local_setting(FOLDER_KEY, &folder))?;
    }
    Ok(path.to_string())
}
