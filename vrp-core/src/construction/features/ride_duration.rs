//! Provides a constraint to limit the ride duration for pickup-delivery jobs.
//!
//! This feature ensures that the time between a pickup departure and delivery service start
//! does not exceed a specified maximum duration. This is commonly used for:
//! - Passenger transport services with service level agreements
//! - Perishable goods delivery
//! - Time-sensitive medical transport
//!
//! # How It Works
//! - Jobs with `maxRideDuration` set will have the max duration stored in the Multi job dimensions
//! - When evaluating insertions, the constraint checks if the delivery would occur within
//!   the allowed time from when the corresponding pickup departs
//! - This is a hard constraint - violations result in the insertion being rejected
//! - A pickup or delivery marked as outside the ride limit is left out of the measured ride: the
//!   ride then runs from the earliest remaining pickup to the latest remaining delivery. This is
//!   how a job that carries a second person with stops of their own keeps the limit on the first

#[cfg(test)]
#[path = "../../../tests/unit/construction/features/ride_duration_test.rs"]
mod ride_duration_test;

use super::*;
use crate::construction::enablers::schedule_after;
use crate::models::common::{ConfigurableLoad, Duration, MultiDimLoad, SingleDimLoad, Timestamp};
use crate::models::problem::{Multi, Single, TransportCost};
use crate::models::solution::{Activity, Tour};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use tinyvec::TinyVec;

custom_dimension!(pub JobMaxRideDuration typeof Duration);
custom_dimension!(pub JobOutsideRideLimit typeof bool);

/// Creates a max ride duration feature as a hard constraint.
///
/// This feature enforces that the time between pickup departure and delivery service start
/// does not exceed the job's `maxRideDuration` value.
pub fn create_max_ride_duration_feature(
    name: &str,
    code: ViolationCode,
    transport: Arc<dyn TransportCost>,
) -> Result<Feature, GenericError> {
    create_max_ride_duration_feature_with_activity(name, code, transport, Arc::new(SimpleActivityCost::default()))
}

/// Enforces ride limits using the same departure model as the schedule updater.
pub fn create_max_ride_duration_feature_with_activity(
    name: &str,
    code: ViolationCode,
    transport: Arc<dyn TransportCost>,
    activity: Arc<dyn ActivityCost>,
) -> Result<Feature, GenericError> {
    FeatureBuilder::default()
        .with_name(name)
        .with_constraint(MaxRideDurationConstraint { code, transport, activity })
        .with_state(MaxRideDurationState {})
        .build()
}

struct MaxRideDurationConstraint {
    code: ViolationCode,
    transport: Arc<dyn TransportCost>,
    activity: Arc<dyn ActivityCost>,
}

struct MaxRideDurationState {}

impl FeatureState for MaxRideDurationState {
    fn accept_insertion(&self, solution: &mut SolutionContext, index: usize, _: &Job) {
        self.accept_route_state(&mut solution.routes[index]);
    }

    fn accept_route_state(&self, route_ctx: &mut RouteContext) {
        let rides = RideIndex::new(&route_ctx.route().tour);
        route_ctx.state_mut().set_ride_index(rides);
    }

    fn accept_solution_state(&self, solution_ctx: &mut SolutionContext) {
        // Removing another job can make a pickup happen earlier while its delivery
        // remains pinned by a later time window. Such a removal is not evaluated as
        // an insertion move, so remove any newly invalid ride and let the normal
        // unassigned/recreate flow try it again in a subsequent search iteration.
        let mut invalid_jobs = Vec::new();
        for route_ctx in &mut solution_ctx.routes {
            if route_ctx.is_stale() || route_ctx.state().get_ride_index().is_none() {
                self.accept_route_state(route_ctx);
            }
            let rides = route_ctx.state().get_ride_index().unwrap();
            let tour = &route_ctx.route().tour;
            let jobs = rides
                .rides
                .iter()
                .filter(|ride| ride.exceeds(tour, &[], None))
                .map(|ride| ride.job.clone())
                .collect::<Vec<_>>();
            for job in jobs {
                if route_ctx.route_mut().tour.remove(&job) {
                    route_ctx.mark_stale(true);
                    invalid_jobs.push(job);
                }
            }
        }

        solution_ctx.unassigned.extend(invalid_jobs.into_iter().map(|job| (job, UnassignmentInfo::Unknown)));
    }
}

impl FeatureConstraint for MaxRideDurationConstraint {
    fn evaluate(&self, move_ctx: &MoveContext<'_>) -> Option<ConstraintViolation> {
        match move_ctx {
            MoveContext::Activity { route_ctx, activity_ctx, .. } => self.check_ride_duration(route_ctx, activity_ctx),
            MoveContext::Route { .. } => None,
        }
    }

    fn merge(&self, source: Job, _candidate: Job) -> Result<Job, ViolationCode> {
        // Don't allow merging jobs with max ride duration
        if source.dimens().get_job_max_ride_duration().is_some() { Err(self.code) } else { Ok(source) }
    }
}

// Only the job membership and the activity indices survive a schedule change.
// Keep times out of the index so moving the route departure needs no special handling.
custom_tour_state!(RideIndex typeof RideIndex);

struct RideIndex {
    rides: Vec<Ride>,
    activity_count: usize,
}

struct Ride {
    job: Job,
    limit: Duration,
    // Most rides have one pickup and one delivery. Others can have several of either.
    endpoints: TinyVec<[(usize, bool); 2]>,
}

impl RideIndex {
    fn new(tour: &Tour) -> Self {
        let mut rides = Vec::with_capacity(tour.job_count());
        let mut slots = FxHashMap::default();
        for (idx, activity) in tour.all_activities().enumerate() {
            let Some((job, pickup, limit)) = endpoint(activity) else { continue };
            let slot = *slots.entry(job.clone()).or_insert_with(|| {
                rides.push(Ride { job, limit, endpoints: TinyVec::new() });
                rides.len() - 1
            });
            rides[slot].endpoints.push((idx, pickup));
        }
        Self { rides, activity_count: tour.total() }
    }
}

fn endpoint(activity: &Activity) -> Option<(Job, bool, Duration)> {
    let single = activity.job.as_ref()?;
    let multi = Multi::roots(single)?;
    let limit = *multi.dimens.get_job_max_ride_duration()?;
    if single.dimens.get_job_outside_ride_limit().copied().unwrap_or(false) {
        return None;
    }
    let pickup = is_pickup(single);
    (pickup || is_delivery(single)).then_some((Job::Multi(multi), pickup, limit))
}

impl Ride {
    fn exceeds(&self, tour: &Tour, suffix: &[(Timestamp, Timestamp)], target: Option<&(Job, bool, Timestamp)>) -> bool {
        let mut first = Timestamp::INFINITY;
        let mut last = Timestamp::NEG_INFINITY;
        let start = tour.total() - suffix.len();
        for &(idx, pickup) in self.endpoints.iter() {
            let a = &tour[idx];
            let (arrival, departure) =
                if idx < start { (a.schedule.arrival, a.schedule.departure) } else { suffix[idx - start] };
            if pickup {
                first = first.min(departure);
            } else {
                last = last.max(arrival.max(a.place.time.start));
            }
        }
        if let Some((job, pickup, time)) = target
            && *job == self.job
        {
            if *pickup {
                first = first.min(*time);
            } else {
                last = last.max(*time);
            }
        }
        // With either endpoint missing (a partial insertion), the difference is negative infinity.
        last - first > self.limit
    }
}

impl MaxRideDurationConstraint {
    fn check_ride_duration(&self, route_ctx: &RouteContext, ctx: &ActivityContext) -> Option<ConstraintViolation> {
        let route = route_ctx.route();
        let tour = &route.tour;
        // A directly constructed context can be evaluated before its first state update.
        let fallback;
        let index = match route_ctx.state().get_ride_index() {
            Some(index) if !route_ctx.is_stale() && index.activity_count == tour.total() => index,
            _ => {
                fallback = RideIndex::new(tour);
                &fallback
            }
        };
        // Inserting one activity cannot create a complete limited ride on its own.
        if index.rides.is_empty() {
            return None;
        }

        let project = |previous, a| schedule_after(route, self.activity.as_ref(), self.transport.as_ref(), previous, a);
        let mut schedule = project((ctx.prev.place.location, ctx.prev.schedule.departure), ctx.target);
        let target = endpoint(ctx.target).map(|(job, pickup, _)| {
            let time = if pickup { schedule.departure } else { schedule.arrival.max(ctx.target.place.time.start) };
            (job, pickup, time)
        });

        // Project once per candidate. Every ride reads the unchanged prefix directly from the tour.
        let mut suffix = TinyVec::<[(Timestamp, Timestamp); 16]>::new();
        let mut location = ctx.target.place.location;
        for a in tour.all_activities().skip(ctx.index + 1) {
            schedule = project((location, schedule.departure), a);
            suffix.push((schedule.arrival, schedule.departure));
            location = a.place.location;
        }

        index
            .rides
            .iter()
            .any(|ride| ride.exceeds(tour, &suffix, target.as_ref()))
            .then_some(ConstraintViolation { code: self.code, stopped: false })
    }
}

pub(crate) fn is_pickup(single: &Single) -> bool {
    if let Some(demand) = single.dimens.get_job_demand::<ConfigurableLoad>() {
        return configurable_load_has_load(&demand.pickup.1);
    }
    if let Some(demand) = single.dimens.get_job_demand::<MultiDimLoad>() {
        return multi_dim_has_load(&demand.pickup.1);
    }
    single.dimens.get_job_demand::<SingleDimLoad>().is_some_and(|d| d.pickup.1.is_not_empty())
}

pub(super) fn is_delivery(single: &Single) -> bool {
    if let Some(demand) = single.dimens.get_job_demand::<ConfigurableLoad>() {
        return configurable_load_has_load(&demand.delivery.1);
    }
    if let Some(demand) = single.dimens.get_job_demand::<MultiDimLoad>() {
        return multi_dim_has_load(&demand.delivery.1);
    }
    single.dimens.get_job_demand::<SingleDimLoad>().is_some_and(|d| d.delivery.1.is_not_empty())
}

fn multi_dim_has_load(load: &MultiDimLoad) -> bool {
    load.size > 0 && load.load[..load.size].iter().any(|value| *value != 0)
}

fn configurable_load_has_load(load: &ConfigurableLoad) -> bool {
    load.size > 0 && load.load[..load.size].iter().any(|value| *value != 0)
}
