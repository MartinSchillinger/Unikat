//! Saves a list of files as a table, where the user wants it.
//!
//! It is a CSV file. The names in it come from elsewhere, so none may become a
//! formula in a spreadsheet.

use std::fmt::Write;

use gpui_kit::{App, AppContext, SharedString};
use unikat_core::file;

use crate::i18n::{I18n, t_args};
use crate::toast;

/// Asks where to save the lines, and saves them. The first one has the names
/// of the columns.
pub fn save(name: SharedString, lines: Vec<Vec<String>>, cx: &mut App) {
    // A spreadsheet expects what is usual where it is used.
    let separator = if cx.global::<I18n>().language() == "de" { ';' } else { ',' };
    let text = table(&lines, separator);
    let folder = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default();
    let chosen = cx.prompt_for_new_path(&folder, Some(&format!("{name}.csv")));
    cx.spawn(async move |cx| {
        let Some(path) = toast::chosen(chosen, cx).await else { return };
        let written = cx.background_spawn(async move { file::replace(&path, text.as_bytes()) }).await;
        if let Err(error) = written {
            cx.update(|cx| toast::error(t_args(cx, "log-save-failed", &[("details", &error.to_string())]), cx));
        }
    })
    .detach();
}

fn table(lines: &[Vec<String>], separator: char) -> String {
    // Excel only takes it for UTF-8 with this mark.
    let mut text = String::from("\u{feff}");
    for line in lines {
        for (i, cell) in line.iter().enumerate() {
            if i > 0 {
                text.push(separator);
            }
            let formula = cell.starts_with(['=', '+', '-', '@', '\t', '\r']);
            let guard = if formula { "'" } else { "" };
            write!(text, "\"{guard}{}\"", cell.replace('"', "\"\"")).expect("a string takes everything");
        }
        text.push_str("\r\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_within_their_cell_and_are_no_formulas() {
        let line = |cells: &[&str]| cells.iter().map(|cell| (*cell).to_owned()).collect::<Vec<_>>();
        let text = table(&[line(&["Datei", "Größe"]), line(&["a;\"b\"\n.jpg", "=1+1"])], ';');
        assert_eq!(text, "\u{feff}\"Datei\";\"Größe\"\r\n\"a;\"\"b\"\"\n.jpg\";\"'=1+1\"\r\n");
    }
}
