use crate::format::CapacityLayoutNamesDimension;
use crate::format::problem::*;
use crate::helpers::*;
use std::collections::HashSet;
use std::iter::FromIterator;
use std::sync::Arc;
use vrp_core::construction::features::{
    JobDemandDimension, JobRequestedTimesDimension, JobSkillsDimension, VehicleSkillsDimension,
};
use vrp_core::models::common::*;
use vrp_core::models::problem::{JobIdDimension, Jobs, Multi, Place, Single, VehicleIdDimension};

fn get_job(index: usize, jobs: &Jobs) -> vrp_core::models::problem::Job {
    jobs.all().get(index).unwrap().clone()
}

fn get_single_job(index: usize, jobs: &Jobs) -> Arc<Single> {
    get_job(index, jobs).to_single().clone()
}

fn get_multi_job(index: usize, jobs: &Jobs) -> Arc<Multi> {
    get_job(index, jobs).to_multi().clone()
}

fn get_single_place(single: &Single) -> &Place {
    single.places.first().unwrap()
}

fn assert_time_window(tw: &TimeWindow, expected: &(Float, Float)) {
    assert_eq!(tw.start, expected.0);
    assert_eq!(tw.end, expected.1);
}

fn assert_time_spans(tws: &[TimeSpan], expected: Vec<(Float, Float)>) {
    assert_eq!(tws.len(), expected.len());
    (0..tws.len()).for_each(|index| {
        assert_time_window(&tws.get(index).and_then(|tw| tw.as_time_window()).unwrap(), expected.get(index).unwrap());
    });
}

fn assert_demand(demand: &Demand<MultiDimLoad>, expected: &Demand<MultiDimLoad>) {
    assert_eq!(demand.pickup.0.as_vec(), expected.pickup.0.as_vec());
    assert_eq!(demand.pickup.1.as_vec(), expected.pickup.1.as_vec());
    assert_eq!(demand.delivery.0.as_vec(), expected.delivery.0.as_vec());
    assert_eq!(demand.delivery.1.as_vec(), expected.delivery.1.as_vec());
}

fn assert_job_skills(dimens: &Dimensions, expected: Option<Vec<String>>) {
    let skills = dimens.get_job_skills();
    if let Some(expected) = expected {
        let expected = HashSet::from_iter(expected.iter().cloned());
        assert_eq!(skills.unwrap().all_of, Some(expected));
    } else {
        assert!(skills.is_none());
    }
}

fn assert_vehicle_skills(dimens: &Dimensions, expected: Option<Vec<String>>) {
    let skills = dimens.get_vehicle_skills();
    if let Some(expected) = expected {
        let expected = HashSet::from_iter(expected.iter().cloned());
        assert_eq!(skills.unwrap().clone(), expected);
    } else {
        assert!(skills.is_none());
    }
}

#[test]
fn can_read_complex_problem() {
    let problem = Problem {
        plan: Plan {
            jobs: vec![
                Job {
                    deliveries: Some(vec![JobTask {
                        places: vec![JobPlace {
                            times: Some(vec![
                                vec!["1970-01-01T00:00:00Z".to_string(), "1970-01-01T00:01:40Z".to_string()],
                                vec!["1970-01-01T00:01:50Z".to_string(), "1970-01-01T00:02:00Z".to_string()],
                            ]),
                            location: (52.48325, 13.4436).to_loc(),
                            duration: 100.0,
                            tag: Some("my_delivery".to_string()),
                            requested_time: None,
                            curb_side: None,
                            stop_duration: None,
                        }],
                        demand: Some(vec![0, 1]),
                        named_demand: None,
                        order: None,
                        outside_ride_limit: None,
                    }]),
                    skills: Some(all_of_skills(vec!["unique".to_string()])),
                    ..create_job("delivery_job")
                },
                Job {
                    pickups: Some(vec![JobTask {
                        places: vec![JobPlace {
                            times: Some(vec![vec![
                                "1970-01-01T00:00:10Z".to_string(),
                                "1970-01-01T00:00:30Z".to_string(),
                            ]]),
                            location: (52.48300, 13.4420).to_loc(),
                            duration: 110.0,
                            tag: None,
                            requested_time: None,
                            curb_side: None,
                            stop_duration: None,
                        }],
                        demand: Some(vec![2]),
                        named_demand: None,
                        order: None,
                        outside_ride_limit: None,
                    }]),
                    deliveries: Some(vec![JobTask {
                        places: vec![JobPlace {
                            times: Some(vec![vec![
                                "1970-01-01T00:00:50Z".to_string(),
                                "1970-01-01T00:01:00Z".to_string(),
                            ]]),
                            location: (52.48325, 13.4436).to_loc(),
                            duration: 120.0,
                            tag: None,
                            requested_time: None,
                            curb_side: None,
                            stop_duration: None,
                        }],
                        demand: Some(vec![2]),
                        named_demand: None,
                        order: None,
                        outside_ride_limit: None,
                    }]),
                    ..create_job("pickup_delivery_job")
                },
                Job {
                    pickups: Some(vec![JobTask {
                        places: vec![JobPlace {
                            times: Some(vec![vec![
                                "1970-01-01T00:00:10Z".to_string(),
                                "1970-01-01T00:01:10Z".to_string(),
                            ]]),
                            location: (52.48321, 13.4438).to_loc(),
                            duration: 90.0,
                            tag: None,
                            requested_time: None,
                            curb_side: None,
                            stop_duration: None,
                        }],
                        demand: Some(vec![3]),
                        named_demand: None,
                        order: None,
                        outside_ride_limit: None,
                    }]),
                    skills: Some(all_of_skills(vec!["unique2".to_string()])),
                    ..create_job("pickup_job")
                },
            ],
            ..create_empty_plan()
        },
        fleet: Fleet {
            vehicles: vec![VehicleType {
                type_id: "my_vehicle".to_string(),
                vehicle_ids: vec!["my_vehicle_1".to_string(), "my_vehicle_2".to_string()],
                profile: create_default_vehicle_profile(),
                costs: VehicleCosts {
                    fixed: Some(100.),
                    distance: 1.,
                    time: 2.,
                    per_run: None,
                    per_passenger: None,
                    free_duration: None,
                },
                shifts: vec![VehicleShift {
                    start: ShiftStart {
                        earliest: "1970-01-01T00:00:00Z".to_string(),
                        latest: None,
                        location: (52.4862, 13.45148).to_loc(),
                    },
                    end: Some(ShiftEnd {
                        earliest: None,
                        latest: "1970-01-01T00:01:40Z".to_string(),
                        location: (52.4862, 13.45148).to_loc(),
                    }),
                    breaks: Some(vec![VehicleBreak::Optional {
                        time: VehicleOptionalBreakTime::TimeWindow(vec![
                            "1970-01-01T00:00:10Z".to_string(),
                            "1970-01-01T00:01:20Z".to_string(),
                        ]),
                        places: vec![VehicleOptionalBreakPlace {
                            duration: 100.0,
                            location: Some((52.48315, 13.4330).to_loc()),
                            tag: None,
                        }],
                        policy: None,
                    }]),
                    reloads: None,
                    recharges: None,
                    required_stops: None,
                    via: None,
                }],
                capacity: Some(vec![10, 1]),
                capacity_configurations: None,
                skills: Some(vec!["unique1".to_string(), "unique2".to_string()]),
                limits: Some(VehicleLimits { max_distance: Some(123.1), max_duration: Some(100.), tour_size: Some(3) }),
                lifo_tags: None,
                sharing: None,
            }],
            ..create_default_fleet()
        },
        objectives: None,
        ferry_crossings: None,
    };
    let matrix = Matrix {
        profile: Some("car".to_owned()),
        timestamp: None,
        travel_times: vec![1; 25],
        distances: vec![2; 25],
        error_codes: None,
        opposite_side_arrivals: None,
        duration_offsets: None,
    };

    let problem = (problem, vec![matrix]).read_pragmatic().ok().unwrap();

    assert_eq!(problem.jobs.all().len(), 3 + 2);

    // delivery
    let job = get_single_job(0, problem.jobs.as_ref());
    let place = get_single_place(job.as_ref());
    assert_eq!(job.dimens.get_job_id().unwrap(), "delivery_job");
    assert_eq!(place.duration, 100.);
    assert_eq!(place.location.unwrap(), 0);
    assert_demand(
        job.dimens.get_job_demand().expect("cannot get demand"),
        &Demand {
            pickup: (MultiDimLoad::default(), MultiDimLoad::default()),
            delivery: (MultiDimLoad::new(vec![0, 1]), MultiDimLoad::default()),
        },
    );
    assert_time_spans(&place.times, vec![(0., 100.), (110., 120.)]);
    assert_job_skills(&job.dimens, Some(vec!["unique".to_string()]));

    // shipment
    let job = get_multi_job(1, problem.jobs.as_ref());
    assert_eq!(job.dimens.get_job_id().unwrap(), "pickup_delivery_job");
    assert_job_skills(&job.dimens, None);

    let pickup = job.jobs.first().unwrap().clone();
    let place = get_single_place(pickup.as_ref());
    assert_eq!(place.duration, 110.);
    assert_eq!(place.location.unwrap(), 1);
    assert_demand(pickup.dimens.get_job_demand().unwrap(), &single_demand_as_multi((0, 2), (0, 0)));
    assert_time_spans(&place.times, vec![(10., 30.)]);

    let delivery = job.jobs.last().unwrap().clone();
    let place = get_single_place(delivery.as_ref());
    assert_eq!(place.duration, 120.);
    assert_eq!(place.location.unwrap(), 0);
    assert_demand(delivery.dimens.get_job_demand().unwrap(), &single_demand_as_multi((0, 0), (0, 2)));
    assert_time_spans(&place.times, vec![(50., 60.)]);

    // pickup
    let job = get_single_job(2, problem.jobs.as_ref());
    let place = get_single_place(job.as_ref());
    assert_eq!(job.dimens.get_job_id().unwrap(), "pickup_job");
    assert_eq!(place.duration, 90.);
    assert_eq!(place.location.unwrap(), 2);
    assert_demand(job.dimens.get_job_demand().unwrap(), &single_demand_as_multi((3, 0), (0, 0)));
    assert_time_spans(&place.times, vec![(10., 70.)]);
    assert_job_skills(&job.dimens, Some(vec!["unique2".to_string()]));

    // fleet
    assert_eq!(problem.fleet.profiles.len(), 1);
    assert_eq!(problem.fleet.drivers.len(), 1);
    assert_eq!(problem.fleet.vehicles.len(), 2);

    (1..3).for_each(|index| {
        let vehicle = problem.fleet.vehicles.get(index - 1).unwrap();
        assert_eq!(*vehicle.dimens.get_vehicle_id().unwrap(), format!("my_vehicle_{index}"));
        assert_eq!(vehicle.profile.index, 0);
        assert_eq!(vehicle.profile.scale, 1.);
        assert_eq!(vehicle.costs.fixed, 100.0);
        assert_eq!(vehicle.costs.per_distance, 1.0);
        assert_eq!(vehicle.costs.per_driving_time, 2.0);
        assert_eq!(vehicle.costs.per_waiting_time, 2.0);
        assert_eq!(vehicle.costs.per_service_time, 2.0);

        assert_eq!(vehicle.details.len(), 1);
        let detail = vehicle.details.first().unwrap();
        assert_eq!(detail.start.as_ref().unwrap().location, 3);
        assert_eq!(detail.end.as_ref().unwrap().location, 3);
        assert_time_window(
            &TimeWindow::new(
                detail.start.as_ref().unwrap().time.earliest.unwrap(),
                detail.end.as_ref().unwrap().time.latest.unwrap(),
            ),
            &(0., 100.),
        );
        assert_vehicle_skills(&vehicle.dimens, Some(vec!["unique1".to_string(), "unique2".to_string()]));
    });
}

#[test]
fn can_read_requested_times_with_configurable_capacity() {
    let problem = Problem {
        plan: Plan {
            jobs: vec![Job {
                pickups: Some(vec![JobTask {
                    places: vec![JobPlace {
                        location: (1., 0.).to_loc(),
                        duration: 60.,
                        times: None,
                        tag: Some("pickup".to_string()),
                        requested_time: Some("1970-01-01T00:00:10Z".to_string()),
                        curb_side: None,
                        stop_duration: None,
                    }],
                    demand: Some(vec![0, 1]),
                    named_demand: None,
                    order: None,
                    outside_ride_limit: None,
                }]),
                deliveries: Some(vec![JobTask {
                    places: vec![JobPlace {
                        location: (2., 0.).to_loc(),
                        duration: 60.,
                        times: None,
                        tag: Some("delivery".to_string()),
                        requested_time: Some("1970-01-01T00:00:30Z".to_string()),
                        curb_side: None,
                        stop_duration: None,
                    }],
                    demand: Some(vec![0, 1]),
                    named_demand: None,
                    order: None,
                    outside_ride_limit: None,
                }]),
                ..create_job("wheelchair_trip")
            }],
            ..create_empty_plan()
        },
        fleet: Fleet {
            vehicles: vec![VehicleType {
                capacity: None,
                capacity_configurations: Some(vec![CapacityConfiguration {
                    name: Some("wheelchair".to_string()),
                    capacities: vec![4, 1],
                }]),
                ..create_default_vehicle("accessible_vehicle")
            }],
            capacity_dimensions: Some(vec!["seated".to_string(), "wheelchair".to_string()]),
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };
    let matrix = create_matrix_from_problem(&problem);

    let core_problem = (problem, vec![matrix]).read_pragmatic().unwrap();
    let trip = get_multi_job(0, core_problem.jobs.as_ref());
    let pickup = trip.jobs.first().unwrap();
    let delivery = trip.jobs.last().unwrap();

    assert_eq!(pickup.dimens.get_job_requested_times().unwrap().get(&0), Some(&10.));
    assert_eq!(delivery.dimens.get_job_requested_times().unwrap().get(&0), Some(&30.));
}

#[test]
fn can_deserialize_minimal_problem_and_matrix() {
    let problem = (SIMPLE_PROBLEM.to_string(), vec![SIMPLE_MATRIX.to_string()]).read_pragmatic().ok().unwrap();

    assert_eq!(problem.fleet.vehicles.len(), 1);
    assert_eq!(problem.jobs.all().len(), 2);
    assert!(problem.locks.is_empty());

    let detail = problem.fleet.vehicles.first().unwrap().details.first().unwrap();
    assert_time_window(
        &TimeWindow::new(
            detail.start.as_ref().unwrap().time.earliest.unwrap(),
            detail.end.as_ref().unwrap().time.latest.unwrap(),
        ),
        &(1562230800., 1562263200.),
    );
}

#[test]
fn can_create_approximation_matrices() {
    let problem = Problem {
        plan: Plan {
            jobs: vec![
                create_delivery_job("job1", (52.52599, 13.45413)),
                create_delivery_job("job2", (52.5165, 13.3808)),
            ],
            ..create_empty_plan()
        },
        fleet: Fleet {
            vehicles: vec![],
            profiles: vec![
                MatrixProfile { name: "car1".to_string(), speed: Some(8.) },
                MatrixProfile { name: "car2".to_string(), speed: Some(10.) },
                MatrixProfile { name: "car3".to_string(), speed: Some(5.) },
                MatrixProfile { name: "car4".to_string(), speed: None },
            ],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let matrices = create_approx_matrices(&problem);
    assert_eq!(matrices.len(), 4);

    for &(profile, duration) in &[("car1", 635), ("car2", 508), ("car3", 1016), ("car4", 508)] {
        let matrix = matrices.iter().find(|m| m.profile.as_ref().unwrap().as_str() == profile).unwrap();

        assert!(matrix.error_codes.is_none());
        assert!(matrix.timestamp.is_none());

        assert_eq!(matrix.distances, &[0, 5078, 5078, 0]);
        assert_eq!(matrix.travel_times, &[0, duration, duration, 0]);
    }
}

#[test]
fn can_read_capacity_layout_names_only_for_vehicle_types_with_configurations() {
    let problem = Problem {
        plan: Plan {
            jobs: vec![create_pickup_delivery_job_with_params(
                "job1",
                vec![1, 0],
                ((1., 0.), 60., vec![]),
                ((2., 0.), 60., vec![]),
            )],
            ..create_empty_plan()
        },
        fleet: Fleet {
            vehicles: vec![
                VehicleType {
                    capacity: None,
                    capacity_configurations: Some(vec![
                        CapacityConfiguration { name: Some("all_seated".to_string()), capacities: vec![8, 0] },
                        CapacityConfiguration { name: None, capacities: vec![4, 1] },
                    ]),
                    ..create_vehicle_with_capacity("minibus", vec![])
                },
                create_vehicle_with_capacity("car", vec![2, 0]),
            ],
            capacity_dimensions: Some(vec!["seated".to_string(), "wheelchair".to_string()]),
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };
    let matrix = create_matrix_from_problem(&problem);

    let core_problem = (problem, vec![matrix]).read_pragmatic().unwrap();

    let get_names = |vehicle_id: &str| {
        core_problem
            .fleet
            .vehicles
            .iter()
            .find(|vehicle| vehicle.dimens.get_vehicle_id().is_some_and(|id| id == vehicle_id))
            .expect("vehicle should exist")
            .dimens
            .get_capacity_layout_names()
            .cloned()
    };
    assert_eq!(get_names("minibus_1"), Some(vec![Some("all_seated".to_string()), None]));
    assert_eq!(get_names("car_1"), None);
}

#[test]
fn job_duration_counts_from_pickup_departure_to_delivery_arrival() {
    use vrp_core::construction::heuristics::*;
    use vrp_core::prelude::Environment;

    let problem = Problem {
        plan: Plan {
            jobs: vec![create_pickup_delivery_job_with_params(
                "trip",
                vec![1],
                ((5., 0.), 60., vec![]),
                ((15., 0.), 20., vec![(100, 200)]),
            )],
            ..create_empty_plan()
        },
        fleet: create_default_fleet(),
        objectives: Some(
            serde_json::from_str(r#"[{"type":"minimize-job-duration"},{"type":"minimize-cost"}]"#).unwrap(),
        ),
        ..create_empty_problem()
    };
    let matrix = create_matrix_from_problem(&problem);
    let problem = Arc::new((problem, vec![matrix]).read_pragmatic().unwrap());
    let mut ctx = InsertionContext::new(problem.clone(), Arc::new(Environment::default()));
    let job = get_job(0, &problem.jobs);
    let eval = EvaluationContext {
        goal: &problem.goal,
        job: &job,
        leg_selection: &LegSelection::Exhaustive,
        result_selector: &BestResultSelector::default(),
    };
    let route = ctx.solution.registry.next_route().next().unwrap();
    let result =
        eval_job_insertion_in_route(&ctx, &eval, route, InsertionPosition::Any, InsertionResult::make_failure());
    let success: InsertionSuccess = result.try_into().unwrap();
    assert_eq!(success.cost[0], 10.);
    apply_insertion_success(&mut ctx, success);
    assert_eq!(problem.goal.fitness(&ctx).next(), Some(10.));
}
