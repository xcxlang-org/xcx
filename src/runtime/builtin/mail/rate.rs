use std::collections::VecDeque;
use std::time::{Duration, Instant};
use parking_lot::Mutex;
use crate::mail::contract::QUOTA_METADATA_LIMIT;

const DAILY_LIMIT_ENV: &str = "XCX_MAIL_DAILY_LIMIT";
const DEFAULT_DAILY_LIMIT: usize = 100_000;
const HOUR: Duration = Duration::from_secs(3_600);
const DAY: Duration = Duration::from_secs(86_400);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuotaError {
    Configuration,
    Capacity,
    Hourly,
    Daily,
}

impl std::fmt::Display for QuotaError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Configuration => "R608: XCX_MAIL_DAILY_LIMIT must be positive and fit the mail quota budget",
            Self::Capacity => "R603: mail quota storage capacity unavailable",
            Self::Hourly => "R604: hourly mail quota exhausted; adjust the declaration's rate",
            Self::Daily => "R604: daily mail quota exhausted; adjust XCX_MAIL_DAILY_LIMIT and restart the VM",
        })
    }
}

#[derive(Clone, Copy)]
struct Limits {
    daily: usize,
    slots: usize,
}

impl Limits {
    fn new(daily: usize) -> Result<Self, QuotaError> {
        let slots = daily.checked_mul(2).and_then(usize::checked_next_power_of_two)
            .ok_or(QuotaError::Configuration)?;
        let bytes = daily.checked_mul(size_of::<Reservation>())
            .and_then(|history| slots.checked_mul(size_of::<Counter>()).and_then(|index| history.checked_add(index)));
        if daily == 0 || bytes.is_none_or(|bytes| bytes > QUOTA_METADATA_LIMIT) {
            return Err(QuotaError::Configuration);
        }
        Ok(Self { daily, slots })
    }
}

#[derive(Clone, Copy, Default)]
struct Counter {
    declaration: u32,
    sends: u32,
}

struct CounterIndex(Vec<Counter>);

impl CounterIndex {
    fn home(&self, declaration: u32) -> usize {
        declaration.wrapping_mul(0x9e37_79b1) as usize & (self.0.len() - 1)
    }

    fn find(&self, declaration: u32) -> usize {
        let mask = self.0.len() - 1;
        let mut slot = self.home(declaration);
        while self.0[slot].declaration != 0 && self.0[slot].declaration != declaration {
            slot = (slot + 1) & mask;
        }
        slot
    }

    fn expire(&mut self, declaration: u32) {
        let mut empty = self.find(declaration);
        self.0[empty].sends -= 1;
        if self.0[empty].sends != 0 { return; }
        let mask = self.0.len() - 1;
        let mut slot = (empty + 1) & mask;
        while self.0[slot].declaration != 0 {
            let home = self.home(self.0[slot].declaration);
            let distance = slot.wrapping_sub(home) & mask;
            if (empty.wrapping_sub(home) & mask) < distance {
                self.0[empty] = self.0[slot];
                empty = slot;
            }
            slot = (slot + 1) & mask;
        }
        self.0[empty] = Counter::default();
    }
}

#[cfg(test)]
#[path = "../../../../tests/mail_send/quota.rs"]
mod tests;

struct Reservation {
    at: Instant,
    declaration: u32,
}

struct History {
    reservations: VecDeque<Reservation>,
    hourly: CounterIndex,
    hourly_count: usize,
}

impl History {
    fn new(limits: Limits) -> Result<Self, QuotaError> {
        let mut reservations = VecDeque::new();
        reservations.try_reserve_exact(limits.daily).map_err(|_| QuotaError::Capacity)?;
        let mut hourly = Vec::new();
        hourly.try_reserve_exact(limits.slots).map_err(|_| QuotaError::Capacity)?;
        let bytes = reservations.capacity() * size_of::<Reservation>() + hourly.capacity() * size_of::<Counter>();
        if bytes > QUOTA_METADATA_LIMIT { return Err(QuotaError::Capacity); }
        hourly.resize(limits.slots, Counter::default());
        Ok(Self { reservations, hourly: CounterIndex(hourly), hourly_count: 0 })
    }

    fn reserve(&mut self, now: Instant, declaration: u32, rate: u64, daily: usize) -> Result<(), QuotaError> {
        while self.hourly_count != 0 {
            let first = &self.reservations[self.reservations.len() - self.hourly_count];
            if now.duration_since(first.at) < HOUR { break; }
            self.hourly.expire(first.declaration);
            self.hourly_count -= 1;
        }
        while self.reservations.front().is_some_and(|first| now.duration_since(first.at) >= DAY) {
            self.reservations.pop_front();
        }
        let slot = self.hourly.find(declaration);
        if u64::from(self.hourly.0[slot].sends) >= rate { return Err(QuotaError::Hourly); }
        if self.reservations.len() == daily { return Err(QuotaError::Daily); }
        self.hourly.0[slot].declaration = declaration;
        self.hourly.0[slot].sends += 1;
        self.hourly_count += 1;
        self.reservations.push_back(Reservation { at: now, declaration });
        Ok(())
    }
}

pub(crate) struct MailQuota {
    limits: Result<Limits, QuotaError>,
    history: Mutex<Option<History>>,
}

impl MailQuota {
    pub(crate) fn from_env() -> Self {
        let daily = match std::env::var(DAILY_LIMIT_ENV) {
            Ok(value) => value.parse::<usize>().map_err(|_| QuotaError::Configuration),
            Err(std::env::VarError::NotPresent) => Ok(DEFAULT_DAILY_LIMIT),
            Err(std::env::VarError::NotUnicode(_)) => Err(QuotaError::Configuration),
        };
        Self { limits: daily.and_then(Limits::new), history: Mutex::new(None) }
    }

    pub(crate) fn reserve(&self, declaration: u32, rate: u64) -> Result<(), QuotaError> {
        if declaration == 0 || rate == 0 { return Err(QuotaError::Configuration); }
        let limits = self.limits?;
        let mut history = self.history.lock();
        if history.is_none() { *history = Some(History::new(limits)?); }
        history.as_mut().unwrap().reserve(Instant::now(), declaration, rate, limits.daily)
    }
}
