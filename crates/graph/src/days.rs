//! A day as a number and back, for the times on a record (`stamps`): the proleptic Gregorian calendar, by Howard
//! Hinnant's `days_from_civil` and `civil_from_days`.

/// The days from 1970-01-01 to this one.
fn number_of(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let year_of_era = y.rem_euclid(400);
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The day `YYYY-MM-DD` as its number; `None` for any other text. A day its month does not have is read on into the
/// next month: who must know writes the number back ([`text_of`]) and compares.
pub(crate) fn read(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> {
        let digits = text.get(from..to)?;
        let all = digits.bytes().all(|b| b.is_ascii_digit());
        all.then(|| digits.parse().ok()).flatten()
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then(|| number_of(year, month, day))
}

/// The day of this number, as `YYYY-MM-DD`.
pub(crate) fn text_of(number: i64) -> String {
    let z = number + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = (month_from_march + 2) % 12 + 1;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_day_of_five_centuries_reads_back() {
        let (first, last) = (read("1600-01-01").unwrap(), read("2100-12-31").unwrap());
        assert_eq!(read("1970-01-01"), Some(0));
        assert_eq!(text_of(0), "1970-01-01");
        assert_eq!(last - first + 1, 501 * 365 + 122);
        for day in first..=last {
            assert_eq!(read(&text_of(day)), Some(day));
        }
    }

    #[test]
    fn other_text_is_no_day_and_a_day_too_many_reads_on() {
        for text in [
            "",
            "2026-1-01",
            "2026-13-01",
            "2026-01-32",
            "+026-01-01",
            "2026/01/01",
            "2026-01-01T",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(text_of(read("2026-02-30").unwrap()), "2026-03-02");
    }
}
