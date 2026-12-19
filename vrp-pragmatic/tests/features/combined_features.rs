//! Checks that hard rules hold when features with their own tour state are combined into one.

use crate::format::problem::*;
use crate::format_time;
use crate::helpers::*;

fn with_composite_objective(problem: Problem) -> Problem {
    Problem {
        objectives: Some(vec![
            Objective::MinimizeUnassigned { breaks: None },
            Objective::MinimizeCost,
            Objective::MultiObjective {
                strategy: MultiStrategy::Sum,
                objectives: vec![Objective::BalanceActivities, Objective::BalanceDistance],
            },
        ]),
        ..problem
    }
}

fn with_shared_reload(mut problem: Problem) -> Problem {
    problem.fleet.resources = Some(vec![VehicleResource::Reload { id: "resource".to_string(), capacity: vec![10] }]);
    problem.fleet.vehicles.iter_mut().flat_map(|vehicle| vehicle.shifts.iter_mut()).for_each(|shift| {
        shift.reloads =
            Some(vec![VehicleReload { resource_id: Some("resource".to_string()), ..create_default_reload() }]);
    });

    problem
}

fn create_problem(jobs: Vec<Job>, limits: Option<VehicleLimits>) -> Problem {
    Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet {
            vehicles: vec![VehicleType {
                shifts: vec![VehicleShift {
                    end: Some(ShiftEnd { earliest: None, latest: format_time(1000.), location: (0., 0.).to_loc() }),
                    ..create_default_vehicle_shift()
                }],
                limits,
                ..create_default_vehicle_type()
            }],
            ..create_default_fleet()
        },
        ..create_empty_problem()
    }
}

fn get_unassigned_count(problem: Problem) -> usize {
    let matrix = create_matrix_from_problem(&problem);

    // NOTE: solution is also checked for feasibility here
    let solution = solve_with_metaheuristic(problem, Some(vec![matrix]));

    solution.unassigned.map_or(0, |jobs| jobs.len())
}

parameterized_test! {can_respect_time_window_of_later_stop, with_combined_feature, {
    can_respect_time_window_of_later_stop_impl(with_combined_feature);
}}

can_respect_time_window_of_later_stop! {
    case_01_no_combined_features: |problem| problem,
    case_02_composite_objective: with_composite_objective,
    case_03_shared_reload: with_shared_reload,
}

fn can_respect_time_window_of_later_stop_impl(with_combined_feature: fn(Problem) -> Problem) {
    // the vehicle gets to the tight job just in time, so the pickup on its way costs no time, but the delivery on the
    // left makes it late, although not for the loose job in between
    let problem = create_problem(
        vec![
            create_delivery_job_with_times("loose", (5., 0.), vec![(0, 1000)], 1.),
            create_delivery_job_with_times("tight", (10., 0.), vec![(0, 12)], 1.),
            create_pickup_delivery_job_with_params(
                "left",
                vec![1],
                ((1., 0.), 0., vec![(0, 10)]),
                ((-3., 0.), 0., vec![(0, 10)]),
            ),
        ],
        None,
    );

    assert_eq!(get_unassigned_count(with_combined_feature(problem)), 1);
}

parameterized_test! {can_respect_max_distance, with_combined_feature, {
    can_respect_max_distance_impl(with_combined_feature);
}}

can_respect_max_distance! {
    case_01_no_combined_features: |problem| problem,
    case_02_composite_objective: with_composite_objective,
    case_03_shared_reload: with_shared_reload,
}

fn can_respect_max_distance_impl(with_combined_feature: fn(Problem) -> Problem) {
    let limits = VehicleLimits { max_distance: Some(15.), max_duration: None, tour_size: None };
    let problem = create_problem(vec![create_pickup_delivery_job("job1", (5., 0.), (10., 0.))], Some(limits));

    assert_eq!(get_unassigned_count(with_combined_feature(problem)), 1);
}
