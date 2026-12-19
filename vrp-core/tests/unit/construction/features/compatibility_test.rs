use super::*;
use crate::construction::enablers::FeatureCombinator;
use crate::construction::features::create_activity_balanced_feature;
use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
use crate::helpers::models::domain::TestGoalContextBuilder;
use crate::helpers::models::problem::TestSingleBuilder;
use crate::helpers::models::solution::{ActivityBuilder, RouteBuilder, RouteContextBuilder, RouteStateBuilder};
use std::sync::Arc;

const VIOLATION_CODE: ViolationCode = ViolationCode(1);
const DEFAULT_JOB_LOCATION: Location = 1;

fn create_feature() -> Feature {
    create_compatibility_feature("compatibility", VIOLATION_CODE).unwrap()
}

fn create_test_single(compatibility: Option<String>) -> Arc<Single> {
    let mut builder = TestSingleBuilder::default();

    if let Some(compatibility) = compatibility {
        builder.dimens_mut().set_job_compatibility(compatibility);
    }

    builder.location(Some(DEFAULT_JOB_LOCATION)).build_shared()
}

fn create_test_route_ctx(compatibility: Option<String>) -> RouteContext {
    RouteContextBuilder::default()
        .with_route(
            RouteBuilder::with_default_vehicle()
                .add_activity(
                    ActivityBuilder::with_location(1).job(Some(create_test_single(compatibility.clone()))).build(),
                )
                .build(),
        )
        .with_state(
            RouteStateBuilder::default()
                .set_route_state(|state| {
                    if let Some(compatibility) = &compatibility {
                        state.set_current_compatibility(TourCompatibility::Single(compatibility.clone()))
                    }
                })
                .build(),
        )
        .build()
}

parameterized_test! {can_use_compatibility, (job_compat, route_compat, expected), {
    can_use_compatibility_impl(job_compat, route_compat, expected);
}}

can_use_compatibility! {
    case_01: (Some("junk"), Some("food"), Some(())),
    case_02: (Some("junk"), None, None),
    case_03: (None, Some("junk"), None),
    case_04: (Some("food"), Some("food"), None),
}

fn can_use_compatibility_impl(job_compat: Option<&str>, route_compat: Option<&str>, expected: Option<()>) {
    let solution_ctx = TestInsertionContextBuilder::default()
        .with_routes(vec![create_test_route_ctx(route_compat.map(|v| v.to_string()))])
        .build()
        .solution;
    let job = Job::Single(create_test_single(job_compat.map(|v| v.to_string())));

    let result = create_feature()
        .constraint
        .unwrap()
        .evaluate(&MoveContext::route(&solution_ctx, &solution_ctx.routes[0], &job))
        .map(|_| ());

    assert_eq!(result, expected);
}

parameterized_test! {can_accept_route_state, (route_compat, expected), {
    can_accept_route_state_impl(route_compat, expected);
}}

can_accept_route_state! {
    case_01: (Some("junk"), Some("junk")),
    case_02: (None, None),
}

fn can_accept_route_state_impl(route_compat: Option<&str>, expected: Option<&str>) {
    let expected = expected.map(|v| v.to_string());
    let mut route_ctx = create_test_route_ctx(route_compat.map(|v| v.to_string()));
    let state = create_feature().state.unwrap();

    state.accept_route_state(&mut route_ctx);

    let result = route_ctx.state().get_current_compatibility().cloned();
    assert_eq!(result, expected.map(TourCompatibility::Single));
}

parameterized_test! {can_refresh_stale_route_in_accept_solution_state, (job_compats, route_compat, expected), {
    can_refresh_stale_route_in_accept_solution_state_impl(job_compats, route_compat, expected);
}}

can_refresh_stale_route_in_accept_solution_state! {
    case_01_route_without_state: (vec![None, Some("junk")], None, Some("junk")),
    case_02_last_job_with_value_is_removed: (vec![None], Some("junk"), None),
    case_03_value_is_replaced: (vec![Some("food")], Some("junk"), Some("food")),
    case_04_no_values: (vec![None], None, None),
}

fn can_refresh_stale_route_in_accept_solution_state_impl(
    job_compats: Vec<Option<&str>>,
    route_compat: Option<&str>,
    expected: Option<&str>,
) {
    let mut route_ctx = RouteContextBuilder::default()
        .with_route(
            RouteBuilder::with_default_vehicle()
                .add_activities(job_compats.into_iter().map(|compat| {
                    let single = create_test_single(compat.map(|v| v.to_string()));
                    ActivityBuilder::with_location(1).job(Some(single)).build()
                }))
                .build(),
        )
        .build();
    if let Some(compat) = route_compat {
        route_ctx.state_mut().set_current_compatibility(TourCompatibility::Single(compat.to_string()));
    }
    let mut solution_ctx = TestInsertionContextBuilder::default().with_routes(vec![route_ctx]).build().solution;

    create_feature().state.unwrap().accept_solution_state(&mut solution_ctx);

    let result = solution_ctx.routes[0].state().get_current_compatibility().cloned();
    assert_eq!(result, expected.map(|value| TourCompatibility::Single(value.to_string())));
}

#[test]
fn can_accept_another_value_after_last_job_with_value_is_removed() {
    let food = create_test_single(Some("food".to_string()));
    let junk = Job::Single(create_test_single(Some("junk".to_string())));
    let route_ctx = RouteContextBuilder::default()
        .with_route(
            RouteBuilder::with_default_vehicle()
                .add_activity(ActivityBuilder::with_location(1).job(Some(food.clone())).build())
                .add_activity(ActivityBuilder::with_location(1).job(Some(create_test_single(None))).build())
                .build(),
        )
        .build();
    let goal = TestGoalContextBuilder::default().add_feature(create_feature()).build();
    let mut insertion_ctx = TestInsertionContextBuilder::default().with_goal(goal).with_routes(vec![route_ctx]).build();
    let is_accepted = |insertion_ctx: &InsertionContext| {
        let solution_ctx = &insertion_ctx.solution;
        let move_ctx = MoveContext::route(solution_ctx, &solution_ctx.routes[0], &junk);

        insertion_ctx.problem.goal.evaluate(&move_ctx).is_none()
    };

    insertion_ctx.restore();
    assert!(!is_accepted(&insertion_ctx));

    assert!(insertion_ctx.solution.routes[0].route_mut().tour.remove(&Job::Single(food)));
    insertion_ctx.restore();
    assert!(is_accepted(&insertion_ctx));
}

parameterized_test! {can_accept_initial_solution, (jobs, expected, expected_state), {
    can_accept_initial_solution_impl(jobs, expected, expected_state);
}}

can_accept_initial_solution! {
    case_01_one_value: (vec![(Some("food"), false), (Some("food"), false), (None, false)], vec![0, 1, 2], single("food")),
    case_02_most_jobs: (vec![(Some("food"), false), (Some("junk"), false), (Some("junk"), false)], vec![1, 2], single("junk")),
    case_03_tie: (vec![(Some("junk"), false), (Some("food"), false), (None, false)], vec![1, 2], single("food")),
    case_04_locked: (
        vec![(Some("food"), false), (Some("food"), false), (Some("junk"), true), (None, false)],
        vec![2, 3],
        single("junk"),
    ),
    case_05_locked_with_different_values: (
        vec![(Some("food"), true), (Some("junk"), true), (Some("food"), false), (Some("toys"), false), (None, false)],
        vec![0, 1, 4],
        Some(TourCompatibility::Mixed),
    ),
}

fn single(value: &str) -> Option<TourCompatibility> {
    Some(TourCompatibility::Single(value.to_string()))
}

fn can_accept_initial_solution_impl(
    jobs: Vec<(Option<&str>, bool)>,
    expected: Vec<usize>,
    expected_state: Option<TourCompatibility>,
) {
    let singles = jobs.iter().map(|(compat, _)| create_test_single(compat.map(|v| v.to_string()))).collect::<Vec<_>>();
    let route_ctx = RouteContextBuilder::default()
        .with_route(
            RouteBuilder::with_default_vehicle()
                .add_activities(
                    singles.iter().map(|single| ActivityBuilder::with_location(1).job(Some(single.clone())).build()),
                )
                .build(),
        )
        .build();
    let mut solution_ctx = TestInsertionContextBuilder::default().with_routes(vec![route_ctx]).build().solution;
    solution_ctx.locked = singles
        .iter()
        .zip(&jobs)
        .filter(|(_, (_, is_locked))| *is_locked)
        .map(|(single, _)| Job::Single(single.clone()))
        .collect();
    let state = create_feature().state.unwrap();

    state.accept_initial_solution(&mut solution_ctx);
    state.accept_solution_state(&mut solution_ctx);

    let route_ctx = &solution_ctx.routes[0];
    singles.into_iter().map(Job::Single).enumerate().for_each(|(idx, job)| {
        let is_kept = expected.contains(&idx);
        assert_eq!(route_ctx.route().tour.contains(&job), is_kept, "job {idx}");
        assert_eq!(solution_ctx.unassigned.contains_key(&job), !is_kept, "job {idx}");
    });
    assert!(solution_ctx.unassigned.values().all(|info| matches!(info, UnassignmentInfo::Unknown)));
    assert_eq!(route_ctx.state().get_current_compatibility().cloned(), expected_state);
}

#[test]
fn can_accept_initial_solution_when_combined_with_another_feature() {
    let other = create_activity_balanced_feature("other").unwrap();
    let combined = FeatureCombinator::default().add_features(&[other, create_feature()]).combine().unwrap();
    let create_activity = |compat: &str| {
        ActivityBuilder::with_location(1).job(Some(create_test_single(Some(compat.to_string())))).build()
    };
    let route_ctx = RouteContextBuilder::default()
        .with_route(
            RouteBuilder::with_default_vehicle()
                .add_activities(["food", "junk"].into_iter().map(create_activity))
                .build(),
        )
        .build();
    let mut solution_ctx = TestInsertionContextBuilder::default().with_routes(vec![route_ctx]).build().solution;

    combined.state.unwrap().accept_initial_solution(&mut solution_ctx);

    assert_eq!(solution_ctx.routes[0].route().tour.job_count(), 1);
    assert_eq!(solution_ctx.unassigned.len(), 1);
}

#[test]
fn can_refuse_any_value_in_tour_with_different_values() {
    let mut route_ctx = create_test_route_ctx(None);
    route_ctx.state_mut().set_current_compatibility(TourCompatibility::Mixed);
    let solution_ctx = TestInsertionContextBuilder::default().with_routes(vec![route_ctx]).build().solution;
    let constraint = create_feature().constraint.unwrap();
    let evaluate = |compat: Option<&str>| {
        let job = Job::Single(create_test_single(compat.map(|v| v.to_string())));
        constraint.evaluate(&MoveContext::route(&solution_ctx, &solution_ctx.routes[0], &job))
    };

    assert_eq!(evaluate(Some("food")), ConstraintViolation::fail(VIOLATION_CODE));
    assert_eq!(evaluate(None), None);
}

parameterized_test! {can_merge_jobs, (source_compat, candidate_compat, expected), {
    can_merge_jobs_impl(source_compat, candidate_compat, expected);
}}

can_merge_jobs! {
    case_01: (Some("junk"), Some("junk"), Ok(Some("junk".to_string()))),
    case_02: (Some("junk"), Some("food"), Err(VIOLATION_CODE)),
    case_03: (Some("food"), Some("junk"), Err(VIOLATION_CODE)),
    case_04: (None, None, Ok(None)),
}

fn can_merge_jobs_impl(
    source_compat: Option<&str>,
    candidate_compat: Option<&str>,
    expected: Result<Option<String>, ViolationCode>,
) {
    let source = Job::Single(create_test_single(source_compat.map(|v| v.to_string())));
    let candidate = Job::Single(create_test_single(candidate_compat.map(|v| v.to_string())));
    let constraint = create_feature().constraint.unwrap();

    let result = constraint.merge(source, candidate).map(|job| job.dimens().get_job_compatibility().cloned());

    match (result, expected) {
        (Ok(_), Err(_)) => unreachable!("unexpected err result"),
        (Err(_), Ok(_)) => unreachable!("unexpected ok result"),
        (Err(res_code), Err(exp_code)) => assert_eq!(res_code, exp_code),
        (Ok(result), Ok(expected)) => assert_eq!(result, expected),
    }
}
