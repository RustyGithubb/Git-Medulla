//! Jours du calendrier, comptés depuis le 1ᵉʳ janvier 1970, et leur écriture `AAAA-MM-JJ`.

use std::time::{SystemTime, UNIX_EPOCH};

/// Jour d'aujourd'hui, en temps universel.
pub fn today() -> i64 {
    of(SystemTime::now())
}

pub(crate) fn of(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as i64)
}

/// Année, mois et jour.
pub fn civil(day: i64) -> (i64, i64, i64) {
    // Années comptées à partir de mars, par cycles de 400 ans.
    let days = day + 719_468;
    let (era, rest) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (rest - rest / 1460 + rest / 36_524 - rest / 146_096) / 365;
    let day_of_year = rest - (365 * year + year / 4 - year / 100);
    let m = (5 * day_of_year + 2) / 153;
    let d = day_of_year - (153 * m + 2) / 5 + 1;
    if m < 10 { (year + era * 400, m + 3, d) } else { (year + era * 400 + 1, m - 9, d) }
}

/// Jour d'une date, sans vérifier qu'elle existe.
pub fn number(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let (era, rest) = (y.div_euclid(400), y.rem_euclid(400));
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + rest * 365 + rest / 4 - rest / 100 + day_of_year - 719_468
}

pub fn text(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Jour écrit `AAAA-MM-JJ`. `None` : pas une date.
pub fn parse(date: &str) -> Option<i64> {
    if date.len() != 10 || !date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }) {
        return None;
    }
    let day = number(date[..4].parse().ok()?, date[5..7].parse().ok()?, date[8..].parse().ok()?);
    (text(day) == date).then_some(day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour() {
        for (day, date) in [(0, "1970-01-01"), (11_016, "2000-02-29"), (20_812, "2026-12-25"), (-1, "1969-12-31")] {
            assert_eq!((text(day).as_str(), parse(date)), (date, Some(day)));
        }
        assert!((-800_000..800_000).step_by(37).all(|d| parse(&text(d)).is_none_or(|p| p == d)));
        for bad in ["", "2026-02-30", "2026-13-01", "2026-00-10", "26-12-25", "2026/12/25", "demain", "2026-1é-1"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
