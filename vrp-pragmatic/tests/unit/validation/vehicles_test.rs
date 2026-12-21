use super::*;
use crate::format_time;
use crate::helpers::*;
use vrp_core::prelude::Float;

#[test]
fn can_detect_invalid_break_time() {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                shifts: vec![VehicleShift {
                    breaks: Some(vec![VehicleBreak::Optional {
                        time: VehicleOptionalBreakTime::TimeWindow(vec![]),
                        places: vec![VehicleOptionalBreakPlace { duration: 2.0, location: None, tag: None }],
                        policy: None,
                    }]),
                    ..create_default_vehicle_shift()
                }],
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e1303_vehicle_breaks_time_is_correct(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), Some("E1303".to_string()));
}

parameterized_test! {can_detect_zero_costs, (costs, expected), {
    can_detect_zero_costs_impl(costs, expected);
}}

can_detect_zero_costs! {
    case01: ((0.0001, 0.0001), None),
    case02: ((0., 0.0001), None),
    case03: ((0.0001, 0.), None),
    case04: ((0., 0.), Some("E1306".to_string())),
}

fn can_detect_zero_costs_impl(costs: (Float, Float), expected: Option<String>) {
    let (distance, time) = costs;
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                costs: VehicleCosts {
                    fixed: None,
                    distance,
                    time,
                    per_run: None,
                    per_passenger: None,
                    free_duration: None,
                },
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e1306_vehicle_has_no_zero_costs(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_handle_rescheduling_with_required_break, (latest, expected), {
    can_handle_rescheduling_with_required_break_impl(latest, expected);
}}

can_handle_rescheduling_with_required_break! {
    case01: (None, Some("E1307".to_string())),
    case02: (Some(1.), Some("E1307".to_string())),
    case03: (Some(0.), None),
}

fn can_handle_rescheduling_with_required_break_impl(latest: Option<Float>, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                shifts: vec![VehicleShift {
                    start: ShiftStart {
                        earliest: format_time(0.),
                        latest: latest.map(format_time),
                        location: (0., 0.).to_loc(),
                    },
                    breaks: Some(vec![VehicleBreak::Required {
                        time: VehicleRequiredBreakTime::OffsetTime { earliest: 10., latest: 10. },
                        duration: 2.,
                    }]),
                    ..create_default_vehicle_shift()
                }],
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result = check_e1307_vehicle_offset_break_rescheduling(&ValidationContext::new(
        &problem,
        None,
        &CoordIndex::new(&problem),
    ));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_handle_reload_resources, (resources, expected), {
    can_handle_reload_resources_impl(resources, expected);
}}

can_handle_reload_resources! {
    case01: (Some(vec!["r1"]), None),
    case02: (Some(vec!["r2"]), Some("E1308".to_string())),
    case03: (Some(vec!["r1", "r1"]), Some("E1308".to_string())),
}

fn can_handle_reload_resources_impl(resources: Option<Vec<&str>>, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                shifts: vec![VehicleShift {
                    reloads: Some(vec![VehicleReload {
                        resource_id: Some("r1".to_string()),
                        ..create_default_reload()
                    }]),
                    ..create_default_vehicle_shift()
                }],
                ..create_default_vehicle_type()
            }],
            resources: resources.map(|ids| {
                ids.iter().map(|id| VehicleResource::Reload { id: id.to_string(), capacity: vec![2] }).collect()
            }),
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e1308_vehicle_reload_resources(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_detect_missing_vehicle_ids, (vehicle_ids, expected), {
    can_detect_missing_vehicle_ids_impl(vehicle_ids, expected);
}}

can_detect_missing_vehicle_ids! {
    case01: (vec![vec!["v1"]], None),
    case02: (vec![vec!["v1", "v2"]], None),
    case03: (vec![vec![]], Some("E1305".to_string())),
    // a type contributing nothing is reported even when another type provides vehicles
    case04: (vec![vec!["v1"], vec![]], Some("E1305".to_string())),
}

fn can_detect_missing_vehicle_ids_impl(vehicle_ids: Vec<Vec<&str>>, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vehicle_ids
                .iter()
                .enumerate()
                .map(|(idx, ids)| VehicleType {
                    type_id: format!("type{idx}"),
                    vehicle_ids: ids.iter().map(|id| id.to_string()).collect(),
                    ..create_default_vehicle_type()
                })
                .collect(),
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e1305_vehicle_types_have_vehicle_ids(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_detect_fleet_without_vehicle_types, (has_vehicle_type, expected), {
    can_detect_fleet_without_vehicle_types_impl(has_vehicle_type, expected);
}}

can_detect_fleet_without_vehicle_types! {
    case01: (true, None),
    case02: (false, Some("E1309".to_string())),
}

fn can_detect_fleet_without_vehicle_types_impl(has_vehicle_type: bool, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: if has_vehicle_type { vec![create_default_vehicle_type()] } else { vec![] },
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e1309_fleet_has_vehicle_types(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_detect_too_many_capacity_configurations, (configurations, expected), {
    can_detect_too_many_capacity_configurations_impl(configurations, expected);
}}

can_detect_too_many_capacity_configurations! {
    case01: (8, None),
    case02: (9, Some("E9305".to_string())),
}

fn can_detect_too_many_capacity_configurations_impl(configurations: i32, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                capacity: None,
                capacity_configurations: Some(
                    (0..configurations)
                        .map(|seats| CapacityConfiguration { name: None, capacities: vec![seats, 1] })
                        .collect(),
                ),
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e9305_capacity_configurations_count(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_detect_invalid_per_run_cost, (per_run, expected), {
    can_detect_invalid_per_run_cost_impl(per_run, expected);
}}

can_detect_invalid_per_run_cost! {
    case01: (None, None),
    case02: (Some(0.), None),
    case03: (Some(25.), None),
    case04: (Some(-1.), Some("E9306".to_string())),
    case05: (Some(Float::NAN), Some("E9306".to_string())),
    case06: (Some(Float::INFINITY), Some("E9306".to_string())),
}

fn can_detect_invalid_per_run_cost_impl(per_run: Option<Float>, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                costs: VehicleCosts { per_run, ..create_default_vehicle_costs() },
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result = check_e9306_vehicle_per_run_cost(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_detect_stop_duration_on_shift_places, (required_stop, via, station, expected), {
    can_detect_stop_duration_on_shift_places_impl(required_stop, via, station, expected);
}}

can_detect_stop_duration_on_shift_places! {
    case01_none: (None, None, None, None),
    case02_required_stop: (Some(30.), None, None, Some("E9307".to_string())),
    case03_via: (None, Some(30.), None, Some("E9307".to_string())),
    case04_recharge_station: (None, None, Some(30.), Some("E9307".to_string())),
    case05_zero: (Some(0.), Some(0.), Some(0.), None),
    case06_negative: (None, Some(-1.), None, Some("E9307".to_string())),
}

fn can_detect_stop_duration_on_shift_places_impl(
    required_stop: Option<Float>,
    via: Option<Float>,
    station: Option<Float>,
    expected: Option<String>,
) {
    let place = |stop_duration: Option<Float>| JobPlace { stop_duration, ..create_job_place((5., 0.), None) };
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                shifts: vec![VehicleShift {
                    required_stops: Some(vec![place(required_stop)]),
                    via: Some(vec![place(via)]),
                    recharges: Some(VehicleRecharges { max_distance: 100., stations: vec![place(station)] }),
                    ..create_default_vehicle_shift()
                }],
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e9307_shift_place_stop_duration(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_detect_invalid_per_passenger_cost, (per_passenger, expected), {
    can_detect_invalid_per_passenger_cost_impl(per_passenger, expected);
}}

can_detect_invalid_per_passenger_cost! {
    case01: (None, None),
    case02: (Some(0.), None),
    case03: (Some(25.), None),
    case04: (Some(-1.), Some("E9308".to_string())),
    case05: (Some(Float::NAN), Some("E9308".to_string())),
    case06: (Some(Float::INFINITY), Some("E9308".to_string())),
}

fn can_detect_invalid_per_passenger_cost_impl(per_passenger: Option<Float>, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                costs: VehicleCosts { per_passenger, ..create_default_vehicle_costs() },
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result =
        check_e9308_vehicle_per_passenger_cost(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}

parameterized_test! {can_detect_invalid_free_duration, (free_duration, expected), {
    can_detect_invalid_free_duration_impl(free_duration, expected);
}}

can_detect_invalid_free_duration! {
    case01: (None, None),
    case02: (Some(0.), None),
    case03: (Some(3600.), None),
    case04: (Some(-1.), Some("E9309".to_string())),
    case05: (Some(Float::NAN), Some("E9309".to_string())),
    case06: (Some(Float::INFINITY), Some("E9309".to_string())),
}

fn can_detect_invalid_free_duration_impl(free_duration: Option<Float>, expected: Option<String>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                costs: VehicleCosts { free_duration, ..create_default_vehicle_costs() },
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let result = check_e9309_vehicle_free_duration(&ValidationContext::new(&problem, None, &CoordIndex::new(&problem)));

    assert_eq!(result.err().map(|err| err.code), expected);
}
