use crate::checker::CheckerContext;
use crate::format::problem::PragmaticProblem;
use crate::format::problem::*;
use crate::format::solution::*;
use crate::helpers::*;
use crate::{format_time, parse_time};
use std::sync::Arc;
use vrp_core::construction::heuristics::InsertionContext;
use vrp_core::solver::{Solver, VrpConfigBuilder};
use vrp_core::utils::{DefaultRandom, Environment, Parallelism};

/// A vehicle paid per hour with a minimum: `fixed` pays for the free duration, and `time` for every unit above it.
fn create_hourly_vehicle(type_id: &str, fixed: f64, free_duration: Option<f64>) -> VehicleType {
    VehicleType {
        type_id: type_id.to_string(),
        vehicle_ids: vec![format!("{type_id}_1")],
        costs: VehicleCosts {
            fixed: Some(fixed),
            // keeps the costs exact: the tests' locations and time windows leave one shortest order of the stops,
            // which a real problem needs a distance cost for, see the docs
            distance: 0.,
            time: 1.,
            free_duration,
            ..create_default_vehicle_costs()
        },
        ..create_default_vehicle_type()
    }
}

/// A vehicle paid per tour whatever its duration.
fn create_per_tour_vehicle(type_id: &str, fixed: f64) -> VehicleType {
    VehicleType {
        type_id: type_id.to_string(),
        vehicle_ids: vec![format!("{type_id}_1")],
        costs: VehicleCosts { fixed: Some(fixed), distance: 0.001, time: 0., ..create_default_vehicle_costs() },
        ..create_default_vehicle_type()
    }
}

/// Minimizes the cost right after the unassigned jobs, so that two tours can be cheaper than one.
fn create_problem(jobs: Vec<Job>, vehicles: Vec<VehicleType>) -> Problem {
    Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles, ..create_default_fleet() },
        objectives: Some(vec![Objective::MinimizeUnassigned { breaks: None }, Objective::MinimizeCost]),
        ..create_empty_problem()
    }
}

fn solve(problem: Problem) -> Solution {
    let matrix = create_matrix_from_problem(&problem);
    solve_with_metaheuristic(problem, Some(vec![matrix]))
}

fn assert_total_is_sum_of_tours(solution: &Solution) {
    assert_eq!(solution.statistic.cost, solution.tours.iter().map(|tour| tour.statistic.cost).sum::<f64>());
}

parameterized_test! {charges_time_above_free_duration_only, (free_duration, expected_cost), {
    charges_time_above_free_duration_only_impl(free_duration, expected_cost);
}}

// the tour drives 10 there and 10 back
charges_time_above_free_duration_only! {
    case01_absent: (None, 10. + 20.),
    case02_zero: (Some(0.), 10. + 20.),
    case03_longer_than_tour: (Some(30.), 10.),
    case04_as_long_as_tour: (Some(20.), 10.),
    case05_shorter_than_tour: (Some(15.), 10. + 5.),
}

fn charges_time_above_free_duration_only_impl(free_duration: Option<f64>, expected_cost: f64) {
    let problem = create_problem(
        vec![create_delivery_job_with_duration("job", (10., 0.), 0.)],
        vec![create_hourly_vehicle("hourly", 10., free_duration)],
    );

    let solution = solve(problem);

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours[0].statistic.duration, 20);
    assert_eq!(solution.tours[0].statistic.cost, expected_cost);
    assert_total_is_sum_of_tours(&solution);
}

parameterized_test! {prefers_cheaper_of_minimum_and_per_tour_payment, (hourly_fixed, expected_type), {
    prefers_cheaper_of_minimum_and_per_tour_payment_impl(hourly_fixed, expected_type);
}}

prefers_cheaper_of_minimum_and_per_tour_payment! {
    case01_minimum_is_cheaper: (10., "hourly"),
    case02_per_tour_is_cheaper: (20., "per_tour"),
}

fn prefers_cheaper_of_minimum_and_per_tour_payment_impl(hourly_fixed: f64, expected_type: &str) {
    // the hourly vehicle would cost 20 more without its free duration, more than the per tour one in both cases
    let vehicles =
        vec![create_per_tour_vehicle("per_tour", 15.), create_hourly_vehicle("hourly", hourly_fixed, Some(30.))];

    let solution = solve(create_problem(vec![create_delivery_job_with_duration("job", (10., 0.), 0.)], vehicles));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 1);
    assert_eq!(solution.tours[0].type_id, expected_type);
}

#[test]
fn job_which_goes_past_free_duration_pays_for_the_time_beyond() {
    // one job keeps the hourly tour at 20 for its fixed 10. Both jobs take 40: 10 + 20 for the time beyond its free
    // duration, more than the second job costs on the per tour vehicle, which takes one job only
    let jobs = vec![
        create_delivery_job_with_duration("east", (10., 0.), 0.),
        create_delivery_job_with_duration("west", (-10., 0.), 0.),
    ];
    let per_tour = VehicleType {
        limits: Some(VehicleLimits { max_distance: None, max_duration: None, tour_size: Some(1) }),
        ..create_per_tour_vehicle("per_tour", 15.)
    };
    let vehicles = vec![per_tour, create_hourly_vehicle("hourly", 10., Some(20.))];

    let solution = solve(create_problem(jobs, vehicles));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 2);
    let hourly = solution.tours.iter().find(|tour| tour.type_id == "hourly").expect("no hourly tour");
    assert_eq!(hourly.statistic.cost, 10.);
    assert_eq!(solution.statistic.cost, 10. + 15. + 0.001 * 20.);
    assert_total_is_sum_of_tours(&solution);
}

#[test]
fn job_which_stays_under_free_duration_is_free_in_time() {
    let jobs = vec![
        create_delivery_job_with_duration("east", (10., 0.), 0.),
        create_delivery_job_with_duration("west", (-10., 0.), 0.),
    ];
    let vehicles = vec![create_per_tour_vehicle("per_tour", 15.), create_hourly_vehicle("hourly", 10., Some(40.))];

    let solution = solve(create_problem(jobs, vehicles));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 1);
    assert_eq!(solution.tours[0].type_id, "hourly");
    assert_eq!(solution.tours[0].statistic.duration, 40);
    assert_eq!(solution.statistic.cost, 10.);
}

#[test]
fn late_start_shortens_the_paid_time() {
    // the shift opens at 0 with no latest start, but the job can be served at 100 only
    let job = create_delivery_job_with_times("job", (10., 0.), vec![(100, 110)], 0.);
    let mut hourly = create_hourly_vehicle("hourly", 10., Some(20.));
    hourly.limits = Some(VehicleLimits { max_distance: None, max_duration: Some(50.), tour_size: None });
    let vehicles = vec![create_per_tour_vehicle("per_tour", 15.), hourly];

    let solution = solve(create_problem(vec![job], vehicles));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 1);
    let tour = &solution.tours[0];
    assert_eq!(tour.type_id, "hourly");
    assert!(parse_time(&tour.stops[0].schedule().departure) >= 90.);
    assert_eq!(tour.statistic.duration, 20);
    assert_eq!(tour.statistic.cost, 10.);
}

#[test]
fn counts_two_shifts_of_one_vehicle_separately() {
    let jobs = vec![
        create_delivery_job_with_times("morning", (10., 0.), vec![(10, 20)], 0.),
        create_delivery_job_with_times("evening", (10., 0.), vec![(210, 220)], 0.),
    ];
    let shift = |start: f64, end: f64| VehicleShift {
        start: ShiftStart { earliest: format_time(start), latest: None, location: (0., 0.).to_loc() },
        end: Some(ShiftEnd { earliest: None, latest: format_time(end), location: (0., 0.).to_loc() }),
        ..create_default_vehicle_shift()
    };
    let vehicle = VehicleType {
        shifts: vec![shift(0., 100.), shift(200., 300.)],
        ..create_hourly_vehicle("hourly", 10., Some(25.))
    };

    let solution = solve(create_problem(jobs, vec![vehicle]));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 2);
    solution.tours.iter().for_each(|tour| {
        assert_eq!(tour.statistic.duration, 20);
        assert_eq!(tour.statistic.cost, 10.);
    });
    assert_eq!(solution.statistic.cost, 20.);
}

#[test]
fn counts_the_whole_multi_trip_tour() {
    let jobs = vec![
        create_delivery_job_with_duration("first", (10., 0.), 0.),
        create_delivery_job_with_duration("second", (10., 0.), 0.),
    ];
    let vehicle = VehicleType {
        shifts: vec![VehicleShift {
            reloads: Some(vec![VehicleReload { location: (0., 0.).to_loc(), duration: 2., ..create_default_reload() }]),
            ..create_default_vehicle_shift()
        }],
        capacity: Some(vec![1]),
        ..create_hourly_vehicle("hourly", 10., Some(30.))
    };

    let solution = solve(create_problem(jobs, vec![vehicle]));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 1);
    let tour = &solution.tours[0];
    // two trips of 20 and the reload
    assert_eq!(tour.statistic.duration, 42);
    assert_eq!(tour.statistic.cost, 10. + 12.);
}

#[test]
fn charges_a_required_break_once() {
    // the vehicle waits from 10 to 100 for the job and takes its break from 50 to 80 meanwhile
    let job = create_delivery_job_with_times("job", (10., 0.), vec![(100, 100)], 0.);
    let vehicle = VehicleType {
        shifts: vec![VehicleShift {
            start: ShiftStart { earliest: format_time(0.), latest: Some(format_time(0.)), location: (0., 0.).to_loc() },
            breaks: Some(vec![VehicleBreak::Required {
                time: VehicleRequiredBreakTime::ExactTime { earliest: format_time(50.), latest: format_time(50.) },
                duration: 30.,
            }]),
            ..create_default_vehicle_shift()
        }],
        ..create_hourly_vehicle("hourly", 10., Some(100.))
    };

    let solution = solve(create_problem(vec![job], vec![vehicle]));

    assert!(solution.unassigned.is_none());
    let tour = &solution.tours[0];
    assert!(tour.stops.iter().flat_map(|stop| stop.activities()).any(|activity| activity.activity_type == "break"));
    assert_eq!(tour.stops.last().unwrap().schedule().arrival, format_time(110.));
    assert_eq!(tour.statistic.cost, 10. + 10.);
}

#[test]
fn starts_from_an_initial_solution_with_its_cost() {
    let problem = create_problem(
        vec![create_delivery_job_with_duration("job", (10., 0.), 0.)],
        vec![create_hourly_vehicle("hourly", 10., Some(15.))],
    );
    let matrix = create_matrix_from_problem(&problem);
    let init_solution = solve(problem.clone());

    let solution = solve_with_init_solution(problem, Some(vec![matrix]), &init_solution, true);

    assert_eq!(init_solution.statistic.cost, 15.);
    assert_eq!(solution.statistic.cost, 15.);
}

#[test]
fn free_duration_is_read_and_written() {
    let costs: VehicleCosts =
        serde_json::from_str(r#"{"distance": 1, "time": 1, "freeDuration": 3600}"#).expect("cannot read costs");
    assert_eq!(costs.free_duration, Some(3600.));
    assert!(serde_json::to_string(&costs).unwrap().contains(r#""freeDuration":3600.0"#));

    let costs: VehicleCosts = serde_json::from_str(r#"{"distance": 1, "time": 1}"#).expect("cannot read costs");
    assert_eq!(costs.free_duration, None);
    assert!(!serde_json::to_string(&costs).unwrap().contains("freeDuration"));
}

#[test]
fn rejects_invalid_free_duration_when_reading() {
    let read_error_codes = |free_duration: Option<f64>| {
        let problem = create_problem(
            vec![create_delivery_job_with_duration("job", (10., 0.), 0.)],
            vec![create_hourly_vehicle("hourly", 10., free_duration)],
        );
        let matrix = create_matrix_from_problem(&problem);

        match (problem, vec![matrix]).read_pragmatic() {
            Ok(_) => vec![],
            Err(errors) => errors.errors.into_iter().map(|error| error.code).collect::<Vec<_>>(),
        }
    };

    assert_eq!(read_error_codes(Some(3600.)), Vec::<String>::new());
    assert_eq!(read_error_codes(Some(-1.)), vec!["E9309".to_string()]);
}

/// Solves the problem and checks the solution, and returns it with its cost as the objective calculates it.
fn solve_with_objective_cost(problem: Problem) -> (Solution, f64) {
    let (solution, cost, _) = solve_with_costs(problem);

    (solution, cost)
}

/// Solves the problem and checks the solution, and returns it with its cost as the objective calculates it for the
/// solution read back and as the solver reported it after post-processing.
fn solve_with_costs(problem: Problem) -> (Solution, f64, f64) {
    let matrix = create_matrix_from_problem(&problem);
    let core_problem = Arc::new((problem.clone(), vec![matrix.clone()]).read_pragmatic().expect("cannot read problem"));
    let environment = Arc::new(Environment {
        random: Arc::new(DefaultRandom::new_repeatable()),
        parallelism: Parallelism::new_with_cpus(4),
        ..Environment::default()
    });

    let core_solution = VrpConfigBuilder::new(core_problem.clone())
        .set_environment(environment.clone())
        .prebuild()
        .and_then(|config| config.with_max_generations(Some(200)).build())
        .map(|config| Solver::new(core_problem.clone(), config))
        .and_then(|solver| solver.solve())
        .expect("cannot solve the problem");
    let solution = create_solution(&core_problem, &core_solution, &Default::default());

    CheckerContext::new(core_problem.clone(), problem, Some(vec![matrix]), solution.clone())
        .and_then(|ctx| ctx.check())
        .expect("check failed");

    let solver_cost = core_solution.cost;
    let cost = InsertionContext::new_from_fixed_solution(core_problem, (core_solution, None), environment)
        .get_total_cost()
        .expect("no total cost");

    (solution, cost, solver_cost)
}

#[test]
fn keeps_required_break_and_time_windows_when_leaving_later() {
    // the vehicle can leave at 0 and waits for the jobs from 100 with its break meanwhile. Leaving at 90 instead
    // drives through the break, which then makes it late, but leaving by 70 still takes the break while it waits
    let jobs = vec![
        create_delivery_job_with_times("first", (10., 0.), vec![(100, 110)], 5.),
        create_delivery_job_with_times("second", (20., 0.), vec![(115, 135)], 5.),
        create_delivery_job_with_times("third", (30., 0.), vec![(130, 155)], 5.),
    ];
    let vehicle = VehicleType {
        shifts: vec![VehicleShift {
            breaks: Some(vec![VehicleBreak::Required {
                time: VehicleRequiredBreakTime::ExactTime { earliest: format_time(50.), latest: format_time(80.) },
                duration: 30.,
            }]),
            ..create_default_vehicle_shift()
        }],
        ..create_hourly_vehicle("hourly", 10., Some(100.))
    };

    let (solution, objective_cost) = solve_with_objective_cost(create_problem(jobs, vec![vehicle]));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 1);
    let activities = solution.tours[0].stops.iter().flat_map(|stop| stop.activities()).collect::<Vec<_>>();
    assert_eq!(activities.iter().filter(|activity| activity.activity_type == "break").count(), 1);
    let departure = parse_time(&solution.tours[0].stops[0].schedule().departure);
    assert!((69. ..=70.).contains(&departure), "left at {departure}");
    // the tour pays for the waiting it has after leaving
    let paid_duration = (solution.tours[0].statistic.duration as f64 - 100.).max(0.);
    assert_eq!(solution.statistic.cost, 10. + paid_duration);
    assert_eq!(solution.statistic.cost, objective_cost);
}

#[test]
fn does_not_pay_for_waiting_which_leaving_later_removes() {
    // the shift opens at 0 and the jobs at 100: leaving at 90, the tour takes 60, 30 of them paid, so 40 in all
    let jobs = [10., 20., 30.]
        .into_iter()
        .enumerate()
        .map(|(idx, location)| {
            create_delivery_job_with_times(&format!("job{idx}"), (location, 0.), vec![(100, 140)], 0.)
        })
        .collect();
    let vehicles = vec![create_hourly_vehicle("hourly", 10., Some(30.)), create_per_tour_vehicle("per_tour", 60.)];

    let solution = solve(create_problem(jobs, vehicles));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 1);
    assert_eq!(solution.tours[0].vehicle_id, "hourly_1");
    assert_eq!(solution.tours[0].statistic.duration, 60);
    assert_eq!(solution.statistic.cost, 40.);
}

#[test]
fn does_not_pay_for_a_break_which_leaving_later_avoids() {
    // leaving at 0, the vehicle takes its break while it waits for the jobs; leaving at 280, it has no break to take
    // and costs 20, less than the per tour vehicle
    let jobs = vec![
        create_delivery_job_with_times("first", (10., 0.), vec![(300, 310)], 0.),
        create_delivery_job_with_times("second", (20., 0.), vec![(300, 330)], 0.),
    ];
    let vehicle = VehicleType {
        shifts: vec![VehicleShift {
            breaks: Some(vec![VehicleBreak::Required {
                time: VehicleRequiredBreakTime::ExactTime { earliest: format_time(50.), latest: format_time(80.) },
                duration: 30.,
            }]),
            ..create_default_vehicle_shift()
        }],
        ..create_hourly_vehicle("hourly", 10., Some(30.))
    };
    let vehicles = vec![vehicle, create_per_tour_vehicle("per_tour", 50.)];

    let (solution, objective_cost) = solve_with_objective_cost(create_problem(jobs, vehicles));

    assert!(solution.unassigned.is_none());
    assert_eq!(solution.tours.len(), 1);
    let tour = &solution.tours[0];
    assert_eq!(tour.type_id, "hourly");
    assert!(parse_time(&tour.stops[0].schedule().departure) >= 280.);
    assert_eq!(tour.statistic.duration, 40);
    assert_eq!(solution.statistic.cost, 10. + 10.);
    assert_eq!(solution.statistic.cost, objective_cost);
}

parameterized_test! {charges_a_break_taken_before_leaving, free_duration, {
    charges_a_break_taken_before_leaving_impl(free_duration);
}}

charges_a_break_taken_before_leaving! {
    case01_free_duration: Some(10.),
    case02_no_free_duration: None,
}

fn charges_a_break_taken_before_leaving_impl(free_duration: Option<f64>) {
    // the vehicle leaves by 60 for a job which opens at 300, and its break has to start by 56, so the break is taken
    // at the start and the vehicle leaves after it, at 90, past the break's latest end
    let jobs = vec![create_delivery_job_with_times("job", (10., 0.), vec![(300, 400)], 0.)];
    let vehicle = VehicleType {
        shifts: vec![VehicleShift {
            start: ShiftStart { latest: Some(format_time(60.)), ..create_default_vehicle_shift().start },
            breaks: Some(vec![VehicleBreak::Required {
                time: VehicleRequiredBreakTime::ExactTime { earliest: format_time(50.), latest: format_time(56.) },
                duration: 30.,
            }]),
            ..create_default_vehicle_shift()
        }],
        ..create_hourly_vehicle("hourly", 10., free_duration)
    };

    let (solution, _, solver_cost) = solve_with_costs(create_problem(jobs, vec![vehicle]));

    let tour = &solution.tours[0];
    let breaks = tour.stops[0].activities().iter().filter(|activity| activity.activity_type == "break").count();
    assert_eq!(breaks, 1);
    assert_eq!(tour.statistic.times.break_time, 30);
    assert_eq!(solution.statistic.cost, solver_cost);
}
