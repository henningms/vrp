use super::*;
use crate::construction::enablers::*;
use crate::helpers::models::problem::*;
use crate::helpers::models::solution::*;
use crate::models::common::TimeInterval;
use crate::models::problem::{SimpleActivityCost, VehicleDetail, VehiclePlace};
use rosomaxa::prelude::Float;

fn vehicle_with(free_duration: Option<Float>) -> Vehicle {
    let mut vehicle = TestVehicleBuilder::default();
    if let Some(free_duration) = free_duration {
        vehicle.dimens_mut().set_vehicle_free_duration(free_duration);
    }

    vehicle.build()
}

parameterized_test! {can_get_paid_duration, (free_duration, duration, expected), {
    can_get_paid_duration_impl(free_duration, duration, expected);
}}

can_get_paid_duration! {
    case01_without_free_duration: (None, 100., 100.),
    case02_below: (Some(60.), 40., 0.),
    case03_at_threshold: (Some(60.), 60., 0.),
    case04_above: (Some(60.), 100., 40.),
}

fn can_get_paid_duration_impl(free_duration: Option<Float>, duration: Float, expected: Float) {
    assert_eq!(get_paid_duration(&vehicle_with(free_duration), duration), expected);
}

parameterized_test! {can_estimate_paid_duration_change, (tour_duration, change, expected), {
    assert_eq!(estimate_paid_duration_change(60., tour_duration, change), expected);
}}

can_estimate_paid_duration_change! {
    case01_stays_below: (20., 30., 0.),
    case02_reaches_threshold: (20., 40., 0.),
    case03_goes_past_threshold: (20., 50., 10.),
    case04_starts_above: (70., 30., 30.),
    case05_shrinks_above: (100., -10., -10.),
    case06_shrinks_past_threshold: (70., -30., -10.),
    case07_shrinks_below: (50., -10., 0.),
}

parameterized_test! {can_cache_departure_slack, (free_duration, limit_duration, start_latest, expected), {
    can_cache_departure_slack_impl(free_duration, limit_duration, start_latest, expected);
}}

can_cache_departure_slack! {
    case01_neither: (None, None, None, false),
    case02_free_duration: (Some(60.), None, None, true),
    case03_duration_limit: (None, Some(100.), None, true),
    case04_duration_limit_with_fixed_start: (None, Some(100.), Some(0.), false),
}

fn can_cache_departure_slack_impl(
    free_duration: Option<Float>,
    limit_duration: Option<Duration>,
    start_latest: Option<Timestamp>,
    expected: bool,
) {
    let mut route_ctx = create_route_with_waiting(free_duration, start_latest);
    if let Some(limit_duration) = limit_duration {
        route_ctx.state_mut().set_limit_duration(limit_duration);
    }

    update_route_schedule(&mut route_ctx, &SimpleActivityCost::default(), &TestTransportCost::default());

    let slack = route_ctx.state().get_departure_slack();
    assert_eq!(slack.is_some(), expected);
    if let Some(slack) = slack {
        assert!(slack.is_valid_for(route_ctx.route()));
        assert_eq!(slack.removable, 40.);
    }
}

/// Leaves location 0 at 0 for a job at 10 which opens at 50, so the tour waits 40 there.
fn create_route_with_waiting(free_duration: Option<Float>, start_latest: Option<Timestamp>) -> RouteContext {
    let mut vehicle = TestVehicleBuilder::default();
    vehicle.id("v1").details(vec![VehicleDetail {
        start: Some(VehiclePlace { location: 0, time: TimeInterval { earliest: Some(0.), latest: start_latest } }),
        ..test_vehicle_detail()
    }]);
    if let Some(free_duration) = free_duration {
        vehicle.dimens_mut().set_vehicle_free_duration(free_duration);
    }
    let fleet = FleetBuilder::default().add_driver(test_driver()).add_vehicle(vehicle.build()).build();

    RouteContextBuilder::default()
        .with_route(
            RouteBuilder::default()
                .with_vehicle(&fleet, "v1")
                .add_activity(ActivityBuilder::with_location_and_tw(10, TimeWindow::new(50., 100.)).build())
                .build(),
        )
        .build()
}
