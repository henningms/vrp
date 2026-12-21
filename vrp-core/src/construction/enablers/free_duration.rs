//! Provides the way to charge a vehicle's time costs only above a free duration.
//!
//! A vehicle with a free duration pays its time costs for the part of the tour duration above it, e.g. for a
//! contract which pays a fixed amount for a minimum number of hours and an hourly rate beyond them. The tour
//! duration is the time between the departure from the start of the tour and its end, waiting and service
//! included. The driver's costs, the distance and the other vehicle costs do not depend on it.

#[cfg(test)]
#[path = "../../../tests/unit/construction/enablers/free_duration_test.rs"]
mod free_duration_test;

use crate::models::common::Duration;
use crate::models::problem::{Vehicle, VehicleFreeDurationDimension};

/// Returns the part of the tour duration for which the vehicle's time costs are charged: all of it for a vehicle
/// without a free duration.
pub fn get_paid_duration(vehicle: &Vehicle, duration: Duration) -> Duration {
    match vehicle.dimens.get_vehicle_free_duration() {
        Some(&free_duration) => get_duration_above(duration, free_duration),
        None => duration,
    }
}

/// Estimates how the paid duration changes when the tour duration changes by the given value.
pub(crate) fn estimate_paid_duration_change(
    free_duration: Duration,
    tour_duration: Duration,
    change: Duration,
) -> Duration {
    get_duration_above(tour_duration + change, free_duration) - get_duration_above(tour_duration, free_duration)
}

fn get_duration_above(duration: Duration, free_duration: Duration) -> Duration {
    (duration - free_duration).max(0.)
}
