use crate::checker::CheckerContext;
use crate::format::problem::*;
use crate::format::solution::{Solution, Tour};
use crate::helpers::*;
use std::sync::Arc;
use vrp_core::prelude::Float;

fn create_problem(jobs: Vec<Job>, vehicles: Vec<VehicleType>) -> Problem {
    Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles, ..create_default_fleet() },
        ..create_empty_problem()
    }
}

fn create_vehicle(id: &str, fixed: Float) -> VehicleType {
    VehicleType {
        costs: VehicleCosts { fixed: Some(fixed), ..create_default_vehicle_costs() },
        ..create_default_vehicle(id)
    }
}

fn create_init_tour(vehicle: &str, stops: &[(&str, (f64, f64))]) -> Tour {
    let jobs = stops.iter().enumerate().map(|(idx, (job_id, location))| {
        let time = idx as Float + 1.;
        StopBuilder::default()
            .coordinate(*location)
            .schedule_stamp(time, time)
            .load(vec![(stops.len() - idx - 1) as i32])
            .distance(idx as i64 + 1)
            .build_single(job_id, "delivery")
    });
    let start = StopBuilder::default().coordinate((0., 0.)).load(vec![stops.len() as i32]).build_departure();
    let end = StopBuilder::default().coordinate((0., 0.)).load(vec![0]).build_arrival();

    TourBuilder::default()
        .type_id(vehicle)
        .vehicle_id(&format!("{vehicle}_1"))
        .stops(std::iter::once(start).chain(jobs).chain(std::iter::once(end)).collect())
        .build()
}

fn get_job_ids_by_tour(solution: &Solution) -> Vec<Vec<String>> {
    let mut tours = solution
        .tours
        .iter()
        .map(|tour| {
            let mut ids = get_ids_from_tour(tour)
                .into_iter()
                .flatten()
                .filter(|id| id != "departure" && id != "arrival")
                .collect::<Vec<_>>();
            ids.sort();
            ids
        })
        .collect::<Vec<_>>();
    tours.sort();

    tours
}

#[test]
fn can_keep_values_apart_when_mixing_them_in_seeded_tour_is_cheaper() {
    let problem = create_problem(
        vec![
            create_delivery_job_with_compatibility("food", (1., 0.), "food"),
            create_delivery_job_with_compatibility("junk", (2., 0.), "junk"),
        ],
        vec![create_vehicle("cheap", 10.), create_vehicle("expensive", 1000.)],
    );
    let matrix = create_matrix_from_problem(&problem);
    let init_solution = SolutionBuilder::default().tour(create_init_tour("cheap", &[("food", (1., 0.))])).build();

    let solution = solve_with_init_solution(problem, Some(vec![matrix]), &init_solution, true);

    assert!(solution.unassigned.is_none());
    assert_eq!(get_job_ids_by_tour(&solution), vec![vec!["food"], vec!["junk"]]);
}

#[test]
fn can_unassign_job_when_only_seeded_tour_has_another_value() {
    let problem = create_problem(
        vec![
            create_delivery_job_with_compatibility("food", (1., 0.), "food"),
            create_delivery_job_with_compatibility("junk", (2., 0.), "junk"),
        ],
        vec![create_vehicle("cheap", 10.)],
    );
    let matrix = create_matrix_from_problem(&problem);
    let init_solution = SolutionBuilder::default().tour(create_init_tour("cheap", &[("food", (1., 0.))])).build();

    let solution = solve_with_init_solution(problem, Some(vec![matrix]), &init_solution, true);

    assert_eq!(get_job_ids_by_tour(&solution).into_iter().flatten().count(), 1);
    assert_eq!(solution.unassigned.iter().flatten().count(), 1);
    let reasons = solution.unassigned.iter().flatten().flat_map(|job| &job.reasons).collect::<Vec<_>>();
    assert!(reasons.iter().all(|reason| reason.code == "COMPATIBILITY_CONSTRAINT"));
}

fn create_food_food_junk_problem(relations: Option<Vec<Relation>>) -> (Problem, Solution) {
    let problem = create_problem(
        vec![
            create_delivery_job_with_compatibility("food1", (1., 0.), "food"),
            create_delivery_job_with_compatibility("food2", (2., 0.), "food"),
            create_delivery_job_with_compatibility("junk", (3., 0.), "junk"),
        ],
        vec![create_vehicle("cheap", 10.), create_vehicle("expensive", 1000.)],
    );
    let problem = Problem { plan: Plan { relations, ..problem.plan }, ..problem };
    let init_solution = SolutionBuilder::default()
        .tour(create_init_tour("cheap", &[("food1", (1., 0.)), ("food2", (2., 0.)), ("junk", (3., 0.))]))
        .build();

    (problem, init_solution)
}

fn create_relation(type_field: RelationType, jobs: Vec<&str>) -> Relation {
    Relation { type_field, jobs: to_strings(jobs), vehicle_id: "cheap_1".to_string(), shift_index: None }
}

#[test]
fn can_separate_values_mixed_in_init_solution() {
    let (problem, init_solution) = create_food_food_junk_problem(None);
    let matrix = create_matrix_from_problem(&problem);

    let solution = solve_with_init_solution(problem, Some(vec![matrix]), &init_solution, true);

    assert!(solution.unassigned.is_none());
    assert_eq!(get_job_ids_by_tour(&solution), vec![vec!["food1", "food2"], vec!["junk"]]);
}

#[test]
fn can_insert_job_separated_from_init_solution_in_one_pass() {
    let (problem, init_solution) = create_food_food_junk_problem(None);
    let matrix = create_matrix_from_problem(&problem);

    let solution = recreate_init_solution(problem, Some(vec![matrix]), &init_solution);

    assert!(solution.unassigned.is_none());
    assert_eq!(get_job_ids_by_tour(&solution), vec![vec!["food1", "food2"], vec!["junk"]]);
}

#[test]
fn can_keep_locked_job_when_values_are_mixed_in_init_solution() {
    let relations = vec![create_relation(RelationType::Any, vec!["junk"])];
    let (problem, init_solution) = create_food_food_junk_problem(Some(relations));
    let matrix = create_matrix_from_problem(&problem);

    let solution = solve_with_init_solution(problem, Some(vec![matrix]), &init_solution, true);

    assert!(solution.unassigned.is_none());
    assert_eq!(get_job_ids_by_tour(&solution), vec![vec!["food1", "food2"], vec!["junk"]]);
    let junk_tour = solution.tours.iter().find(|tour| tour.vehicle_id == "cheap_1").unwrap();
    assert!(get_ids_from_tour(junk_tour).iter().flatten().any(|id| id == "junk"));
}

#[test]
fn can_keep_and_report_locked_jobs_with_different_values() {
    let relations = vec![create_relation(RelationType::Strict, vec!["food1", "junk"])];
    let (problem, init_solution) = create_food_food_junk_problem(Some(relations));
    let matrix = create_matrix_from_problem(&problem);

    let from_scratch =
        solve_with_metaheuristic_and_iterations_without_check(problem.clone(), Some(vec![matrix.clone()]), 200);
    let seeded = solve_with_init_solution(problem.clone(), Some(vec![matrix.clone()]), &init_solution, false);

    [from_scratch, seeded].into_iter().for_each(|solution| {
        assert!(solution.unassigned.is_none());
        assert_eq!(get_job_ids_by_tour(&solution), vec![vec!["food1", "junk"], vec!["food2"]]);

        let core_problem = Arc::new((problem.clone(), vec![matrix.clone()]).read_pragmatic().unwrap());
        let result = CheckerContext::new(core_problem, problem.clone(), Some(vec![matrix.clone()]), solution)
            .and_then(|ctx| ctx.check());
        assert_eq!(result, Err(vec!["job compatibility is not respected in tours: 'cheap_1'/0: 'food,junk'".into()]));
    });
}
