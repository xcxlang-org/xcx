use super::*;

#[test]
fn rolling_windows_expire_independently_and_rejected_reservations_are_free() {
    let start = Instant::now();
    let limits = Limits::new(3).unwrap();
    let mut history = History::new(limits).unwrap();

    assert_eq!(history.reserve(start, 7, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(start, 7, 1, limits.daily), Err(QuotaError::Hourly));
    assert_eq!(history.reserve(start, 8, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(start + HOUR - Duration::from_secs(1), 7, 1, limits.daily), Err(QuotaError::Hourly));
    assert_eq!(history.reserve(start + HOUR, 7, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(start + HOUR, 8, 1, limits.daily), Err(QuotaError::Daily));
    assert_eq!(history.reserve(start + DAY - Duration::from_secs(1), 8, 1, limits.daily), Err(QuotaError::Daily));
    assert_eq!(history.reserve(start + DAY, 8, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(start + DAY, 9, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(start + DAY, 7, 1, limits.daily), Err(QuotaError::Daily));
    assert_eq!(history.reserve(start + DAY + HOUR, 7, 1, limits.daily), Ok(()));
}

#[test]
fn expiring_a_counter_preserves_colliding_declarations_across_wraparound() {
    let start = Instant::now();
    let limits = Limits::new(4).unwrap();
    let mut history = History::new(limits).unwrap();
    let first = 7;
    let second = first + limits.slots as u32;
    let third = second + limits.slots as u32;
    let later = start + Duration::from_secs(1);

    assert_eq!(history.hourly.home(first), limits.slots - 1);
    assert_eq!(history.reserve(start, first, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(later, second, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(later, third, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(start + HOUR, second, 1, limits.daily), Err(QuotaError::Hourly));
    assert_eq!(history.reserve(start + HOUR, third, 1, limits.daily), Err(QuotaError::Hourly));
    assert_eq!(history.reserve(start + HOUR, first, 1, limits.daily), Ok(()));
    assert_eq!(history.reserve(later + HOUR, second, 1, limits.daily), Err(QuotaError::Daily));
    assert_eq!(history.reserve(later + HOUR, first, 1, limits.daily), Err(QuotaError::Hourly));
}

#[test]
fn racing_callers_share_a_single_logical_reservation() {
    let quota = MailQuota { limits: Limits::new(4), history: Mutex::new(None) };
    let barrier = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        let calls: Vec<_> = (0..8).map(|_| scope.spawn(|| {
            barrier.wait();
            quota.reserve(1, 1)
        })).collect();
        let results: Vec<_> = calls.into_iter().map(|call| call.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|result| **result == Err(QuotaError::Hourly)).count(), 7);
    });
    for declaration in 2..=4 {
        assert_eq!(quota.reserve(declaration, 1), Ok(()));
    }
    assert_eq!(quota.reserve(5, 1), Err(QuotaError::Daily));
}

#[test]
fn quota_settings_respect_the_metadata_budget() {
    assert!(Limits::new(DEFAULT_DAILY_LIMIT).is_ok());
    for limit in [0, usize::MAX, QUOTA_METADATA_LIMIT] {
        assert_eq!(Limits::new(limit).err(), Some(QuotaError::Configuration));
    }
}
