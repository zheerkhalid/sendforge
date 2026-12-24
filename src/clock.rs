//! Local date and time from Windows.

use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

pub fn now() -> Stamp {
    // SAFETY: no arguments, returns a value.
    let t = unsafe { GetLocalTime() };
    Stamp {
        year: t.wYear,
        month: t.wMonth,
        day: t.wDay,
        hour: t.wHour,
        minute: t.wMinute,
        second: t.wSecond,
    }
}

impl Stamp {
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
    pub fn compact(&self) -> String {
        format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
    /// Minutes on one long line, good enough to tell how old a print job is.
    pub fn minutes(&self) -> i64 {
        let (y, m, d) = (self.year as i64, self.month as i64, self.day as i64);
        let y2 = if m <= 2 { y - 1 } else { y };
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let days = y2 * 365 + y2.div_euclid(4) - y2.div_euclid(100) + y2.div_euclid(400) + doy;
        days * 1440 + self.hour as i64 * 60 + self.minute as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_cross_months_and_leap_days() {
        let s = |year, month, day, hour| Stamp {
            year,
            month,
            day,
            hour,
            ..Default::default()
        };
        assert_eq!(s(2028, 3, 1, 0).minutes() - s(2028, 2, 28, 0).minutes(), 2 * 1440);
        assert_eq!(s(2027, 1, 1, 1).minutes() - s(2026, 12, 31, 23).minutes(), 120);
    }
}
