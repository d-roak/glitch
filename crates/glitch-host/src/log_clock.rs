use std::fmt;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Stamp(Duration);

impl Stamp {
    pub fn from_duration(value: Duration) -> Self {
        Self(value)
    }

    pub fn seconds(value: u64) -> Self {
        Self(Duration::from_secs(value))
    }

    pub fn parse(value: &str) -> Option<Self> {
        let (seconds, fraction) = value.split_once('.').unwrap_or((value, ""));
        if seconds.is_empty()
            || !seconds.bytes().all(|byte| byte.is_ascii_digit())
            || fraction.len() > 9
            || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        let nanos = if fraction.is_empty() {
            0
        } else {
            fraction.parse::<u32>().ok()? * 10u32.pow(u32::try_from(9 - fraction.len()).ok()?)
        };
        Some(Self(Duration::new(seconds.parse().ok()?, nanos)))
    }

    pub fn docker(value: &str) -> Option<Self> {
        let (date, time) = value.strip_suffix('Z')?.split_once('T')?;
        let (year, rest) = date.split_once('-')?;
        let (month, day) = rest.split_once('-')?;
        let (hour, rest) = time.split_once(':')?;
        let (minute, second) = rest.split_once(':')?;
        if year.len() != 4
            || [month, day, hour, minute]
                .iter()
                .any(|field| field.len() != 2)
            || second.split('.').next()?.len() != 2
        {
            return None;
        }
        let year = year.parse::<u64>().ok()?;
        let month = month.parse::<u64>().ok()?;
        let day = day.parse::<u64>().ok()?;
        let hour = hour.parse::<u64>().ok()?;
        let minute = minute.parse::<u64>().ok()?;
        let second = Self::parse(second)?.0;
        if year < 1970 || hour > 23 || minute > 59 || second.as_secs() > 59 {
            return None;
        }
        let days = |year| {
            [
                31,
                if leap(year) { 29 } else { 28 },
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31u64,
            ]
        };
        let months = days(year);
        if day == 0 || day > *months.get(usize::try_from(month.checked_sub(1)?).ok()?)? {
            return None;
        }
        let previous_leaps = |year: u64| year / 4 - year / 100 + year / 400;
        let elapsed_days = (year - 1970) * 365 + previous_leaps(year - 1) - previous_leaps(1969)
            + months
                .iter()
                .take(usize::try_from(month - 1).ok()?)
                .sum::<u64>()
            + day
            - 1;
        Some(Self(Duration::new(
            elapsed_days * 86_400 + hour * 3600 + minute * 60 + second.as_secs(),
            second.subsec_nanos(),
        )))
    }

    pub fn preceding(self, seconds: u64) -> Self {
        Self(self.0.saturating_sub(Duration::from_secs(seconds)))
    }

    pub fn as_seconds(self) -> u64 {
        self.0.as_secs()
    }
}

fn leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

impl fmt::Display for Stamp {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}.{:09}", self.0.as_secs(), self.0.subsec_nanos())
    }
}

/// Docker includes records at `since`. Track how many records at the
/// boundary were consumed, including redacted or search-filtered records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cursor {
    pub stamp: Stamp,
    pub consumed: usize,
    pub context: Option<Stamp>,
}

impl Cursor {
    pub fn at(stamp: Stamp) -> Self {
        Self {
            stamp,
            consumed: 0,
            context: None,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split('~');
        let stamp = Stamp::parse(fields.next()?)?;
        let consumed = fields.next().unwrap_or("0").parse().ok()?;
        let context = match fields.next() {
            Some(value) => Some(Stamp::parse(value)?),
            None => None,
        };
        (fields.next().is_none()
            && consumed <= 50_000
            && context.is_none_or(|context| context <= stamp))
        .then_some(Self {
            stamp,
            consumed,
            context,
        })
    }

    pub fn advance(&mut self, stamp: Stamp) {
        if stamp != self.stamp {
            *self = Self::at(stamp);
        }
        self.consumed += 1;
    }
}

impl fmt::Display for Cursor {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}~{}", self.stamp, self.consumed)?;
        if let Some(context) = self.context {
            write!(out, "~{context}")?;
        }
        Ok(())
    }
}
