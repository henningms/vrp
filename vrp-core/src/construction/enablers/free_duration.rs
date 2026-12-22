//! Provides the way to charge a vehicle's time costs only above a free duration.
//!
//! A vehicle with a free duration pays its time costs for the part of the tour duration above it, e.g. for a
//! contract which pays a fixed amount for a minimum number of hours and an hourly rate beyond them. The tour
//! duration is the time between the departure from the start of the tour and its end, waiting and service
//! included, less the waiting which leaving later would remove, see [get_removable_waiting]. The driver's costs,
//! the distance and the other vehicle costs do not depend on it.

#[cfg(test)]
#[path = "../../../tests/unit/construction/enablers/free_duration_test.rs"]
mod free_duration_test;

use crate::construction::enablers::{LimitDurationTourState, get_advanced_departure_and_end, get_end_when_leaving_at};
use crate::construction::heuristics::{ActivityContext, RouteContext, RouteState};
use crate::models::common::{Duration, TimeWindow, Timestamp};
use crate::models::problem::{ActivityCost, Actor, TransportCost, Vehicle, VehicleFreeDurationDimension};
use crate::models::solution::Route;
use rosomaxa::prelude::Float;

custom_tour_state!(DepartureSlack typeof DepartureSlack, setter(allow(dead_code)));

/// Returns the part of the tour duration for which the vehicle's time costs are charged: all of it for a vehicle
/// without a free duration.
pub fn get_paid_duration(vehicle: &Vehicle, duration: Duration) -> Duration {
    match vehicle.dimens.get_vehicle_free_duration() {
        Some(&free_duration) => get_duration_above(duration, free_duration),
        None => duration,
    }
}

/// Returns the waiting which leaving the start later would remove from the tour without making any activity late,
/// as the departure optimisation of the whole tour moves the start: the tour ends at the same time, so its duration
/// gets shorter by this amount. Travel times are taken as they are at the current departure.
pub fn get_removable_waiting(route: &Route) -> Duration {
    DepartureSlack::new(route).removable
}

/// Returns true when [get_removable_waiting] is what the departure optimisation removes from the actor's tours. With
/// travel times which depend on the departure or with reserved times, a later departure changes the tour after it,
/// so the tour has to be re-timed from it.
pub fn is_removable_waiting_exact(actor: &Actor, transport: &dyn TransportCost) -> bool {
    !transport.has_time_dependent_durations() && !transport.has_reserved_times(actor)
}

/// Caches what an insertion estimate needs to know about the removable waiting of a route whose vehicle has a free
/// duration, or a duration limit which a later departure is checked against, see [is_removable_waiting_exact].
pub(crate) fn update_route_departure_slack(
    route_ctx: &mut RouteContext,
    activity: &dyn ActivityCost,
    transport: &dyn TransportCost,
) {
    let route = route_ctx.route();
    let has_free_duration = route.actor.vehicle.dimens.get_vehicle_free_duration().is_some();
    let is_exact = is_removable_waiting_exact(&route.actor, transport);
    let is_limit_checked = is_exact && can_leave_later(route) && route_ctx.state().get_limit_duration().is_some();
    if !has_free_duration && !is_limit_checked {
        return;
    }

    let retimed = (!is_exact).then(|| get_retimed_removable_waiting(route_ctx, activity, transport));

    let (route, state) = route_ctx.as_mut();
    let slack = state.get_or_init_exclusive_tour_state::<DepartureSlackTourStateKey, DepartureSlack>(Default::default);
    slack.update(route);
    slack.retimed = retimed;
}

/// Returns the removable waiting of the route, see [get_removable_waiting], or as the tour re-timed from the advanced
/// departure has it, see [is_removable_waiting_exact].
pub(crate) fn get_route_removable_waiting(route_ctx: &RouteContext) -> Duration {
    match route_ctx.state().get_departure_slack() {
        Some(slack) if slack.is_valid_for(route_ctx.route()) => slack.retimed.unwrap_or(slack.removable),
        _ => get_removable_waiting(route_ctx.route()),
    }
}

/// Returns how much shorter the tour gets when [advance_departure_time] moves its start.
fn get_retimed_removable_waiting(
    route_ctx: &RouteContext,
    activity: &dyn ActivityCost,
    transport: &dyn TransportCost,
) -> Duration {
    let route = route_ctx.route();
    let Some(duration) =
        route.tour.start().zip(route.tour.end()).map(|(start, end)| end.schedule.departure - start.schedule.departure)
    else {
        return 0.;
    };

    get_advanced_departure_and_end(route_ctx, activity, transport, true)
        .and_then(|(departure, end)| {
            end.or_else(|| get_end_when_leaving_at(route, activity, transport, departure))
                .map(|end| duration - (end - departure))
        })
        .unwrap_or(0.)
}

/// Describes an activity inserted after the tour activity at `index` for [estimate_removable_waiting].
pub(crate) struct InsertedActivity {
    index: usize,
    waiting: Duration,
    /// How much later the new activity could start without missing its time window.
    remaining: Duration,
    /// How much later the vehicle reaches the next activity, if there is one.
    next_delay: Option<Duration>,
}

impl InsertedActivity {
    /// Describes the target of the activity context reached at the given time, and its next activity at the other.
    pub fn new(
        activity_ctx: &ActivityContext,
        arrival_at_target: Timestamp,
        arrival_at_next: Option<Timestamp>,
    ) -> Self {
        let (waiting, remaining) = get_waiting_and_remaining(&activity_ctx.target.place.time, arrival_at_target);
        let next_delay = activity_ctx.next.zip(arrival_at_next).map(|(next, arrival)| arrival - next.schedule.arrival);

        Self { index: activity_ctx.index, waiting, remaining, next_delay }
    }
}

/// Estimates the removable waiting of the route after an insertion. It is exact when [is_removable_waiting_exact]
/// holds and the next activity is not reached earlier than before.
pub(crate) fn estimate_removable_waiting(route_ctx: &RouteContext, inserted: &InsertedActivity) -> Duration {
    if !can_leave_later(route_ctx.route()) {
        return 0.;
    }

    match route_ctx.state().get_departure_slack() {
        Some(slack) if slack.is_valid_for(route_ctx.route()) => {
            let estimate = slack.estimate(route_ctx.route(), inserted);
            slack.retimed.map_or(estimate, |retimed| retimed + estimate - slack.removable)
        }
        _ => DepartureSlack::new(route_ctx.route()).estimate(route_ctx.route(), inserted),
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

/// Returns true when the start of the tour can move later, so that leaving later can remove waiting.
pub(crate) fn can_leave_later(route: &Route) -> bool {
    let latest = route.actor.detail.start.as_ref().and_then(|start| start.time.latest);

    !latest.zip(route.tour.start()).is_some_and(|(latest, start)| latest <= start.schedule.departure)
}

fn get_waiting_and_remaining(time: &TimeWindow, arrival: Timestamp) -> (Duration, Duration) {
    let waiting = (time.start - arrival).max(0.);
    let remaining = (time.end - arrival - waiting).max(0.);

    (waiting, remaining)
}

fn get_duration_above(duration: Duration, free_duration: Duration) -> Duration {
    (duration - free_duration).max(0.)
}

/// How far the start of a tour can move later, as the departure optimisation of the whole tour computes it: an
/// activity takes a later arrival up to its waiting plus what remains of its time window, but no more than the
/// activities after it take.
///
/// The bound of an activity, `waiting + min(remaining, x)` for the bound `x` of the activities after it, has the
/// form `min(a, x + b)`, and so has a chain of them. Keeping the chain of the activities up to every index gives the
/// bound of a tour with an inserted activity without walking the tour.
#[derive(Default)]
struct DepartureSlack {
    /// The chain of activities `0..=i` as `(a, b)`.
    prefix_bounds: Vec<(Float, Float)>,
    /// The waiting of activities `0..=i`.
    prefix_waiting: Vec<Duration>,
    /// The bound of activities from `i` on.
    suffix_bounds: Vec<Float>,
    /// The waiting of activities from `i` on.
    suffix_waiting: Vec<Duration>,
    /// The departure from the start the values belong to.
    departure: Timestamp,
    removable: Duration,
    /// The removable waiting of the re-timed tour, when it differs, see [is_removable_waiting_exact].
    retimed: Option<Duration>,
}

impl DepartureSlack {
    fn new(route: &Route) -> Self {
        let mut slack = Self::default();
        slack.update(route);

        slack
    }

    fn update(&mut self, route: &Route) {
        let Self { prefix_bounds, prefix_waiting, suffix_bounds, suffix_waiting, .. } = self;
        let activities = route.tour.all_activities().as_slice();

        prefix_bounds.clear();
        prefix_waiting.clear();
        activities.iter().fold(((Float::MAX, 0.), 0.), |((a, b), total_waiting), activity| {
            let (waiting, remaining) = get_waiting_and_remaining(&activity.place.time, activity.schedule.arrival);
            let chain = (a.min(waiting + remaining + b), waiting + b);
            let total_waiting = total_waiting + waiting;

            prefix_bounds.push(chain);
            prefix_waiting.push(total_waiting);

            (chain, total_waiting)
        });

        suffix_bounds.clear();
        suffix_waiting.clear();
        activities.iter().rev().fold((Float::MAX, 0.), |(bound, total_waiting), activity| {
            let (waiting, remaining) = get_waiting_and_remaining(&activity.place.time, activity.schedule.arrival);
            let bound = waiting + remaining.min(bound);
            let total_waiting = total_waiting + waiting;

            suffix_bounds.push(bound);
            suffix_waiting.push(total_waiting);

            (bound, total_waiting)
        });
        suffix_bounds.reverse();
        suffix_waiting.reverse();

        self.departure = route.tour.start().map_or(0., |start| start.schedule.departure);
        self.removable = if route.tour.total() > 1 {
            self.get_removable(route, self.suffix_waiting[0], self.suffix_bounds[0])
        } else {
            0.
        };
    }

    fn is_valid_for(&self, route: &Route) -> bool {
        self.prefix_bounds.len() == route.tour.total()
            && route.tour.start().is_some_and(|start| start.schedule.departure == self.departure)
    }

    fn estimate(&self, route: &Route, inserted: &InsertedActivity) -> Duration {
        let index = inserted.index;

        let (next_bound, next_waiting) = match inserted.next_delay {
            Some(delay) if index + 1 < self.suffix_bounds.len() => {
                let (bound, waiting) = (self.suffix_bounds[index + 1], self.suffix_waiting[index + 1]);
                if delay >= 0. {
                    // the later arrival takes the waiting first, the time windows then
                    ((bound - delay).max(0.), (waiting - delay).max(0.))
                } else if waiting > 0. {
                    (bound - delay, waiting - delay)
                } else {
                    (bound - delay, waiting)
                }
            }
            _ => (Float::MAX, 0.),
        };

        let inserted_bound = inserted.waiting + inserted.remaining.min(next_bound);
        let (a, b) = self.prefix_bounds[index];
        let bound = a.min(inserted_bound + b);
        let waiting = self.prefix_waiting[index] + inserted.waiting + next_waiting;

        self.get_removable(route, waiting, bound)
    }

    fn get_removable(&self, route: &Route, waiting: Duration, bound: Float) -> Duration {
        let latest = route.actor.detail.start.as_ref().and_then(|start| start.time.latest).unwrap_or(Float::MAX);
        let departure = (self.departure + waiting.min(bound)).min(latest);

        (departure - self.departure).max(0.)
    }
}
