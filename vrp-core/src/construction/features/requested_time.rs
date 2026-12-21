//! Provides a feature to minimize deviation from requested service times.

#[cfg(test)]
#[path = "../../../tests/unit/construction/features/requested_time_test.rs"]
mod requested_time_test;

use super::*;
use crate::construction::enablers::estimate_schedule_delta;
use crate::models::problem::TransportCost;
use crate::models::solution::Activity;
use std::collections::HashMap;
use std::sync::Arc;

/// Stores requested times for each place index in a job.
/// Key is the place index, value is the requested service-start timestamp.
pub type RequestedTimes = HashMap<usize, Timestamp>;

custom_dimension!(pub JobRequestedTimes typeof RequestedTimes);

/// Penalty configuration for requested time deviations.
#[derive(Clone, Debug)]
pub struct RequestedTimePenalty {
    /// Penalty per second for starting service early (before requested time).
    pub early_penalty_per_second: Cost,
    /// Penalty per second for starting service late (after requested time).
    pub late_penalty_per_second: Cost,
}

impl Default for RequestedTimePenalty {
    fn default() -> Self {
        Self {
            // Default: 1.0 penalty per minute = 1/60 per second
            early_penalty_per_second: 1.0 / 60.0,
            late_penalty_per_second: 1.0 / 60.0,
        }
    }
}

impl RequestedTimePenalty {
    /// Creates a new penalty configuration with penalties specified per minute.
    pub fn new(early_penalty_per_minute: Cost, late_penalty_per_minute: Cost) -> Self {
        Self {
            early_penalty_per_second: early_penalty_per_minute / 60.0,
            late_penalty_per_second: late_penalty_per_minute / 60.0,
        }
    }

    /// Calculates the penalty for a given deviation from requested time.
    fn calculate_penalty(&self, service_start: Timestamp, requested: Timestamp) -> Cost {
        if service_start < requested {
            // Early service
            (requested - service_start) * self.early_penalty_per_second
        } else {
            // Late service (or on time = 0 penalty)
            (service_start - requested) * self.late_penalty_per_second
        }
    }
}

/// Creates a feature that minimizes deviation from requested service-start times.
///
/// Jobs with requested times specified (via `JobRequestedTimes` dimension) will be
/// penalized based on how far the actual service start deviates from the requested time.
pub fn create_requested_time_feature(
    name: &str,
    penalty: RequestedTimePenalty,
    transport: Arc<dyn TransportCost>,
) -> GenericResult<Feature> {
    create_requested_time_feature_with_activity(name, penalty, transport, Arc::new(SimpleActivityCost::default()))
}

/// Creates a requested-time objective that projects departures with the route's activity costs.
pub fn create_requested_time_feature_with_activity(
    name: &str,
    penalty: RequestedTimePenalty,
    transport: Arc<dyn TransportCost>,
    activity: Arc<dyn ActivityCost>,
) -> GenericResult<Feature> {
    FeatureBuilder::default()
        .with_name(name)
        .with_objective(RequestedTimeObjective { penalty: Arc::new(penalty), transport, activity })
        .build()
}

struct RequestedTimeObjective {
    penalty: Arc<RequestedTimePenalty>,
    activity: Arc<dyn ActivityCost>,
    transport: Arc<dyn TransportCost>,
}

impl FeatureObjective for RequestedTimeObjective {
    fn fitness(&self, solution: &InsertionContext) -> Cost {
        solution
            .solution
            .routes
            .iter()
            .flat_map(|route_ctx| {
                route_ctx
                    .route()
                    .tour
                    .all_activities()
                    .map(|activity| self.penalty_at_arrival(activity, activity.schedule.arrival))
            })
            .sum()
    }

    fn estimate(&self, move_ctx: &MoveContext<'_>) -> Cost {
        let MoveContext::Activity { route_ctx, activity_ctx, .. } = move_ctx else { return 0. };
        estimate_schedule_delta(
            route_ctx.route(),
            activity_ctx,
            self.activity.as_ref(),
            self.transport.as_ref(),
            |a, arrival| self.penalty_at_arrival(a, arrival),
        )
    }
}

impl RequestedTimeObjective {
    fn penalty_at_arrival(&self, activity: &Activity, arrival: Timestamp) -> Cost {
        let Some(requested) = activity
            .job
            .as_ref()
            .and_then(|single| single.dimens.get_job_requested_times())
            .and_then(|times| times.get(&activity.place.idx))
        else {
            return 0.;
        };
        self.penalty.calculate_penalty(arrival.max(activity.place.time.start), *requested)
    }
}
