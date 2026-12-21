//! Exchange the remaining runs of two empty vehicles without changing service times.

#[cfg(test)]
#[path = "../../../tests/unit/solver/processing/passenger_runs_test.rs"]
mod passenger_runs_test;

use super::{ClusterConfigExtraProperty, ReservedTimesExtraProperty};
use crate::construction::enablers::{
    TotalDistanceTourState, TotalDurationTourState, advance_departure_time, get_tour_runs,
};
use crate::construction::features::JobGroupDimension;
use crate::construction::heuristics::{ActivityContext, InsertionContext, MoveContext, RouteContext};
use crate::models::common::{Cost, Distance, Duration, TimeSpan};
use crate::models::problem::{JobPassengersDimension, TravelTime, VehiclePerPassengerCostDimension};
use crate::models::solution::Route;
use rosomaxa::prelude::{HeuristicObjective, HeuristicSolution};

#[derive(Clone, Copy)]
struct Gap {
    route: usize,
    // First activity of a complete run. No job crosses this boundary.
    index: usize,
    distance: Distance,
    duration: Duration,
    passengers: usize,
}

struct Exchange {
    a: Gap,
    b: Gap,
    fees_saved: Cost,
    distance_saved: Distance,
}

impl Exchange {
    fn best_first(&self, other: &Self) -> std::cmp::Ordering {
        other.fees_saved.total_cmp(&self.fees_saved).then_with(|| other.distance_saved.total_cmp(&self.distance_saved))
    }
}

/// Tries to reduce passenger charges and empty driving. Each exchange keeps the two
/// vehicles' starting points and every passenger service time. A vehicle can leave
/// later if it would otherwise wait for its new first pickup.
/// The vehicles may change for a passenger. Use only before committing assignments.
pub fn optimize_passenger_runs(ctx: &mut InsertionContext) -> usize {
    let problem = &ctx.problem;
    if !problem.locks.is_empty()
        || problem.extras.get_cluster_config().is_some()
        || problem.extras.get_reserved_times().is_some()
        || problem.transport.has_duration_offsets()
        || problem.jobs.all().iter().any(|job| job.as_multi().is_none())
    {
        return 0;
    }

    // Disjoint exchanges in one pass can create new opportunities on the next.
    let mut count = 0;
    for _ in 0..6 {
        let accepted = exchange_pass(ctx);
        count += accepted;
        if accepted == 0 {
            break;
        }
    }
    if count > 0 {
        trim_initial_waits(ctx);
    }
    count
}

fn collect_gaps(ctx: &InsertionContext) -> Vec<Gap> {
    let mut gaps = Vec::new();
    for (route, rc) in ctx.solution.routes.iter().enumerate() {
        let tour = &rc.route().tour;
        if tour.jobs().any(|job| {
            job.as_multi().is_none() || ctx.solution.locked.contains(job) || job.dimens().get_job_group().is_some()
        }) || tour.all_activities().any(|a| {
            a.commute.is_some()
                || a.job.as_ref().is_some_and(|single| {
                    single.places.iter().flat_map(|place| &place.times).any(|time| matches!(time, TimeSpan::Offset(_)))
                })
        }) {
            continue;
        }
        let runs = get_tour_runs(tour, |(jobs, passengers): &mut (usize, usize), job| {
            *jobs += 1;
            *passengers += job.dimens().get_job_passengers().copied().unwrap_or_default();
        });
        if runs.iter().map(|run| run.value.0).sum::<usize>() != tour.job_count() {
            continue;
        }
        let mut passengers = runs.iter().map(|run| run.value.1).sum();
        for run in runs {
            let index = run.start;
            if let Some((distance, duration)) = connection(ctx, rc.route(), index, rc.route(), index) {
                gaps.push(Gap { route, index, distance, duration, passengers });
            }
            passengers -= run.value.1;
        }
    }
    gaps
}

fn exchange_pass(ctx: &mut InsertionContext) -> usize {
    // Bound the shortlist and hence the number of expensive route replays per gap.
    const MAX_PARTNERS: usize = 32;
    let gaps = collect_gaps(ctx);
    let mut candidates = Vec::new();
    for (i, &a) in gaps.iter().enumerate() {
        let offset = candidates.len();
        for &b in &gaps[..i] {
            if a.route == b.route {
                continue;
            }
            let left = ctx.solution.routes[a.route].route();
            let right = ctx.solution.routes[b.route].route();
            let (x, y) = (&left.actor.vehicle, &right.actor.vehicle);
            if x.profile.index != y.profile.index
                || x.profile.scale != y.profile.scale
                || left.actor.detail.end.as_ref().map(|e| e.location)
                    != right.actor.detail.end.as_ref().map(|e| e.location)
            {
                continue;
            }
            let price_a = x.dimens.get_vehicle_per_passenger_cost().copied().unwrap_or_default();
            let price_b = y.dimens.get_vehicle_per_passenger_cost().copied().unwrap_or_default();
            let fees_saved = if price_a == price_b {
                0.
            } else {
                (price_a - price_b) * (a.passengers as Cost - b.passengers as Cost)
            };
            if price_a != price_b && fees_saved <= 0. {
                continue;
            }
            let Some((ab, t_ab)) = connection(ctx, left, a.index, right, b.index) else { continue };
            let Some((ba, t_ba)) = connection(ctx, right, b.index, left, a.index) else { continue };
            let distance_saved = (a.distance + b.distance) - (ab + ba);
            if distance_saved >= 0.
                && (distance_saved > 0. || fees_saved > 0.)
                && t_ab + t_ba <= a.duration + b.duration
            {
                candidates.push(Exchange { a, b, fees_saved, distance_saved });
            }
        }
        if candidates.len() - offset > MAX_PARTNERS {
            candidates[offset..].select_nth_unstable_by(MAX_PARTNERS, Exchange::best_first);
            candidates.truncate(offset + MAX_PARTNERS);
        }
    }

    candidates.sort_by(Exchange::best_first);
    let mut changed = vec![false; ctx.solution.routes.len()];
    let mut accepted = 0;
    for Exchange { a, b, .. } in candidates {
        if changed[a.route] || changed[b.route] {
            continue;
        }
        let Some(left) = rebuild(ctx, a, b) else { continue };
        let Some(right) = rebuild(ctx, b, a) else { continue };
        let mut candidate = ctx.deep_copy();
        candidate.solution.routes[a.route] = left;
        candidate.solution.routes[b.route] = right;
        if !refresh(&mut candidate, ctx) {
            continue;
        }
        if improves(ctx, &candidate, a.route, b.route) {
            *ctx = candidate;
            changed[a.route] = true;
            changed[b.route] = true;
            accepted += 1;
        }
    }
    accepted
}

fn connection(ctx: &InsertionContext, from: &Route, i: usize, to: &Route, j: usize) -> Option<(Distance, Duration)> {
    let prev = &from.tour[i - 1];
    let next = &to.tour[j];
    let start = next.schedule.arrival.max(next.place.time.start);
    let (x, y) = (prev.place.location, next.place.location);
    if prev.schedule.departure > start || x == y {
        return None;
    }
    let departure = TravelTime::Departure(prev.schedule.departure);
    let transport = &ctx.problem.transport;
    let duration = transport.duration(from, x, y, departure);
    (prev.schedule.departure + duration <= start).then(|| (transport.distance(from, x, y, departure), duration))
}

// Replay each activity using the receiving vehicle, including the retained prefix.
// This also checks constraints which depend on the whole tour, such as a single
// wheelchair layout that must fit all runs and a vehicle's total travel limit.
fn rebuild(ctx: &InsertionContext, a: Gap, b: Gap) -> Option<RouteContext> {
    let route = ctx.solution.routes[a.route].route();
    let other = ctx.solution.routes[b.route].route();
    let mut rc = RouteContext::new(route.actor.clone());
    rc.route_mut().tour.get_mut(0)?.schedule = route.tour.start()?.schedule.clone();
    let goal = &ctx.problem.goal;
    goal.accept_route_state(&mut rc);

    let prefix = route.tour.all_activities().take(a.index).skip(1);
    let suffix = other.tour.all_activities().skip(b.index).filter(|act| act.job.is_some());
    for original in prefix.chain(suffix) {
        let job = original.retrieve_job()?;
        let tour = &rc.route().tour;
        if !tour.has_job(&job) && goal.evaluate(&MoveContext::route(&ctx.solution, &rc, &job)).is_some() {
            return None;
        }
        let mut target = original.deep_copy();
        let start = original.schedule.arrival.max(original.place.time.start);
        let index = tour.job_activity_count();
        // Arriving earlier on the new empty leg must never bring boarding forward.
        if index + 1 == a.index {
            target.place.time.start = start;
        }
        let activity = ActivityContext { index, prev: &tour[index], target: &target, next: tour.get(index + 1) };
        if goal.evaluate(&MoveContext::activity(&ctx.solution, &rc, &activity)).is_some() {
            return None;
        }
        rc.route_mut().tour.insert_last(target);
        goal.accept_route_state(&mut rc);
        let added = &rc.route().tour[index + 1];
        if added.schedule.departure != original.schedule.departure
            || added.schedule.arrival.max(added.place.time.start) != start
        {
            return None;
        }
    }
    Some(rc)
}

// Refresh fleet-wide objectives, e.g. the balance of work between vehicles.
fn refresh(candidate: &mut InsertionContext, ctx: &InsertionContext) -> bool {
    candidate.problem.goal.accept_solution_state(&mut candidate.solution);
    candidate.solution.routes.len() == ctx.solution.routes.len()
        && candidate.solution.unassigned.len() == ctx.solution.unassigned.len()
        && candidate.solution.required.len() == ctx.solution.required.len()
}

fn preserves_goals(before: &InsertionContext, after: &InsertionContext) -> bool {
    after.fitness().zip(before.fitness()).all(|(new, old)| new <= old + 1e-7)
        && !before.problem.goal.total_order(after, before).is_gt()
}

// A vehicle can leave later for its new first passenger. Do this after all
// exchanges so that the later start doesn't prevent a better pairing.
fn trim_initial_waits(ctx: &mut InsertionContext) {
    let mut candidate = ctx.deep_copy();
    let problem = &ctx.problem;
    let mut changed = false;
    for gap in collect_gaps(ctx).into_iter().filter(|gap| gap.index == 1) {
        let old = &ctx.solution.routes[gap.route];
        let first = &old.route().tour[1];
        if first.schedule.arrival >= first.place.time.start {
            continue;
        }
        let mut rc = old.deep_copy();
        advance_departure_time(&mut rc, problem.activity.as_ref(), problem.transport.as_ref(), false);
        problem.goal.accept_route_state(&mut rc);
        let tour = &rc.route().tour;
        if tour[0].schedule.departure > old.route().tour[0].schedule.departure
            && tour[1].schedule.arrival <= first.place.time.start
            && tour[1].schedule.departure == first.schedule.departure
            && tour[1].schedule.arrival - tour[0].schedule.departure <= gap.duration
            && rc.state().get_total_distance() == old.state().get_total_distance()
        {
            candidate.solution.routes[gap.route] = rc;
            changed = true;
        }
    }
    if changed
        && refresh(&mut candidate, ctx)
        && candidate.get_total_cost().zip(ctx.get_total_cost()).is_some_and(|(new, old)| new <= old)
        && preserves_goals(ctx, &candidate)
    {
        *ctx = candidate;
    }
}

fn improves(before: &InsertionContext, after: &InsertionContext, a: usize, b: usize) -> bool {
    let totals = |ctx: &InsertionContext| {
        let left = ctx.solution.routes[a].state();
        let right = ctx.solution.routes[b].state();
        Some((
            left.get_total_distance()? + right.get_total_distance()?,
            left.get_total_duration()? + right.get_total_duration()?,
            ctx.get_total_cost()?,
        ))
    };
    let (Some((d0, t0, c0)), Some((d1, t1, c1))) = (totals(before), totals(after)) else { return false };
    d1 <= d0 && (d1 < d0 || c1 < c0) && t1 <= t0 && c1 <= c0 && preserves_goals(before, after)
}
