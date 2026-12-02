//! The computer's local date and time, without another dependency.

/// A local date and time.
#[derive(Debug, Clone, Copy)]
pub struct LocalTime {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub millisecond: i64,
}

impl LocalTime {
    /// The value of the DATE system variable: Julian day and fraction of the day.
    pub fn date(&self) -> f64 {
        let seconds = (self.hour * 60 + self.minute) * 60 + self.second;
        lisp_cad::diesel::date_value(self.year, self.month, self.day, seconds * 1000 + self.millisecond)
    }

    /// The value of the CDATE system variable: the digits YYYYMMDD.HHMMSSmsec.
    pub fn cdate(&self) -> f64 {
        let day = (self.year * 100 + self.month) * 100 + self.day;
        let time = ((self.hour * 100 + self.minute) * 100 + self.second) * 1000 + self.millisecond;
        day as f64 + time as f64 / 1e9
    }
}

#[cfg(windows)]
pub fn local_time() -> Option<LocalTime> {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTime);
    }
    let mut st = SystemTime::default();
    // SAFETY: `st` is a valid writable `SYSTEMTIME` struct passed to Win32 `GetLocalTime`.
    unsafe { GetLocalTime(&mut st) };
    Some(LocalTime {
        year: st.year.into(),
        month: st.month.into(),
        day: st.day.into(),
        hour: st.hour.into(),
        minute: st.minute.into(),
        second: st.second.into(),
        millisecond: st.milliseconds.into(),
    })
}

#[cfg(unix)]
pub fn local_time() -> Option<LocalTime> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    let seconds = now.as_secs() as libc::time_t;
    // SAFETY: standard POSIX `localtime_r` on stack-allocated structs.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&seconds, &mut tm).is_null() {
            return None;
        }
        tm
    };
    Some(LocalTime {
        year: i64::from(tm.tm_year) + 1900,
        month: i64::from(tm.tm_mon) + 1,
        day: tm.tm_mday.into(),
        hour: tm.tm_hour.into(),
        minute: tm.tm_min.into(),
        second: tm.tm_sec.into(),
        millisecond: now.subsec_millis().into(),
    })
}

#[cfg(not(any(windows, unix)))]
pub fn local_time() -> Option<LocalTime> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_and_cdate_hold_the_same_time() {
        let time = LocalTime { year: 2026, month: 12, day: 2, hour: 23, minute: 5, second: 9, millisecond: 40 };
        assert_eq!(format!("{:.6}", time.cdate()), "20261202.230509");
        assert_eq!(
            lisp_cad::diesel::format_date(time.date(), "YYYYMODD.HHMMSSMSEC"),
            "20261202.230509040"
        );
        assert!(local_time().is_some());
    }
}
