//! Scores the shortfall between the requested delivery margin and the remaining time window.
#[cfg(test)]
#[path = "../../../tests/unit/construction/features/delivery_margin_test.rs"]
mod delivery_margin_test;

use super::*;
use crate::construction::enablers::estimate_schedule_delta;
use crate::models::solution::Activity;

/// Creates a soft objective measured in seconds of missing margin per rider delivery.
pub fn create_delivery_margin_feature(
    name: &str,
    target_margin: Duration,
    transport: Arc<dyn TransportCost>,
    activity: Arc<dyn ActivityCost>,
) -> GenericResult<Feature> {
    if !target_margin.is_finite() || target_margin < 0. {
        return Err("delivery target margin must be a finite nonnegative duration in seconds".into());
    }
    FeatureBuilder::default()
        .with_name(name)
        .with_objective(DeliveryMargin { target_margin, transport, activity })
        .build()
}

struct DeliveryMargin {
    target_margin: Duration,
    transport: Arc<dyn TransportCost>,
    activity: Arc<dyn ActivityCost>,
}

impl DeliveryMargin {
    fn shortfall(&self, a: &Activity, arrival: Timestamp) -> Cost {
        let Some(single) = &a.job else { return 0. };
        if !Multi::is_child(single)
            || single.dimens.get_job_outside_ride_limit().copied().unwrap_or(false)
            || !super::ride_duration::is_delivery(single)
        {
            return 0.;
        }
        let service_start = arrival.max(a.place.time.start);
        (self.target_margin - (a.place.time.end - service_start)).max(0.)
    }
}

impl FeatureObjective for DeliveryMargin {
    fn fitness(&self, solution: &InsertionContext) -> Cost {
        solution
            .solution
            .routes
            .iter()
            .flat_map(|rc| rc.route().tour.all_activities())
            .map(|a| self.shortfall(a, a.schedule.arrival))
            .sum()
    }

    fn estimate(&self, move_ctx: &MoveContext<'_>) -> Cost {
        let MoveContext::Activity { route_ctx, activity_ctx, .. } = move_ctx else { return 0. };
        estimate_schedule_delta(
            route_ctx.route(),
            activity_ctx,
            self.activity.as_ref(),
            self.transport.as_ref(),
            |a, arrival| self.shortfall(a, arrival),
        )
    }
}
