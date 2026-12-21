//! Moves waiting time from inside a passenger's ride to before boarding.

use super::{ClusterConfigExtraProperty, ReservedTimesExtraProperty};
use crate::construction::features::{JobOutsideRideLimitDimension, JobRequestedTimesDimension, is_pickup};
use crate::models::common::Timestamp;
use crate::models::problem::{Job, TravelTime};
use crate::models::solution::{Activity, Route};
use crate::models::{Problem, Solution};
use std::ops::ControlFlow::Continue;

/// Moves early pickups towards their requested service starts on a completed plan.
/// Returns the number of pickups shifted. Vehicle assignments, activity order and delivery
/// times stay fixed. Only the selected activity's window is narrowed, never the input job.
///
/// Run this after solving and before writing the plan. Reapply after a new solve, including
/// a warm start, since the solver may schedule the original windows again.
pub fn optimize_boarding(problem: &Problem, solution: &mut Solution) -> usize {
    if problem.extras.get_cluster_config().is_some() {
        return 0;
    }

    let reserved = problem.extras.get_reserved_times();
    let mut changed = 0;
    for route in &mut solution.routes {
        if reserved.as_ref().is_some_and(|times| times.contains_key(&route.actor)) {
            continue;
        }

        // Working backwards lets several consecutive pickups share a later wait.
        // The next activity must still start and finish service at the same times.
        for idx in (1..route.tour.total().saturating_sub(1)).rev() {
            if let Some((pickup, arrival)) = shift_pickup(problem, route, idx) {
                *route.tour.get_mut(idx).unwrap() = pickup;
                route.tour.get_mut(idx + 1).unwrap().schedule.arrival = arrival;
                changed += 1;
            }
        }
    }
    changed
}

fn shift_pickup(problem: &Problem, route: &Route, idx: usize) -> Option<(Activity, Timestamp)> {
    let pickup = &route.tour[idx];
    let next = &route.tour[idx + 1];
    let wait = next.place.time.start - next.schedule.arrival;
    if wait <= 0. || pickup.commute.is_some() || next.commute.is_some() || next.job.is_none() {
        return None;
    }

    let single = pickup.job.as_ref()?;
    let requested = *single.dimens.get_job_requested_times()?.get(&pickup.place.idx)?;
    let start = pickup.schedule.arrival.max(pickup.place.time.start);
    let new_start = requested.min(pickup.place.time.end).min(start + wait);
    if new_start <= start || !is_pickup(single) || single.dimens.get_job_outside_ride_limit().copied().unwrap_or(false)
    {
        return None;
    }
    let job @ Job::Multi(_) = pickup.retrieve_job()? else { return None };
    if problem.locks.iter().flat_map(|lock| &lock.details).any(|detail| detail.jobs.contains(&job)) {
        return None;
    }

    let mut shifted = pickup.deep_copy();
    shifted.place.time.start = new_start;
    let activity = &problem.activity;
    let Continue(departure) = activity.estimate_departure(route, &shifted, shifted.schedule.arrival) else {
        return None;
    };
    if departure <= pickup.schedule.departure {
        return None;
    }
    shifted.schedule.departure = departure;

    // A new departure may hit traffic, a ferry or a different rate. Require the
    // same leg and verify that the next service absorbs the entire change.
    let (from, to) = (pickup.place.location, next.place.location);
    let transport = &problem.transport;
    let before = TravelTime::Departure(pickup.schedule.departure);
    let after = TravelTime::Departure(departure);
    let duration = transport.duration(route, from, to, after);
    let arrival = departure + duration;
    if arrival > next.place.time.start
        || duration != transport.duration(route, from, to, before)
        || transport.distance(route, from, to, after) != transport.distance(route, from, to, before)
        || transport.cost(route, from, to, after) != transport.cost(route, from, to, before)
        || activity.estimate_departure(route, next, arrival) != Continue(next.schedule.departure)
    {
        return None;
    }

    let old_cost =
        activity.cost(route, pickup, pickup.schedule.arrival) + activity.cost(route, next, next.schedule.arrival);
    let new_cost = activity.cost(route, &shifted, shifted.schedule.arrival) + activity.cost(route, next, arrival);
    ((new_cost - old_cost).abs() <= 1e-9).then_some((shifted, arrival))
}

#[cfg(test)]
#[path = "../../../tests/unit/solver/processing/boarding_test.rs"]
mod boarding_test;
