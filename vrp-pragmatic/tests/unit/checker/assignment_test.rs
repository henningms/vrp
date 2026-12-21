use super::*;
use crate::helpers::*;
use vrp_core::models::examples::create_example_problem;

parameterized_test! {check_vehicles, (known_ids, tours, expected_result), {
    check_vehicles_impl(known_ids, tours, expected_result);
}}

check_vehicles! {
    case_01: (vec!["vehicle_1"], vec![("vehicle_1", 0)], Ok(())),
    case_02: (vec!["vehicle_1"], vec![("vehicle_2", 0)], Err(())),
    case_03: (vec!["vehicle_1"], vec![("vehicle_1", 0), ("vehicle_1", 1)], Ok(())),
    case_04: (vec!["vehicle_1"], vec![("vehicle_1", 0), ("vehicle_1", 0)], Err(())),
}

fn check_vehicles_impl(known_ids: Vec<&str>, tours: Vec<(&str, usize)>, expected_result: Result<(), ()>) {
    let problem = Problem {
        fleet: Fleet {
            vehicles: vec![VehicleType {
                vehicle_ids: known_ids.into_iter().map(|id| id.to_string()).collect(),
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };
    let solution = Solution {
        tours: tours
            .into_iter()
            .map(|(id, shift_index)| Tour {
                vehicle_id: id.to_string(),
                type_id: "my_vehicle".to_string(),
                shift_index,
                capacity_layouts: None,
                stops: vec![],
                statistic: Statistic::default(),
            })
            .collect(),
        ..SolutionBuilder::default().build()
    };
    let ctx = CheckerContext::new(create_example_problem(), problem, None, solution).unwrap();

    let result = check_vehicles(&ctx);

    assert_eq!(result.map_err(|_| ()), expected_result);
}

parameterized_test! {check_jobs, (jobs, tours, unassigned, expected_result), {
    check_jobs_impl(jobs, tours, unassigned, expected_result);
}}

check_jobs! {
    case_01: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![("my_vehicle_1", 0, vec![("job1", "pickup"), ("job1", "delivery")])],
        vec![],
        Ok(())
    ),
    case_02: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![
            ("my_vehicle_1", 0, vec![("job1", "pickup")]),
            ("my_vehicle_2", 0, vec![("job1", "delivery")])
        ],
        vec![],
        Err("job served in multiple tours: 'job1'".into())
    ),
    case_03: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![("my_vehicle_1", 0, vec![("job1", "pickup")])],
        vec![],
        Err("not all tasks served for 'job1', expected: 2, assigned: 1".into())
    ),
    case_04: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![("my_vehicle_1", 0, vec![("job1", "delivery"), ("job1", "pickup")])],
        vec![],
        Err("found pickup after delivery for 'job1'".into())
    ),
    case_05: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![],
        vec!["job1"],
        Ok(())
    ),
    case_06: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![],
        vec!["job1", "job1"],
        Err("duplicated job ids in the list of unassigned jobs".into())
    ),
    case_07: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![],
        vec!["job2"],
        Err("unknown job id in the list of unassigned jobs: 'job2'".into())
    ),
    case_08: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![],
        vec!["job1", "vehicle_break"],
        Ok(())
    ),
    case_09: (
        vec![("job1", vec!["pickup", "delivery"])],
        vec![("my_vehicle_1", 0, vec![("job1", "pickup"), ("job1", "delivery")])],
        vec!["job1"],
        Err("job present as assigned and unassigned: 'job1'".into())
    ),
     case_10: (
        vec![("job1", vec!["pickup"])],
        vec![("my_vehicle_1", 0, vec![("job1", "pickup")])],
        vec![],
        Ok(())
    ),
}

#[allow(clippy::type_complexity)]
fn check_jobs_impl(
    jobs: Vec<(&str, Vec<&str>)>,
    tours: Vec<(&str, usize, Vec<(&str, &str)>)>,
    unassigned: Vec<&str>,
    expected_result: Result<(), GenericError>,
) {
    let create_tasks = |tgt: &str, tasks: &Vec<&str>| {
        (1..)
            .zip(tasks.iter())
            .filter(|(_, t)| **t == tgt)
            .map(|(idx, _)| JobTask {
                places: vec![JobPlace {
                    location: Location::Coordinate { lat: 0.0, lng: 0.0 },
                    duration: 0.0,
                    times: None,
                    tag: Some(format!("{tgt}{idx}")),
                    requested_time: None,
                    curb_side: None,
                    stop_duration: None,
                }],
                demand: if tgt != "service" { Some(vec![1]) } else { None },
                named_demand: None,
                order: None,
                outside_ride_limit: None,
            })
            .collect()
    };

    let create_stop = |stop: (&str, &str)| StopBuilder::default().coordinate((0., 0.)).build_single(stop.0, stop.1);

    let problem = Problem {
        plan: Plan {
            jobs: jobs
                .into_iter()
                .map(|(id, tasks)| Job {
                    pickups: Some(create_tasks("pickup", &tasks)),
                    deliveries: Some(create_tasks("delivery", &tasks)),
                    replacements: Some(create_tasks("replacement", &tasks)),
                    services: Some(create_tasks("service", &tasks)),
                    ..create_job(id)
                })
                .collect(),
            ..create_empty_plan()
        },
        fleet: create_default_fleet(),
        ..create_empty_problem()
    };
    let solution = Solution {
        tours: tours
            .into_iter()
            .map(|(id, shift_index, stops)| Tour {
                vehicle_id: id.to_string(),
                type_id: "my_vehicle".to_string(),
                shift_index,
                capacity_layouts: None,
                stops: stops.into_iter().map(create_stop).collect(),
                statistic: Statistic::default(),
            })
            .collect(),
        unassigned: Some(
            unassigned.into_iter().map(|job| UnassignedJob { job_id: job.to_string(), reasons: vec![] }).collect(),
        ),
        ..SolutionBuilder::default().build()
    };
    let ctx = CheckerContext::new(create_example_problem(), problem, None, solution).unwrap();

    let result = check_jobs_presence(&ctx);

    assert_eq!(result, expected_result);
}

fn create_constraint_job(
    id: &str,
    pickup_tags: &[&str],
    delivery_tags: &[&str],
    solo_riding: bool,
    fixed_order: bool,
) -> Job {
    let create_tasks =
        |tags: &[&str]| tags.iter().map(|tag| create_task((0., 0.), Some((*tag).to_string()))).collect::<Vec<_>>();

    Job {
        pickups: Some(create_tasks(pickup_tags)),
        deliveries: Some(create_tasks(delivery_tags)),
        solo_riding: Some(solo_riding),
        fixed_order: Some(fixed_order),
        ..create_job(id)
    }
}

fn create_constraint_context(jobs: Vec<Job>, activities: Vec<(&str, &str, &str)>) -> CheckerContext {
    create_constraint_context_with_lifo_tags(jobs, activities, None)
}

fn create_constraint_context_with_lifo_tags(
    jobs: Vec<Job>,
    activities: Vec<(&str, &str, &str)>,
    lifo_tags: Option<&[&str]>,
) -> CheckerContext {
    let vehicle = VehicleType {
        lifo_tags: lifo_tags.map(|tags| tags.iter().map(|tag| (*tag).to_string()).collect()),
        ..create_default_vehicle_type()
    };
    let problem = Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles: vec![vehicle], ..create_default_fleet() },
        ..create_empty_problem()
    };
    let solution = if activities.is_empty() {
        SolutionBuilder::default().build()
    } else {
        let stops = activities
            .into_iter()
            .map(|(job_id, activity_type, tag)| {
                StopBuilder::default().coordinate((0., 0.)).build_single_tag(job_id, activity_type, tag)
            })
            .collect();
        SolutionBuilder::default().tour(TourBuilder::default().stops(stops).build()).build()
    };

    CheckerContext::new(create_example_problem(), problem, None, solution).unwrap()
}

fn create_lifo_job(id: &str, lifo_tag: &str, pickup_tags: &[&str], delivery_tags: &[&str]) -> Job {
    Job { lifo_tag: Some(lifo_tag.to_string()), ..create_constraint_job(id, pickup_tags, delivery_tags, false, false) }
}

#[test]
fn can_check_fixed_companion_order() {
    let ctx = create_constraint_context(
        vec![create_constraint_job("job1", &["p0", "p1"], &["d0"], false, true)],
        vec![("job1", "pickup", "p0"), ("job1", "pickup", "p1"), ("job1", "delivery", "d0")],
    );

    assert_eq!(check_fixed_order(&ctx), Ok(()));
}

#[test]
fn can_detect_fixed_companion_order_violation() {
    let ctx = create_constraint_context(
        vec![create_constraint_job("job1", &["p0", "p1"], &["d0"], false, true)],
        vec![("job1", "pickup", "p1"), ("job1", "pickup", "p0"), ("job1", "delivery", "d0")],
    );

    let error = check_fixed_order(&ctx).unwrap_err().to_string();

    assert!(error.contains("fixed order is not respected for job 'job1'"));
    assert!(error.contains("activity 0"));
}

#[test]
fn can_reorder_pickups_when_fixed_order_is_disabled() {
    let ctx = create_constraint_context(
        vec![create_constraint_job("job1", &["p0", "p1"], &["d0"], false, false)],
        vec![("job1", "pickup", "p1"), ("job1", "pickup", "p0"), ("job1", "delivery", "d0")],
    );

    assert_eq!(check_fixed_order(&ctx), Ok(()));
}

#[test]
fn can_skip_fixed_order_check_for_unassigned_job() {
    let ctx =
        create_constraint_context(vec![create_constraint_job("job1", &["p0", "p1"], &["d0"], false, true)], vec![]);

    assert_eq!(check_fixed_order(&ctx), Ok(()));
}

fn create_max_ride_duration_context(limit: Float, pickup_end: Float, delivery_start: Float) -> CheckerContext {
    let job = Job { max_ride_duration: Some(limit), ..create_constraint_job("job1", &["p"], &["d"], false, false) };
    let problem = Problem { plan: Plan { jobs: vec![job], ..create_empty_plan() }, ..create_empty_problem() };
    let pickup = StopBuilder::default().build_single_time("job1", "pickup", (pickup_end - 10., pickup_end));
    let delivery = StopBuilder::default().build_single_time("job1", "delivery", (delivery_start, delivery_start + 10.));
    let solution =
        SolutionBuilder::default().tour(TourBuilder::default().stops(vec![pickup, delivery]).build()).build();

    CheckerContext::new(create_example_problem(), problem, None, solution).unwrap()
}

#[test]
fn can_check_max_ride_duration_at_exact_limit() {
    let ctx = create_max_ride_duration_context(100., 50., 150.);

    assert_eq!(check_max_ride_duration(&ctx), Ok(()));
}

#[test]
fn can_detect_max_ride_duration_violation() {
    let ctx = create_max_ride_duration_context(100., 50., 152.);

    let error = check_max_ride_duration(&ctx).unwrap_err().to_string();
    assert!(error.contains("max ride duration is not respected for job 'job1'"));
    assert!(error.contains("102s exceeds 100s"));
}

#[test]
fn can_check_non_overlapping_solo_riding() {
    let ctx = create_constraint_context(
        vec![
            create_constraint_job("solo", &["sp"], &["sd"], true, false),
            create_constraint_job("other", &["op"], &["od"], false, false),
        ],
        vec![
            ("solo", "pickup", "sp"),
            ("solo", "delivery", "sd"),
            ("other", "pickup", "op"),
            ("other", "delivery", "od"),
        ],
    );

    assert_eq!(check_solo_riding(&ctx), Ok(()));
}

#[test]
fn can_detect_solo_pickup_while_another_job_is_onboard() {
    let ctx = create_constraint_context(
        vec![
            create_constraint_job("solo", &["sp"], &["sd"], true, false),
            create_constraint_job("other", &["op"], &["od"], false, false),
        ],
        vec![
            ("other", "pickup", "op"),
            ("solo", "pickup", "sp"),
            ("solo", "delivery", "sd"),
            ("other", "delivery", "od"),
        ],
    );

    let error = check_solo_riding(&ctx).unwrap_err().to_string();

    assert!(error.contains("solo job 'solo' is picked up while another job is onboard"));
}

#[test]
fn can_detect_other_pickup_while_solo_job_is_onboard() {
    let ctx = create_constraint_context(
        vec![
            create_constraint_job("solo", &["sp"], &["sd"], true, false),
            create_constraint_job("other", &["op"], &["od"], false, false),
        ],
        vec![
            ("solo", "pickup", "sp"),
            ("other", "pickup", "op"),
            ("other", "delivery", "od"),
            ("solo", "delivery", "sd"),
        ],
    );

    let error = check_solo_riding(&ctx).unwrap_err().to_string();

    assert!(error.contains("job 'other' is picked up while solo job 'solo' is onboard"));
}

#[test]
fn can_finish_solo_companion_job_with_unequal_activity_counts() {
    let ctx = create_constraint_context(
        vec![
            create_constraint_job("solo", &["sp0", "sp1"], &["sd0"], true, true),
            create_constraint_job("other", &["op"], &["od"], false, false),
        ],
        vec![
            ("solo", "pickup", "sp0"),
            ("solo", "pickup", "sp1"),
            ("solo", "delivery", "sd0"),
            ("other", "pickup", "op"),
            ("other", "delivery", "od"),
        ],
    );

    assert_eq!(check_solo_riding(&ctx), Ok(()));
}

#[test]
fn can_detect_overlap_with_solo_companion_job() {
    let ctx = create_constraint_context(
        vec![
            create_constraint_job("solo", &["sp0", "sp1"], &["sd0"], true, true),
            create_constraint_job("other", &["op"], &["od"], false, false),
        ],
        vec![
            ("solo", "pickup", "sp0"),
            ("solo", "pickup", "sp1"),
            ("other", "pickup", "op"),
            ("solo", "delivery", "sd0"),
            ("other", "delivery", "od"),
        ],
    );

    assert!(check_solo_riding(&ctx).is_err());
}

#[test]
fn can_check_nested_lifo_jobs() {
    let ctx = create_constraint_context_with_lifo_tags(
        vec![
            create_lifo_job("job1", "wheelchair", &["p1"], &["d1"]),
            create_lifo_job("job2", "wheelchair", &["p2"], &["d2"]),
        ],
        vec![
            ("job1", "pickup", "p1"),
            ("job2", "pickup", "p2"),
            ("job2", "delivery", "d2"),
            ("job1", "delivery", "d1"),
        ],
        Some(&["wheelchair"]),
    );

    assert_eq!(check_lifo(&ctx), Ok(()));
}

#[test]
fn can_detect_lifo_order_violation() {
    let ctx = create_constraint_context_with_lifo_tags(
        vec![
            create_lifo_job("job1", "wheelchair", &["p1"], &["d1"]),
            create_lifo_job("job2", "wheelchair", &["p2"], &["d2"]),
        ],
        vec![
            ("job1", "pickup", "p1"),
            ("job2", "pickup", "p2"),
            ("job1", "delivery", "d1"),
            ("job2", "delivery", "d2"),
        ],
        Some(&["wheelchair"]),
    );

    let error = check_lifo(&ctx).unwrap_err().to_string();

    assert!(error.contains("LIFO order is not respected"));
    assert!(error.contains("delivery job 'job1' expected job 'job2'"));
}

#[test]
fn can_check_lifo_tags_as_independent_stacks() {
    let ctx = create_constraint_context_with_lifo_tags(
        vec![
            create_lifo_job("job1", "wheelchair", &["p1"], &["d1"]),
            create_lifo_job("job2", "stroller", &["p2"], &["d2"]),
        ],
        vec![
            ("job1", "pickup", "p1"),
            ("job2", "pickup", "p2"),
            ("job1", "delivery", "d1"),
            ("job2", "delivery", "d2"),
        ],
        Some(&["wheelchair", "stroller"]),
    );

    assert_eq!(check_lifo(&ctx), Ok(()));
}

#[test]
fn can_skip_lifo_tag_not_enforced_by_vehicle() {
    let ctx = create_constraint_context_with_lifo_tags(
        vec![
            create_lifo_job("job1", "wheelchair", &["p1"], &["d1"]),
            create_lifo_job("job2", "wheelchair", &["p2"], &["d2"]),
        ],
        vec![
            ("job1", "pickup", "p1"),
            ("job2", "pickup", "p2"),
            ("job1", "delivery", "d1"),
            ("job2", "delivery", "d2"),
        ],
        Some(&["stroller"]),
    );

    assert_eq!(check_lifo(&ctx), Ok(()));
}

#[test]
fn can_detect_lifo_delivery_without_pickup() {
    let ctx = create_constraint_context_with_lifo_tags(
        vec![create_lifo_job("job1", "wheelchair", &["p1"], &["d1"])],
        vec![("job1", "delivery", "d1")],
        Some(&["wheelchair"]),
    );

    let error = check_lifo(&ctx).unwrap_err().to_string();

    assert!(error.contains("delivery job 'job1' has no matching pickup"));
}

#[test]
fn can_check_lifo_companion_job_using_activity_stack_semantics() {
    let ctx = create_constraint_context_with_lifo_tags(
        vec![
            create_lifo_job("companion", "wheelchair", &["p0", "p1"], &["d0"]),
            create_lifo_job("other", "wheelchair", &["op"], &["od"]),
        ],
        vec![
            ("companion", "pickup", "p0"),
            ("companion", "pickup", "p1"),
            ("other", "pickup", "op"),
            ("other", "delivery", "od"),
            ("companion", "delivery", "d0"),
        ],
        Some(&["wheelchair"]),
    );

    assert_eq!(check_lifo(&ctx), Ok(()));
}

#[test]
fn assignment_check_includes_lifo() {
    let ctx = create_constraint_context_with_lifo_tags(
        vec![
            create_lifo_job("job1", "wheelchair", &["p1"], &["d1"]),
            create_lifo_job("job2", "wheelchair", &["p2"], &["d2"]),
        ],
        vec![
            ("job1", "pickup", "p1"),
            ("job2", "pickup", "p2"),
            ("job1", "delivery", "d1"),
            ("job2", "delivery", "d2"),
        ],
        Some(&["wheelchair"]),
    );

    let errors = check_assignment(&ctx).unwrap_err().into_iter().map(|error| error.to_string()).collect::<Vec<_>>();

    assert!(errors.iter().any(|error| error.contains("LIFO order is not respected")));
}

#[test]
fn assignment_check_includes_fixed_order_and_solo_riding() {
    let ctx = create_constraint_context(
        vec![
            create_constraint_job("fixed", &["fp0", "fp1"], &["fd0"], false, true),
            create_constraint_job("solo", &["sp"], &["sd"], true, false),
            create_constraint_job("other", &["op"], &["od"], false, false),
        ],
        vec![
            ("fixed", "pickup", "fp1"),
            ("fixed", "pickup", "fp0"),
            ("fixed", "delivery", "fd0"),
            ("solo", "pickup", "sp"),
            ("other", "pickup", "op"),
            ("other", "delivery", "od"),
            ("solo", "delivery", "sd"),
        ],
    );

    let errors = check_assignment(&ctx).unwrap_err().into_iter().map(|error| error.to_string()).collect::<Vec<_>>();

    assert!(errors.iter().any(|error| error.contains("fixed order is not respected for job 'fixed'")));
    assert!(errors.iter().any(|error| error.contains("job 'other' is picked up while solo job 'solo' is onboard")));
}

#[test]
fn can_detect_time_window_violation() {
    let problem = Problem {
        plan: Plan {
            jobs: vec![create_delivery_job_with_times("job1", (1., 0.), vec![(1, 2)], 1.)],
            ..create_empty_plan()
        },
        fleet: create_default_fleet(),
        ..create_empty_problem()
    };
    let solution = SolutionBuilder::default()
        .tour(
            TourBuilder::default()
                .stops(vec![
                    StopBuilder::default().coordinate((0., 0.)).schedule_stamp(2., 2.).load(vec![1]).build_departure(),
                    StopBuilder::default()
                        .coordinate((1., 0.))
                        .schedule_stamp(3., 4.)
                        .load(vec![0])
                        .distance(1)
                        .build_single("job1", "delivery"),
                    StopBuilder::default()
                        .coordinate((0., 0.))
                        .schedule_stamp(5., 5.)
                        .load(vec![0])
                        .distance(2)
                        .build_arrival(),
                ])
                .statistic(StatisticBuilder::default().driving(2).serving(1).build())
                .build(),
        )
        .build();
    let core_problem = Arc::new(problem.clone().read_pragmatic().unwrap());
    let ctx = CheckerContext::new(core_problem, problem, None, solution).unwrap();

    let result = check_assignment(&ctx);

    assert_eq!(result, Err(vec!["cannot match activities to jobs: job1:<no tag>".into()]));
}

#[test]
fn can_detect_job_duration_violation() {
    let problem = Problem {
        plan: Plan {
            jobs: vec![create_delivery_job_with_times("job1", (1., 0.), vec![(5, 10)], 1.)],
            ..create_empty_plan()
        },
        fleet: create_default_fleet(),
        ..create_empty_problem()
    };
    let solution = SolutionBuilder::default()
        .tour(
            TourBuilder::default()
                .stops(vec![
                    StopBuilder::default().coordinate((0., 0.)).schedule_stamp(2., 2.).load(vec![1]).build_departure(),
                    StopBuilder::default()
                        .coordinate((1., 0.))
                        .schedule_stamp(5., 7.)
                        .load(vec![0])
                        .distance(1)
                        .build_single("job1", "delivery"),
                    StopBuilder::default()
                        .coordinate((0., 0.))
                        .schedule_stamp(8., 8.)
                        .load(vec![0])
                        .distance(2)
                        .build_arrival(),
                ])
                .statistic(StatisticBuilder::default().driving(2).serving(2).waiting(2).build())
                .build(),
        )
        .build();
    let core_problem = Arc::new(problem.clone().read_pragmatic().unwrap());
    let ctx = CheckerContext::new(core_problem, problem, None, solution).unwrap();

    let result = check_assignment(&ctx);

    assert_eq!(result, Err(vec!["cannot match activities to jobs: job1:<no tag>".into()]));
}

#[test]
fn can_detect_group_violations() {
    let problem = Problem {
        plan: Plan {
            jobs: vec![
                create_delivery_job_with_group("job1", (1., 0.), "group1"),
                create_delivery_job_with_group("job2", (1., 0.), "group1"),
            ],
            ..create_empty_plan()
        },
        fleet: Fleet {
            vehicles: vec![VehicleType {
                vehicle_ids: vec!["v1".to_string(), "v2".to_string()],
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };

    let create_tour = |vehicle_id: &str, job_id: &str| {
        TourBuilder::default()
            .vehicle_id(vehicle_id)
            .stops(vec![
                StopBuilder::default().coordinate((0., 0.)).schedule_stamp(0., 0.).load(vec![1]).build_departure(),
                StopBuilder::default()
                    .coordinate((1., 0.))
                    .schedule_stamp(1., 2.)
                    .load(vec![0])
                    .distance(1)
                    .build_single(job_id, "delivery"),
                StopBuilder::default()
                    .coordinate((0., 0.))
                    .schedule_stamp(3., 3.)
                    .load(vec![0])
                    .distance(2)
                    .build_arrival(),
            ])
            .statistic(StatisticBuilder::default().driving(2).serving(2).waiting(2).build())
            .build()
    };
    let solution = SolutionBuilder::default().tour(create_tour("v1", "job1")).tour(create_tour("v2", "job2")).build();
    let core_problem = Arc::new(problem.clone().read_pragmatic().unwrap());
    let ctx = CheckerContext::new(core_problem, problem, None, solution).unwrap();

    let result = check_groups(&ctx);

    assert_eq!(result, Err("job groups are not respected: 'group1'".into()));
}

parameterized_test! {can_check_compatibility, (tours, expected), {
    can_check_compatibility_impl(tours, expected);
}}

can_check_compatibility! {
    case_01_same_value: (vec![vec!["food1", "food2", "any"], vec!["junk"]], Ok(())),
    case_02_different_values: (
        vec![vec!["junk", "any", "food1"], vec!["food2"]],
        Err("job compatibility is not respected in tours: 'v1'/0: 'food,junk'".into()),
    ),
    case_03_two_tours: (
        vec![vec!["food1", "junk"], vec!["food2", "toys"]],
        Err("job compatibility is not respected in tours: 'v1'/0: 'food,junk'; 'v2'/0: 'food,toys'".into()),
    ),
}

fn can_check_compatibility_impl(tours: Vec<Vec<&str>>, expected: GenericResult<()>) {
    let problem = Problem {
        plan: Plan {
            jobs: vec![
                create_delivery_job_with_compatibility("food1", (1., 0.), "food"),
                create_delivery_job_with_compatibility("food2", (1., 0.), "food"),
                create_delivery_job_with_compatibility("junk", (1., 0.), "junk"),
                create_delivery_job_with_compatibility("toys", (1., 0.), "toys"),
                create_delivery_job("any", (1., 0.)),
            ],
            ..create_empty_plan()
        },
        fleet: Fleet {
            vehicles: vec![VehicleType {
                vehicle_ids: vec!["v1".to_string(), "v2".to_string()],
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };
    let solution = tours.into_iter().enumerate().fold(SolutionBuilder::default(), |builder, (idx, job_ids)| {
        let stops = std::iter::once(StopBuilder::default().coordinate((0., 0.)).build_departure())
            .chain(job_ids.iter().map(|id| StopBuilder::default().coordinate((1., 0.)).build_single(id, "delivery")))
            .chain(std::iter::once(StopBuilder::default().coordinate((0., 0.)).build_arrival()))
            .collect();

        builder.tour(TourBuilder::default().vehicle_id(&format!("v{}", idx + 1)).stops(stops).build())
    });
    let core_problem = Arc::new(problem.clone().read_pragmatic().unwrap());
    let ctx = CheckerContext::new(core_problem, problem, None, solution.build()).unwrap();

    assert_eq!(check_compatibility(&ctx), expected);
}

fn create_ride_stop_limits_parts(
    limits: RideStopLimits,
    activities: Vec<(&str, &str, &str, f64)>,
    other_demand: Option<Vec<i32>>,
) -> (Problem, Vec<Stop>) {
    let mut limited = create_constraint_job("limited", &["lp"], &["ld"], false, false);
    limited.ride_stop_limits = Some(limits);
    let mut other = create_constraint_job("other", &["op"], &["od"], false, false);
    other.pickups.as_mut().unwrap()[0].demand = other_demand.clone();
    other.deliveries.as_mut().unwrap()[0].demand = other_demand;
    let swap = Job { replacements: Some(vec![create_task((0., 0.), Some("sw".to_string()))]), ..create_job("swap") };
    let mut jobs = vec![limited, other, swap];
    activities.iter().for_each(|(job_id, activity_type, tag, x)| {
        let job = jobs.iter_mut().find(|job| job.id == *job_id).unwrap();
        let tasks = match *activity_type {
            "pickup" => job.pickups.as_mut(),
            "delivery" => job.deliveries.as_mut(),
            _ => job.replacements.as_mut(),
        };
        tasks.unwrap().iter_mut().flat_map(|task| task.places.iter_mut()).for_each(|place| {
            if place.tag.as_deref() == Some(*tag) {
                place.location = (*x, 0.).to_loc();
            }
        });
    });
    let problem = Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles: vec![create_default_vehicle_type()], ..create_default_fleet() },
        ..create_empty_problem()
    };
    let stops = activities
        .into_iter()
        .map(|(job_id, activity_type, tag, x)| {
            StopBuilder::default().coordinate((x, 0.)).build_single_tag(job_id, activity_type, tag)
        })
        .collect();

    (problem, stops)
}

fn create_ride_stop_limits_checker(problem: Problem, stops: Vec<Stop>) -> CheckerContext {
    let solution = SolutionBuilder::default().tour(TourBuilder::default().stops(stops).build()).build();

    CheckerContext::new(create_example_problem(), problem, None, solution).unwrap()
}

fn create_ride_stop_limits_context(
    limits: RideStopLimits,
    activities: Vec<(&str, &str, &str, f64)>,
    other_demand: Option<Vec<i32>>,
) -> CheckerContext {
    let (problem, stops) = create_ride_stop_limits_parts(limits, activities, other_demand);
    create_ride_stop_limits_checker(problem, stops)
}

fn no_pickups() -> RideStopLimits {
    RideStopLimits { pickups: Some(0), deliveries: None, stops: None }
}

#[test]
fn can_check_ride_stop_limits_when_limited_job_is_picked_up_last() {
    let ctx = create_ride_stop_limits_context(
        no_pickups(),
        vec![
            ("other", "pickup", "op", 1.),
            ("limited", "pickup", "lp", 2.),
            ("limited", "delivery", "ld", 5.),
            ("other", "delivery", "od", 5.),
        ],
        Some(vec![1]),
    );

    assert_eq!(check_ride_stop_limits(&ctx), Ok(()));
}

#[test]
fn can_detect_ride_stop_limits_violation() {
    let ctx = create_ride_stop_limits_context(
        no_pickups(),
        vec![
            ("limited", "pickup", "lp", 1.),
            ("other", "pickup", "op", 2.),
            ("limited", "delivery", "ld", 5.),
            ("other", "delivery", "od", 6.),
        ],
        Some(vec![1]),
    );

    let error = check_ride_stop_limits(&ctx).unwrap_err().to_string();

    assert!(error.contains("job 'limited' has 1 pickup stops during its ride, limit is 0"));
}

#[test]
fn can_exclude_own_pickup_and_delivery_stops_from_ride_stop_limits() {
    let ctx = create_ride_stop_limits_context(
        RideStopLimits { pickups: Some(0), deliveries: Some(0), stops: Some(0) },
        vec![
            ("limited", "pickup", "lp", 1.),
            ("other", "pickup", "op", 1.),
            ("limited", "delivery", "ld", 5.),
            ("other", "delivery", "od", 5.),
        ],
        Some(vec![1]),
    );

    assert_eq!(check_ride_stop_limits(&ctx), Ok(()));
}

#[test]
fn can_ignore_jobs_without_demand_in_ride_stop_limits() {
    let ctx = create_ride_stop_limits_context(
        no_pickups(),
        vec![
            ("limited", "pickup", "lp", 1.),
            ("other", "pickup", "op", 2.),
            ("limited", "delivery", "ld", 5.),
            ("other", "delivery", "od", 6.),
        ],
        Some(vec![0]),
    );

    assert_eq!(check_ride_stop_limits(&ctx), Ok(()));
}

parameterized_test! {can_count_replacement_as_pickup_and_delivery_stop, (limits, expected), {
    can_count_replacement_as_pickup_and_delivery_stop_impl(limits, expected);
}}

can_count_replacement_as_pickup_and_delivery_stop! {
    case_01_zero_pickups: (RideStopLimits { pickups: Some(0), deliveries: None, stops: None }, Some("pickup stops")),
    case_02_zero_deliveries: (RideStopLimits { pickups: None, deliveries: Some(0), stops: None }, Some("delivery stops")),
    case_03_one_of_each: (RideStopLimits { pickups: Some(1), deliveries: Some(1), stops: Some(1) }, None),
}

fn can_count_replacement_as_pickup_and_delivery_stop_impl(limits: RideStopLimits, expected: Option<&str>) {
    let ctx = create_ride_stop_limits_context(
        limits,
        vec![("limited", "pickup", "lp", 1.), ("swap", "replacement", "sw", 2.), ("limited", "delivery", "ld", 5.)],
        Some(vec![1]),
    );

    let result = check_ride_stop_limits(&ctx);

    match expected {
        Some(kind) => assert!(result.unwrap_err().to_string().contains(&format!("{kind} during its ride"))),
        None => assert_eq!(result, Ok(())),
    }
}

fn create_two_activity_stop_context(with_commute: bool) -> CheckerContext {
    let limits = RideStopLimits { pickups: None, deliveries: None, stops: Some(1) };
    let (problem, mut stops) = create_ride_stop_limits_parts(
        limits,
        vec![
            ("limited", "pickup", "lp", 1.),
            ("other", "pickup", "op", 2.),
            ("other", "delivery", "od", 3.),
            ("limited", "delivery", "ld", 5.),
        ],
        Some(vec![1]),
    );
    let delivery = stops.remove(2).activities().first().cloned().unwrap();
    let mut middle_stop = stops.remove(1);
    middle_stop.activities_mut().push(delivery);
    middle_stop.activities_mut().iter_mut().zip([2., 3.]).for_each(|(activity, x)| {
        activity.location = Some((x, 0.).to_loc());
        if with_commute {
            activity.commute = Some(Commute { forward: None, backward: None });
        }
    });
    stops.insert(1, middle_stop);

    create_ride_stop_limits_checker(problem, stops)
}

#[test]
fn can_count_activities_of_one_stop_with_different_locations_as_separate_stops() {
    let ctx = create_two_activity_stop_context(false);

    let error = check_ride_stop_limits(&ctx).unwrap_err().to_string();

    assert!(error.contains("2 stops during its ride, limit is 1"));
}

#[test]
fn can_count_vicinity_cluster_members_as_one_stop() {
    let ctx = create_two_activity_stop_context(true);

    assert_eq!(check_ride_stop_limits(&ctx), Ok(()));
}

fn sharing(labels: &[&str], run_none_of: &[&str], tour_none_of: &[&str]) -> JobSharing {
    let to_labels = |labels: &[&str]| Some(labels.iter().map(|label| label.to_string()).collect());
    let to_rule = |labels: &[&str]| Some(JobSharingRule { none_of: to_labels(labels) });

    JobSharing { labels: to_labels(labels), run: to_rule(run_none_of), tour: to_rule(tour_none_of) }
}

fn create_sharing_jobs(a: JobSharing, b: JobSharing) -> Vec<Job> {
    let with_sharing = |id: &str, sharing: JobSharing| Job {
        sharing: Some(sharing),
        ..create_constraint_job(id, &["p"], &["d"], false, false)
    };

    vec![with_sharing("a", a), with_sharing("b", b), create_constraint_job("n", &["p"], &["d"], false, false)]
}

fn create_sharing_context(jobs: Vec<Job>, tours: Vec<Vec<(&str, &str)>>) -> CheckerContext {
    let problem = Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet {
            vehicles: vec![VehicleType {
                vehicle_ids: vec!["my_vehicle_1".to_string(), "my_vehicle_2".to_string()],
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };
    let solution = tours
        .into_iter()
        .enumerate()
        .fold(SolutionBuilder::default(), |builder, (idx, activities)| {
            let stops = activities
                .into_iter()
                .map(|(job_id, activity_type)| {
                    let tag = if activity_type == "pickup" { "p" } else { "d" };
                    StopBuilder::default().coordinate((0., 0.)).build_single_tag(job_id, activity_type, tag)
                })
                .collect();
            let vehicle_id = format!("my_vehicle_{}", idx + 1);
            builder.tour(TourBuilder::default().vehicle_id(&vehicle_id).stops(stops).build())
        })
        .build();

    CheckerContext::new(create_example_problem(), problem, None, solution).unwrap()
}

#[test]
fn can_check_conflicting_labels_in_different_runs_of_one_tour() {
    let ctx = create_sharing_context(
        create_sharing_jobs(sharing(&["x"], &["y"], &[]), sharing(&["y"], &[], &[])),
        vec![vec![("a", "pickup"), ("a", "delivery"), ("b", "pickup"), ("b", "delivery")]],
    );

    assert_eq!(check_sharing(&ctx), Ok(()));
}

#[test]
fn can_detect_conflicting_labels_in_one_run() {
    let ctx = create_sharing_context(
        create_sharing_jobs(sharing(&["x"], &["y"], &[]), sharing(&["y"], &[], &[])),
        vec![vec![("a", "pickup"), ("b", "pickup"), ("a", "delivery"), ("b", "delivery")]],
    );

    let error = check_sharing(&ctx).unwrap_err().to_string();

    assert!(error.contains("jobs 'a' and 'b' must not share a run"));
}

#[test]
fn can_detect_conflicting_labels_in_a_run_joined_by_another_job() {
    let ctx = create_sharing_context(
        create_sharing_jobs(sharing(&["x"], &["y"], &[]), sharing(&["y"], &[], &[])),
        vec![vec![
            ("a", "pickup"),
            ("n", "pickup"),
            ("a", "delivery"),
            ("b", "pickup"),
            ("n", "delivery"),
            ("b", "delivery"),
        ]],
    );

    let error = check_sharing(&ctx).unwrap_err().to_string();

    assert!(error.contains("jobs 'a' and 'b' must not share a run"));
}

#[test]
fn can_check_conflicting_labels_in_different_tours() {
    let ctx = create_sharing_context(
        create_sharing_jobs(sharing(&["x"], &[], &["y"]), sharing(&["y"], &[], &[])),
        vec![vec![("a", "pickup"), ("a", "delivery")], vec![("b", "pickup"), ("b", "delivery")]],
    );

    assert_eq!(check_sharing(&ctx), Ok(()));
}

#[test]
fn can_detect_conflicting_labels_in_one_tour() {
    let ctx = create_sharing_context(
        create_sharing_jobs(sharing(&["x"], &[], &["y"]), sharing(&["y"], &[], &[])),
        vec![vec![("a", "pickup"), ("a", "delivery"), ("b", "pickup"), ("b", "delivery")]],
    );

    let error = check_sharing(&ctx).unwrap_err().to_string();

    assert!(error.contains("jobs 'a' and 'b' must not share a tour"));
}

#[test]
fn can_detect_conflict_through_either_of_two_labels() {
    for label in ["x", "y"] {
        let ctx = create_sharing_context(
            create_sharing_jobs(sharing(&["z"], &[label], &[]), sharing(&["x", "y"], &[], &[])),
            vec![vec![("a", "pickup"), ("b", "pickup"), ("a", "delivery"), ("b", "delivery")]],
        );

        let error = check_sharing(&ctx).unwrap_err().to_string();

        assert!(error.contains("jobs 'a' and 'b' must not share a run"));
    }
}

#[test]
fn can_detect_label_refused_by_a_job_without_labels() {
    let ctx = create_sharing_context(
        create_sharing_jobs(sharing(&[], &[], &[]), sharing(&[], &[], &["y"])),
        vec![vec![("a", "pickup"), ("a", "delivery"), ("b", "pickup"), ("b", "delivery")]],
    );
    assert_eq!(check_sharing(&ctx), Ok(()));

    let ctx = create_sharing_context(
        create_sharing_jobs(sharing(&["y"], &[], &[]), sharing(&[], &[], &["y"])),
        vec![vec![("a", "pickup"), ("a", "delivery"), ("b", "pickup"), ("b", "delivery")]],
    );
    let error = check_sharing(&ctx).unwrap_err().to_string();

    assert!(error.contains("jobs 'a' and 'b' must not share a tour"));
}

/// A fleet of the vehicles "run_1" with the run tour rule scope, "tour_1" with the tour scope stated and "plain_1"
/// without sharing, serving the given tours by vehicle id.
fn create_scoped_sharing_context(jobs: Vec<Job>, tours: Vec<(&str, Vec<(&str, &str)>)>) -> CheckerContext {
    let with_scope = |id: &str, scope: Option<VehicleSharingScope>| VehicleType {
        sharing: scope.map(|scope| VehicleSharing { tour_rule_scope: Some(scope) }),
        ..create_default_vehicle(id)
    };
    let problem = Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet {
            vehicles: vec![
                with_scope("run", Some(VehicleSharingScope::Run)),
                with_scope("tour", Some(VehicleSharingScope::Tour)),
                with_scope("plain", None),
            ],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    };
    let solution = tours
        .into_iter()
        .fold(SolutionBuilder::default(), |builder, (vehicle_id, activities)| {
            let stops = activities
                .into_iter()
                .map(|(job_id, activity_type)| {
                    let tag = if activity_type == "pickup" { "p" } else { "d" };
                    StopBuilder::default().coordinate((0., 0.)).build_single_tag(job_id, activity_type, tag)
                })
                .collect();
            builder.tour(TourBuilder::default().vehicle_id(vehicle_id).stops(stops).build())
        })
        .build();

    CheckerContext::new(create_example_problem(), problem, None, solution).unwrap()
}

/// Jobs "a" and "b" whose labels conflict at the tour level, with "n" without sharing.
fn create_tour_sharing_jobs() -> Vec<Job> {
    create_sharing_jobs(sharing(&["x"], &[], &["y"]), sharing(&["y"], &[], &[]))
}

fn in_two_runs<'a>(first: &'a str, second: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![(first, "pickup"), (first, "delivery"), (second, "pickup"), (second, "delivery")]
}

fn in_one_run<'a>(first: &'a str, second: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![(first, "pickup"), (second, "pickup"), (first, "delivery"), (second, "delivery")]
}

#[test]
fn can_check_tour_conflicting_labels_in_different_runs_on_run_scope_vehicle() {
    let ctx = create_scoped_sharing_context(create_tour_sharing_jobs(), vec![("run_1", in_two_runs("a", "b"))]);

    assert_eq!(check_sharing(&ctx), Ok(()));
}

#[test]
fn can_detect_tour_conflicting_labels_in_one_run_on_run_scope_vehicle() {
    let ctx = create_scoped_sharing_context(create_tour_sharing_jobs(), vec![("run_1", in_one_run("a", "b"))]);

    let error = check_sharing(&ctx).unwrap_err().to_string();

    assert!(error.contains("jobs 'a' and 'b' must not share a run"), "{error}");
}

#[test]
fn can_detect_tour_conflicting_labels_in_a_run_joined_by_another_job_on_run_scope_vehicle() {
    let ctx = create_scoped_sharing_context(
        create_tour_sharing_jobs(),
        vec![(
            "run_1",
            vec![
                ("a", "pickup"),
                ("n", "pickup"),
                ("a", "delivery"),
                ("b", "pickup"),
                ("n", "delivery"),
                ("b", "delivery"),
            ],
        )],
    );

    let error = check_sharing(&ctx).unwrap_err().to_string();

    assert!(error.contains("jobs 'a' and 'b' must not share a run"), "{error}");
}

#[test]
fn can_check_run_labels_on_run_scope_vehicle() {
    let jobs = create_sharing_jobs(sharing(&["x"], &["y"], &[]), sharing(&["y"], &[], &[]));
    let ctx = create_scoped_sharing_context(jobs.clone(), vec![("run_1", in_two_runs("a", "b"))]);
    assert_eq!(check_sharing(&ctx), Ok(()));

    let ctx = create_scoped_sharing_context(jobs, vec![("run_1", in_one_run("a", "b"))]);
    let error = check_sharing(&ctx).unwrap_err().to_string();
    assert!(error.contains("jobs 'a' and 'b' must not share a run"), "{error}");
}

#[test]
fn can_detect_tour_conflicting_labels_in_one_tour_on_tour_scope_vehicles() {
    for vehicle_id in ["tour_1", "plain_1"] {
        let ctx = create_scoped_sharing_context(create_tour_sharing_jobs(), vec![(vehicle_id, in_two_runs("a", "b"))]);

        let error = check_sharing(&ctx).unwrap_err().to_string();

        assert!(error.contains("jobs 'a' and 'b' must not share a tour"), "{vehicle_id}: {error}");
    }
}

#[test]
fn can_check_each_tour_by_the_scope_of_its_vehicle() {
    let jobs = || {
        let renamed =
            create_tour_sharing_jobs().into_iter().take(2).map(|job| Job { id: format!("{}2", job.id), ..job });
        create_tour_sharing_jobs().into_iter().chain(renamed).collect::<Vec<_>>()
    };

    let ctx = create_scoped_sharing_context(
        jobs(),
        vec![
            ("run_1", in_two_runs("a", "b")),
            ("plain_1", vec![("a2", "pickup"), ("a2", "delivery")]),
            ("tour_1", vec![("b2", "pickup"), ("b2", "delivery")]),
        ],
    );
    assert_eq!(check_sharing(&ctx), Ok(()));

    let ctx = create_scoped_sharing_context(
        jobs(),
        vec![("run_1", in_two_runs("a", "b")), ("plain_1", in_two_runs("a2", "b2"))],
    );
    let error = check_sharing(&ctx).unwrap_err().to_string();
    assert!(error.contains("jobs 'a2' and 'b2' must not share a tour"), "{error}");
}

#[test]
fn can_check_tour_labels_of_a_job_with_one_task_on_run_scope_vehicle() {
    let jobs = vec![
        Job { sharing: Some(sharing(&["x"], &[], &["y"])), ..create_constraint_job("a", &["p"], &["d"], false, false) },
        Job { sharing: Some(sharing(&["y"], &[], &[])), ..create_constraint_job("s", &[], &["d"], false, false) },
    ];
    let activities = vec![("a", "pickup"), ("s", "delivery"), ("a", "delivery")];

    let ctx = create_scoped_sharing_context(jobs.clone(), vec![("run_1", activities.clone())]);
    assert_eq!(check_sharing(&ctx), Ok(()));

    let ctx = create_scoped_sharing_context(jobs, vec![("plain_1", activities)]);
    let error = check_sharing(&ctx).unwrap_err().to_string();
    assert!(error.contains("jobs 'a' and 's' must not share a tour"), "{error}");
}

#[test]
fn checks_hard_vehicle_skills_on_imported_assignments() {
    use crate::format::problem::JobSkills;

    for (skills, allowed) in [
        (vec!["lift", "training"], true),
        (vec!["lift", "escort"], true),
        (vec!["training"], false),
        (vec!["lift"], false),
        (vec!["lift", "escort", "excluded"], false),
    ] {
        let mut problem = create_empty_problem();
        let mut job = create_delivery_job("rider", (1., 0.));
        job.skills = Some(JobSkills {
            all_of: Some(vec!["lift".into()]),
            one_of: Some(vec![vec!["training".into(), "escort".into()]]),
            none_of: Some(vec!["excluded".into()]),
        });
        problem.plan.jobs = vec![job];
        problem.fleet = create_default_fleet();
        problem.fleet.vehicles[0].skills = Some(skills.into_iter().map(String::from).collect());
        let stops = vec![
            StopBuilder::default().coordinate((0., 0.)).build_departure(),
            StopBuilder::default().coordinate((1., 0.)).build_single("rider", "delivery"),
            StopBuilder::default().coordinate((0., 0.)).build_arrival(),
        ];
        let tour = TourBuilder::default().vehicle_id("my_vehicle_1").stops(stops).build();
        let solution = SolutionBuilder::default().tour(tour).build();
        let core_problem = Arc::new(problem.clone().read_pragmatic().unwrap());
        let ctx = CheckerContext::new(core_problem, problem, None, solution).unwrap();
        assert_eq!(check_skills(&ctx).is_ok(), allowed);
    }
}
