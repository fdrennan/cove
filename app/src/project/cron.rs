//! When a schedule runs, both sides: the five cron fields (minute, hour, day
//! of month, month, day of week) as sets, and the words a person reads for
//! them. What moment that is, in a time zone, is host/schedule.rs.

/// The minutes, hours, days and months a cron line names, a bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cron {
    pub minutes: u64,
    pub hours: u32,
    pub days: u32,
    pub months: u16,
    /// Sunday is 0.
    pub weekdays: u8,
    /// Day of month and day of week both named: a day of either kind runs,
    /// as cron has always read it.
    either: bool,
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

fn field(text: &str, lo: u32, hi: u32, what: &str) -> Result<u64, String> {
    let bad = || format!("{what}: {text:?} is not {lo}-{hi}, a list (1,15), a range (1-5) or a step (*/10)");
    let num = |s: &str| s.parse::<u32>().ok().filter(|n| (lo..=hi).contains(n)).ok_or_else(bad);
    let mut set = 0u64;
    for part in text.split(',') {
        let (span, step) = part.split_once('/').map_or((part, None), |(a, b)| (a, Some(b)));
        let step = match step {
            None => 1,
            Some(s) => s.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(bad)?,
        };
        let (a, b) = match span.split_once('-') {
            _ if span == "*" => (lo, hi),
            Some((a, b)) => (num(a)?, num(b)?),
            // "5/15" runs from 5 to the end.
            None if part.contains('/') => (num(span)?, hi),
            None => (num(span)?, num(span)?),
        };
        if a > b {
            return Err(bad());
        }
        for n in (a..=b).step_by(step) {
            set |= 1 << n;
        }
    }
    Ok(set)
}

pub fn parse(line: &str) -> Result<Cron, String> {
    let f: Vec<&str> = line.split_whitespace().collect();
    let [mi, h, d, mo, w] = f.as_slice() else {
        return Err("a schedule is five fields: minute, hour, day of month, month, day of week".into());
    };
    let w7 = field(w, 0, 7, "day of week")?;
    let c = Cron {
        minutes: field(mi, 0, 59, "minute")?,
        hours: field(h, 0, 23, "hour")? as u32,
        days: field(d, 1, 31, "day of month")? as u32,
        months: field(mo, 1, 12, "month")? as u16,
        // 7 is Sunday too.
        weekdays: ((w7 & 0x7f) | (w7 >> 7)) as u8,
        either: !d.starts_with('*') && !w.starts_with('*'),
    };
    // 30 February: said now, not found out by never running.
    let longest = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let some = c.either || (1..=12u32).any(|m| c.months >> m & 1 == 1 && (1..=longest[m as usize - 1]).any(|d| c.days >> d & 1 == 1));
    if some { Ok(c) } else { Err("no month has that day".into()) }
}

impl Cron {
    /// Whether a day runs: `month` 1-12, `day` 1-31, `weekday` 0-6 from Sunday.
    pub fn on_day(&self, month: u32, day: u32, weekday: u32) -> bool {
        let (d, w) = (self.days >> day & 1 == 1, self.weekdays >> weekday & 1 == 1);
        self.months >> month & 1 == 1 && if self.either { d || w } else { d && w }
    }

    /// The times of a day that runs, in order.
    pub fn times(&self) -> impl Iterator<Item = (i8, i8)> + '_ {
        (0..24i8).filter(|h| self.hours >> h & 1 == 1).flat_map(move |h| (0..60i8).filter(|m| self.minutes >> m & 1 == 1).map(move |m| (h, m)))
    }
}

/// The choices the form offers; what it cannot say stays a cron line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Every {
    Hour,
    Day,
    Weekday,
    Week,
    Month,
    Custom,
}

impl Every {
    pub const ALL: [Every; 6] = [Every::Hour, Every::Day, Every::Weekday, Every::Week, Every::Month, Every::Custom];
    pub fn word(self) -> &'static str {
        match self {
            Every::Hour => "hour",
            Every::Day => "day",
            Every::Weekday => "weekday",
            Every::Week => "week",
            Every::Month => "month",
            Every::Custom => "cron line",
        }
    }
}

/// The form's fields. `day`: of the week (0-6) or of the month (1-31).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub every: Every,
    pub hour: u32,
    pub minute: u32,
    pub weekday: u32,
    pub day: u32,
}

impl Default for Pick {
    fn default() -> Self {
        Pick { every: Every::Weekday, hour: 7, minute: 0, weekday: 1, day: 1 }
    }
}

impl Pick {
    /// The cron line; None for Custom, which is typed.
    pub fn line(&self) -> Option<String> {
        let (h, m) = (self.hour, self.minute);
        Some(match self.every {
            Every::Hour => format!("{m} * * * *"),
            Every::Day => format!("{m} {h} * * *"),
            Every::Weekday => format!("{m} {h} * * 1-5"),
            Every::Week => format!("{m} {h} * * {}", self.weekday),
            Every::Month => format!("{m} {h} {} * *", self.day),
            Every::Custom => return None,
        })
    }

    /// The form for a line, Custom when none of the choices says it.
    pub fn of(line: &str) -> Pick {
        let mut p = Pick::default();
        let f: Vec<&str> = line.split_whitespace().collect();
        let n = |i: usize| f.get(i).and_then(|s| s.parse::<u32>().ok());
        (p.minute, p.hour) = (n(0).unwrap_or(0), n(1).unwrap_or(7));
        (p.day, p.weekday) = (n(2).unwrap_or(1), n(4).unwrap_or(1) % 7);
        let same = |e: Every| Pick { every: e, ..p }.line().is_some_and(|l| l == f.join(" "));
        p.every = Every::ALL.into_iter().find(|e| same(*e)).unwrap_or(Every::Custom);
        p
    }
}

/// A line in words: "every weekday at 07:00"; a line the choices cannot say
/// is shown as it is.
pub fn words(line: &str) -> String {
    let p = Pick::of(line);
    let at = format!("at {:02}:{:02}", p.hour, p.minute);
    match p.every {
        Every::Hour => format!("every hour at :{:02}", p.minute),
        Every::Day => format!("every day {at}"),
        Every::Weekday => format!("every weekday {at}"),
        Every::Week => format!("every {} {at}", DAYS[p.weekday as usize % 7]),
        Every::Month => format!("on day {} of each month {at}", p.day),
        Every::Custom => format!("cron {line}"),
    }
}

pub fn weekday(n: u32) -> &'static str {
    DAYS[n as usize % 7]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_as_cron_reads_them() {
        let c = parse("*/15 8-10,20 * * 1-5").unwrap();
        assert_eq!(c.times().take(5).collect::<Vec<_>>(), [(8, 0), (8, 15), (8, 30), (8, 45), (9, 0)]);
        assert!(c.on_day(3, 9, 1) && !c.on_day(3, 9, 0));
        assert_eq!(parse("0 0 * * 7").unwrap(), parse("0 0 * * 0").unwrap());
        // The 1st, and every Monday.
        let e = parse("0 6 1 * 1").unwrap();
        assert!(e.on_day(5, 1, 4) && e.on_day(5, 12, 1) && !e.on_day(5, 13, 2));
        for bad in ["", "0 7 * *", "60 7 * * *", "0 7 30 2 *", "0 7-5 * * *", "*/0 * * * *", "0 7 * * mon", "-1 7 * * *", "0 7 0 * *"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_form_and_the_line_say_the_same() {
        for (line, said) in [
            ("5 * * * *", "every hour at :05"),
            ("0 7 * * *", "every day at 07:00"),
            ("30 6 * * 1-5", "every weekday at 06:30"),
            ("0 7 * * 0", "every Sunday at 07:00"),
            ("0 7 31 * *", "on day 31 of each month at 07:00"),
            ("*/10 7 * * *", "cron */10 7 * * *"),
        ] {
            assert_eq!(words(line), said);
            if let Some(l) = Pick::of(line).line() {
                assert_eq!(l, line);
            }
        }
    }
}
