//! How files, places and numbers are shown.

use gpui_kit::{App, SharedString};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use unikat_core::place::Place;
use unikat_core::storage::Reason;

use crate::accounts;
use crate::i18n::{I18n, t, t_args};

/// How a language writes dates and numbers.
pub(crate) struct Style {
    date: &'static str,
    decimal: char,
    pub(crate) group: char,
}

impl Style {
    pub(crate) fn of(language: &str) -> Self {
        match language {
            "de" => Self { date: "%d.%m.%Y", decimal: ',', group: '.' },
            _ => Self { date: "%Y-%m-%d", decimal: '.', group: ',' },
        }
    }
}

fn style(cx: &App) -> Style {
    Style::of(cx.global::<I18n>().language())
}

/// Puts `separator` between the thousands: "41.298" in German.
pub(crate) fn grouped(number: u64, separator: char) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(separator);
        }
        text.push(digit);
    }
    text
}

/// A number of files: "41.298" in German. In a translation, `count` is
/// written like this by itself.
pub fn number(number: usize, cx: &App) -> SharedString {
    grouped(number as u64, style(cx).group).into()
}

fn size_in(bytes: u64, style: &Style) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    #[allow(clippy::cast_precision_loss, reason = "one digit is shown")]
    let mut value = bytes as f64 / 1000.;
    let mut unit = 0;
    // What rounds to 1000 is shown in the next unit.
    while value >= 999.95 && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    let (whole, tenth) =
        format!("{value:.1}").split_once('.').map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or_default();
    let whole = whole.parse().map_or(whole, |whole| grouped(whole, style.group));
    format!("{whole}{}{tenth} {}", style.decimal, UNITS[unit])
}

/// A size such as "4,2 MB", in powers of 1000 like the rules and OneDrive.
pub fn size(bytes: u64, cx: &App) -> SharedString {
    size_in(bytes, &style(cx)).into()
}

/// A day as the language writes it, where the user is.
pub fn date(at: Timestamp, cx: &App) -> SharedString {
    at.to_zoned_datetime(TimeZone::system()).strftime(style(cx).date).to_string().into()
}

/// The same with the time.
pub fn date_time(at: Timestamp, cx: &App) -> SharedString {
    let format = format!("{} %H:%M", style(cx).date);
    at.to_zoned_datetime(TimeZone::system()).strftime(&format).to_string().into()
}

/// What a place is called: its folder, and in OneDrive the account as well.
pub fn place(place: &Place, cx: &App) -> SharedString {
    match place {
        Place::Local { folder } => folder.display().to_string().into(),
        Place::OneDrive { folder, .. } if folder.is_empty() => short_place(place, cx),
        Place::OneDrive { folder, .. } => format!("{}: {folder}", short_place(place, cx)).into(),
    }
}

/// The same for where there is little space: the name of the folder, or the
/// account.
pub fn short_place(place: &Place, cx: &App) -> SharedString {
    match place {
        Place::Local { folder } => match folder.file_name() {
            Some(name) => name.to_string_lossy().into_owned().into(),
            None => folder.display().to_string().into(),
        },
        Place::OneDrive { account, .. } => {
            let accounts = accounts::list(cx);
            let Some(account) = accounts.iter().find(|known| known.id == *account) else { return "OneDrive".into() };
            // The address tells two of the same kind apart.
            match accounts.iter().filter(|other| other.kind == account.kind).count() {
                1 => accounts::name(account, cx),
                _ => format!("{} · {}", accounts::name(account, cx), account.email).into(),
            }
        }
    }
}

/// Why a file or folder was not compared.
pub fn reason(reason: &Reason, cx: &App) -> SharedString {
    let key = match reason {
        Reason::Placeholder => "reason-placeholder",
        Reason::NoChecksum => "reason-no-checksum",
        Reason::Name => "reason-name",
        Reason::Shared => "reason-shared",
        Reason::Changed => "reason-changed",
        Reason::Link => "reason-link",
        Reason::Excluded => "reason-excluded",
        Reason::PhotoLibrary => "reason-photo-library",
        Reason::Unreadable(details) => return t_args(cx, "reason-unreadable", &[("details", details)]),
    };
    t(cx, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_sizes_follow_the_language() {
        let (de, en) = (Style::of("de"), Style::of("en"));
        assert_eq!(grouped(0, '.'), "0");
        assert_eq!(grouped(999, '.'), "999");
        assert_eq!(grouped(41_298, '.'), "41.298");
        assert_eq!(grouped(1_234_567, ','), "1,234,567");
        for (bytes, german, english) in [
            (512, "512 B", "512 B"),
            (1_000, "1,0 KB", "1.0 KB"),
            (4_840_000, "4,8 MB", "4.8 MB"),
            (999_999, "1,0 MB", "1.0 MB"),
            (171_400_000_000, "171,4 GB", "171.4 GB"),
            (u64::MAX, "18.446,7 PB", "18,446.7 PB"),
        ] {
            assert_eq!((size_in(bytes, &de), size_in(bytes, &en)), (german.to_owned(), english.to_owned()));
        }
    }
}
