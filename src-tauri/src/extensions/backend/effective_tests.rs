use super::*;

const GIB: u64 = 1024 * MIB;

fn res(wall_clock_ms: Option<u64>, memory_mib: Option<u64>) -> BackendResources {
    BackendResources {
        wall_clock_ms,
        memory_mib,
        fuel: None,
    }
}

const NONE: BackendResources = BackendResources {
    wall_clock_ms: None,
    memory_mib: None,
    fuel: None,
};

#[test]
fn the_ceiling_is_an_eighth_of_the_memory_between_the_default_and_4_gib() {
    for (total, ceiling) in [
        (0, 64 * MIB),
        (256 * MIB, 64 * MIB),
        (2 * GIB, 256 * MIB),
        (8 * GIB, GIB),
        (32 * GIB, 4 * GIB),
        (128 * GIB, 4 * GIB),
    ] {
        assert_eq!(memory_ceiling(total), ceiling, "total {total}");
    }
}

#[test]
fn the_own_value_wins_over_the_request_and_the_request_over_the_default() {
    let confirmed = res(Some(120_000), Some(128));
    let bounds = resolve_bounds(res(Some(5_000), None), confirmed, 8 * GIB);
    assert_eq!(bounds.wall_clock, Duration::from_secs(5));
    assert_eq!(bounds.memory_bytes as u64, 128 * MIB);

    let bounds = resolve_bounds(res(None, Some(32)), confirmed, 8 * GIB);
    assert_eq!(bounds.wall_clock, Duration::from_secs(120));
    assert_eq!(bounds.memory_bytes as u64, 32 * MIB);

    assert_eq!(resolve_bounds(NONE, NONE, 8 * GIB), RunBounds::DEFAULT);
    assert_eq!(RunBounds::DEFAULT.wall_clock, Duration::from_secs(60));
}

#[test]
fn a_request_below_the_default_is_kept_and_memory_above_the_ceiling_is_capped() {
    let bounds = resolve_bounds(NONE, res(Some(2_000), Some(8)), 8 * GIB);
    assert_eq!(bounds.wall_clock, Duration::from_secs(2));
    assert_eq!(bounds.memory_bytes as u64, 8 * MIB);

    for (own, confirmed) in [(Some(4_096), None), (None, Some(4_096))] {
        let bounds = resolve_bounds(res(None, own), res(None, confirmed), 2 * GIB);
        assert_eq!(bounds.memory_bytes as u64, 256 * MIB);
    }
    let huge = resolve_bounds(NONE, res(None, Some(u64::MAX)), 2 * GIB);
    assert_eq!(huge.memory_bytes as u64, 256 * MIB);
}

#[test]
fn a_value_out_of_range_counts_as_not_set() {
    for wall in [0, 999, 3_600_001] {
        let bounds = resolve_bounds(res(Some(wall), None), res(Some(wall), None), 8 * GIB);
        assert_eq!(bounds.wall_clock, RunBounds::DEFAULT.wall_clock, "{wall}");
    }
    let bounds = resolve_bounds(res(None, Some(15)), NONE, 8 * GIB);
    assert_eq!(bounds.memory_bytes, RunBounds::DEFAULT.memory_bytes);
    let bounds = resolve_bounds(NONE, res(None, Some(0)), 8 * GIB);
    assert_eq!(bounds.memory_bytes, RunBounds::DEFAULT.memory_bytes);
}

#[test]
fn an_own_value_out_of_range_gives_the_default_and_not_the_request() {
    let confirmed = res(Some(3_600_000), Some(128));
    let bounds = resolve_bounds(res(Some(999), Some(15)), confirmed, 8 * GIB);
    assert_eq!(bounds, RunBounds::DEFAULT);
}

#[test]
fn the_fuel_follows_the_run_time() {
    for (ms, fuel) in [
        (1_000, FUEL_PER_SECOND),
        (3_600_000, 3_600 * FUEL_PER_SECOND),
    ] {
        let bounds = resolve_bounds(res(Some(ms), None), NONE, 8 * GIB);
        assert_eq!(bounds.fuel, fuel);
    }
    assert_eq!(RunBounds::DEFAULT.fuel, 60 * FUEL_PER_SECOND);
}
