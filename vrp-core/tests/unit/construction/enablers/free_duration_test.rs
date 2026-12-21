use super::*;
use crate::helpers::models::problem::TestVehicleBuilder;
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
