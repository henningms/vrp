#[cfg(test)]
#[path = "../../../tests/unit/construction/enablers/departure_time_test.rs"]
mod departure_time_test;

use crate::construction::enablers::*;
use crate::construction::heuristics::RouteContext;
use crate::models::common::Timestamp;
use crate::models::problem::{ActivityCost, TransportCost, TravelTime};
use crate::models::solution::Route;
use rosomaxa::prelude::Float;

/// Tries to move forward route's departure time.
pub fn advance_departure_time(
    route_ctx: &mut RouteContext,
    activity: &dyn ActivityCost,
    transport: &dyn TransportCost,
    consider_whole_tour: bool,
) {
    if let Some(new_departure_time) = get_advanced_departure(route_ctx, activity, transport, consider_whole_tour) {
        update_route_departure(route_ctx, activity, transport, new_departure_time);
    }
}

/// Returns the departure [advance_departure_time] moves the route's start to, if any.
pub(crate) fn get_advanced_departure(
    route_ctx: &RouteContext,
    activity: &dyn ActivityCost,
    transport: &dyn TransportCost,
    consider_whole_tour: bool,
) -> Option<Timestamp> {
    get_advanced_departure_and_end(route_ctx, activity, transport, consider_whole_tour).map(|(departure, _)| departure)
}

/// Returns the departure [advance_departure_time] moves the route's start to, if any, with the departure from the
/// last activity of the tour re-timed from it when the departure was checked by re-timing the tour.
pub(crate) fn get_advanced_departure_and_end(
    route_ctx: &RouteContext,
    activity: &dyn ActivityCost,
    transport: &dyn TransportCost,
    consider_whole_tour: bool,
) -> Option<(Timestamp, Option<Timestamp>)> {
    let new_departure_time = try_advance_departure_time(route_ctx, transport, consider_whole_tour)?;
    let route = route_ctx.route();

    // the advance is computed from the waiting of the current schedule, but a later start can move a reserved time
    // into the tour or out of it, so the start moves only when the tour, re-timed from it, is on time and shorter
    let must_be_shorter = transport.has_reserved_times(&route.actor);

    // the advance is computed from travel times at the current departure, the clamp's backward bound holds only up to
    // rounding, and a ferry's arrival lookup can be optimistic, so with travel times which depend on the departure the
    // start moves only when the whole tour, re-timed from it, is still on time
    if !must_be_shorter && !transport.has_time_dependent_durations() {
        return Some((new_departure_time, None));
    }

    get_on_time_departure(route, activity, transport, new_departure_time, must_be_shorter)
        .map(|(departure, end)| (departure, Some(end)))
}

/// How many times [get_on_time_departure] halves the interval: a day to about a second.
const MAX_DEPARTURE_BISECTIONS: usize = 17;

/// Returns the candidate departure, or, when the tour re-timed from it is late, or no shorter when it must be, a later
/// departure than the current one which is accepted, with the departure from the tour's last activity. A reserved
/// time or a travel time which depends on the departure makes the tour late only for some departures, e.g. a break
/// which falls into the waiting before a job but into the drive to it when leaving later, so the departure is
/// searched between the current one and the candidate.
fn get_on_time_departure(
    route: &Route,
    activity: &dyn ActivityCost,
    transport: &dyn TransportCost,
    candidate: Timestamp,
    must_be_shorter: bool,
) -> Option<(Timestamp, Timestamp)> {
    let (start, end) = route.tour.start().zip(route.tour.end())?;
    let (current, duration) = (start.schedule.departure, end.schedule.departure - start.schedule.departure);
    let get_accepted_end = |departure: Timestamp| {
        get_end_when_leaving_at(route, activity, transport, departure)
            .filter(|&end| !must_be_shorter || end - departure < duration)
    };

    if let Some(end) = get_accepted_end(candidate) {
        return Some((candidate, end));
    }

    // a departure on a whole second, as the times of a problem are, keeps the reported schedule and cost exact
    let (mut accepted, mut rejected) = ((current, None), candidate);
    for _ in 0..MAX_DEPARTURE_BISECTIONS {
        let middle = (accepted.0 + (rejected - accepted.0) / 2.).floor();
        if middle <= accepted.0 {
            break;
        }

        match get_accepted_end(middle) {
            Some(end) => accepted = (middle, Some(end)),
            None => rejected = middle,
        }
    }

    accepted.1.map(|end| (accepted.0, end))
}

/// Tries to move backward route's departure time.
pub fn recede_departure_time(route_ctx: &mut RouteContext, activity: &dyn ActivityCost, transport: &dyn TransportCost) {
    if let Some(new_departure_time) = try_recede_departure_time(route_ctx) {
        update_route_departure(route_ctx, activity, transport, new_departure_time);
    }
}

fn try_advance_departure_time(
    route_ctx: &RouteContext,
    transport: &dyn TransportCost,
    optimize_whole_tour: bool,
) -> Option<Timestamp> {
    let route = route_ctx.route();

    let first = route.tour.get(1)?;
    let start = route.tour.start()?;

    let latest_allowed_departure = route.actor.detail.start.as_ref().and_then(|s| s.time.latest).unwrap_or(Float::MAX);
    let last_departure_time = start.schedule.departure;

    let new_departure_time = if optimize_whole_tour {
        let (total_waiting_time, max_shift) =
            route.tour.all_activities().rev().fold((0., Float::MAX), |(total_waiting_time, max_shift), activity| {
                let waiting_time = (activity.place.time.start - activity.schedule.arrival).max(0.);
                let remaining_time = (activity.place.time.end - activity.schedule.arrival - waiting_time).max(0.);

                (total_waiting_time + waiting_time, waiting_time + remaining_time.min(max_shift))
            });
        let departure_shift = total_waiting_time.min(max_shift);

        (start.schedule.departure + departure_shift).min(latest_allowed_departure)
    } else {
        let start_to_first = transport.duration(
            route,
            start.place.location,
            first.place.location,
            TravelTime::Departure(last_departure_time),
        );

        #[allow(clippy::manual_clamp)]
        last_departure_time.max(first.place.time.start - start_to_first).min(latest_allowed_departure)
    };

    // a later start can make a leg longer under offsets; the backward pass inverts every leg, so the latest arrival at
    // the first activity bounds every later window. The inverse holds only up to rounding, and a ferry turns arriving
    // at the quay one ulp late into a missed sailing, so the start is backed off to a whole second
    let new_departure_time = if transport.has_duration_offsets()
        && let Some(latest) = route_ctx.state().get_schedule_at(1).map(|state| state.latest_arrival)
        && latest < Float::MAX
    {
        let to_first =
            transport.duration(route, start.place.location, first.place.location, TravelTime::Arrival(latest));

        new_departure_time.min((latest - to_first).floor())
    } else {
        new_departure_time
    };

    if new_departure_time > last_departure_time { Some(new_departure_time) } else { None }
}

fn try_recede_departure_time(route_ctx: &RouteContext) -> Option<Timestamp> {
    let first = route_ctx.route().tour.get(1)?;
    let start = route_ctx.route().tour.start()?;

    let max_change = route_ctx.state().get_schedule_at(1)?.latest_arrival - first.schedule.arrival;

    let earliest_allowed_departure =
        route_ctx.route().actor.detail.start.as_ref().and_then(|s| s.time.earliest).unwrap_or(start.place.time.start);

    let max_change = (start.schedule.departure - earliest_allowed_departure).min(max_change);

    let max_change = route_ctx
        .state()
        .get_total_duration()
        .zip(route_ctx.state().get_limit_duration())
        .map(|(&total, &limit)| (limit - total).min(max_change))
        .unwrap_or(max_change);

    if max_change > 0. { Some(start.schedule.departure - max_change) } else { None }
}
