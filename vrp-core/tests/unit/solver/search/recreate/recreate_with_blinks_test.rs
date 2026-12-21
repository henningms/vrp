use super::*;
use crate::construction::features::{CapacityFeatureBuilder, JobSkills, JobSkillsDimension, VehicleSkillsDimension};
use crate::helpers::construction::features::create_simple_demand;
use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
use crate::helpers::models::domain::{TestGoalContextBuilder, test_random};
use crate::helpers::models::problem::{
    FleetBuilder, TestSingleBuilder, TestVehicleBuilder, get_job_id, get_vehicle_id, test_driver, test_multi_with_id,
    test_multi_with_permutations,
};
use crate::helpers::models::solution::{ActivityBuilder, RouteBuilder, RouteContextBuilder};
use crate::helpers::utils::random::FakeRandom;
use crate::models::common::{Demand, SingleDimLoad, TimeWindow};
use crate::models::solution::Registry;
use crate::models::{ConstraintViolation, FeatureBuilder, FeatureConstraint, ViolationCode};
use std::sync::atomic::{AtomicUsize, Ordering};

struct StopAfterFirstPosition {
    activity_checks: Arc<AtomicUsize>,
}

impl FeatureConstraint for StopAfterFirstPosition {
    fn evaluate(&self, move_ctx: &MoveContext<'_>) -> Option<ConstraintViolation> {
        match move_ctx {
            MoveContext::Route { .. } => None,
            MoveContext::Activity { .. } => {
                self.activity_checks.fetch_add(1, Ordering::Relaxed);
                ConstraintViolation::fail(ViolationCode(42))
            }
        }
    }
}

#[test]
fn retries_only_skipped_initial_insertions_with_budget() {
    struct Reached;
    impl Quota for Reached {
        fn is_reached(&self) -> bool {
            true
        }
    }

    let evaluate = |initial: bool, exhausted: bool, sampled: bool| {
        let route_ctx = RouteContextBuilder::default().with_route(RouteBuilder::default().build()).build();
        let mut ctx = TestInsertionContextBuilder::default()
            .with_goal(TestGoalContextBuilder::with_transport_feature().build())
            .with_routes(vec![route_ctx])
            .build();
        if exhausted {
            Arc::make_mut(&mut ctx.environment).quota = Some(Arc::new(Reached));
        }
        let job = Job::Multi(test_multi_with_id(
            "rider",
            vec![
                TestSingleBuilder::default().location(Some(3)).build_shared(),
                TestSingleBuilder::default().location(Some(7)).build_shared(),
            ],
        ));
        let random = Arc::new(FakeRandom::new(vec![], vec![0.]));
        let op = RecreateWithBlinks::new_with_job_ordering(BlinkJobOrder::TimeWindowStart, sampled, random);
        let op = if initial { op.for_initial_solution() } else { op };
        let routes = ctx.solution.routes.iter().collect::<Vec<_>>();
        op.evaluator.evaluate_all(&ctx, &[&job], &routes, &op.leg_selection, op.result_selector.as_ref())
    };

    for sampled in [false, true] {
        assert_eq!(evaluate(true, false, sampled).as_success().unwrap().activities.len(), 2);
        assert!(evaluate(false, false, sampled).as_success().is_none());
        assert!(evaluate(true, true, sampled).as_success().is_none());
    }
}

#[test]
fn retry_still_checks_hard_constraints_and_reports_the_failed_job() {
    let activity_checks = Arc::new(AtomicUsize::new(0));
    let feature = FeatureBuilder::default()
        .with_name("reject-skipped")
        .with_constraint(StopAfterFirstPosition { activity_checks: activity_checks.clone() })
        .build()
        .unwrap();
    let goal = TestGoalContextBuilder::default().add_feature(feature).build();
    let route_ctx = RouteContextBuilder::default().with_route(RouteBuilder::default().build()).build();
    let ctx = TestInsertionContextBuilder::default().with_goal(goal).with_routes(vec![route_ctx]).build();
    let job = TestSingleBuilder::default().build_as_job_ref();
    let routes = ctx.solution.routes.iter().collect::<Vec<_>>();
    let random = Arc::new(FakeRandom::new(vec![], vec![0.]));
    let op = RecreateWithBlinks::new_with_defaults(random).for_initial_solution();
    let result = op.evaluator.evaluate_all(&ctx, &[&job], &routes, &op.leg_selection, op.result_selector.as_ref());
    assert!(matches!(result, InsertionResult::Failure(failure) if failure.job == Some(job)));
    assert_eq!(activity_checks.load(Ordering::Relaxed), 1);
}

#[test]
fn stops_evaluating_route_legs_after_terminal_failure() {
    let activity_checks = Arc::new(AtomicUsize::new(0));
    let stop_feature = FeatureBuilder::default()
        .with_name("stop-after-first-position")
        .with_constraint(StopAfterFirstPosition { activity_checks: activity_checks.clone() })
        .build()
        .unwrap();
    let goal = TestGoalContextBuilder::default().add_feature(stop_feature).build();
    let route = RouteBuilder::default().add_activities((0..3).map(|_| ActivityBuilder::default().build())).build();
    let route_ctx = RouteContextBuilder::default().with_route(route).build();
    let insertion_ctx = TestInsertionContextBuilder::default().with_goal(goal).with_routes(vec![route_ctx]).build();
    let job = TestSingleBuilder::default().build_as_job_ref();
    let routes = insertion_ctx.solution.routes.iter().collect::<Vec<_>>();
    let random = Arc::new(FakeRandom::new(vec![], vec![1.; 8]));
    let evaluator = BlinkInsertionEvaluator::new(0.01, random);

    let result = evaluator.evaluate_all(
        &insertion_ctx,
        &[&job],
        &routes,
        &LegSelection::Exhaustive,
        &BestResultSelector::default(),
    );

    assert!(matches!(result, InsertionResult::Failure(InsertionFailure { stopped: true, .. })));
    assert_eq!(activity_checks.load(Ordering::Relaxed), 1);
}

#[test]
fn evaluates_only_first_non_blinked_suffix_for_exhaustive_multi_job() {
    let goal = TestGoalContextBuilder::with_transport_feature().build();
    let route = RouteBuilder::default()
        .add_activities([5, 10, 15].into_iter().map(|location| ActivityBuilder::with_location(location).build()))
        .build();
    let route_ctx = RouteContextBuilder::default().with_route(route).build();
    let insertion_ctx = TestInsertionContextBuilder::default().with_goal(goal).with_routes(vec![route_ctx]).build();
    let job = Job::Multi(test_multi_with_id(
        "multi",
        vec![
            TestSingleBuilder::default().location(Some(3)).build_shared(),
            TestSingleBuilder::default().location(Some(7)).build_shared(),
        ],
    ));
    let routes = insertion_ctx.solution.routes.iter().collect::<Vec<_>>();
    let leg_selection = LegSelection::Exhaustive;
    let result_selector = BestResultSelector::default();
    let eval_ctx = EvaluationContext {
        goal: &insertion_ctx.problem.goal,
        job: &job,
        leg_selection: &leg_selection,
        result_selector: &result_selector,
    };
    let route_ctx = routes[0];
    let route_costs = eval_ctx.goal.estimate(&MoveContext::route(&insertion_ctx.solution, route_ctx, &job));
    let expected = eval_job_constraint_in_route(
        &eval_ctx,
        &insertion_ctx.solution,
        route_ctx,
        InsertionPosition::Concrete(1),
        route_costs,
        None,
    );
    // Blink past position zero, then evaluate position one's exhaustive suffix.
    // Exactly two random values prove the outer loop stops at that first evaluated
    // suffix; before this optimization, later suffixes exhaust the fake distribution.
    let random = Arc::new(FakeRandom::new(vec![], vec![0., 1.]));
    let evaluator = BlinkInsertionEvaluator::new(0.01, random);

    let result = evaluator.evaluate_all(&insertion_ctx, &[&job], &routes, &leg_selection, &result_selector);

    let success = result.as_success().expect("expected a feasible multi-job insertion");
    let expected = expected.as_success().expect("expected the first suffix to be feasible");
    let summarize = |success: &InsertionSuccess| {
        success
            .activities
            .iter()
            .map(|(activity, index)| (*index, activity.place.idx, activity.place.location))
            .collect::<Vec<_>>()
    };
    assert_eq!(success.cost, expected.cost);
    assert_eq!(summarize(success), summarize(expected));
    assert_eq!(success.activities.len(), 2);
}

#[test]
fn sampled_initial_blinks_reuse_only_fixed_order_suffixes_and_preserve_draws() {
    struct CountActivities(Arc<AtomicUsize>);
    impl FeatureConstraint for CountActivities {
        fn evaluate(&self, move_ctx: &MoveContext<'_>) -> Option<ConstraintViolation> {
            if matches!(move_ctx, MoveContext::Activity { .. }) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
            None
        }
    }

    let evaluate = |initial: bool, fixed: bool| {
        let checks = Arc::new(AtomicUsize::new(0));
        let feature = FeatureBuilder::default()
            .with_name("count")
            .with_constraint(CountActivities(checks.clone()))
            .build()
            .unwrap();
        let goal = TestGoalContextBuilder::with_transport_feature().add_feature(feature).build();
        let route = RouteBuilder::default()
            .add_activities([5, 10, 15].into_iter().map(|location| ActivityBuilder::with_location(location).build()))
            .build();
        let route_ctx = RouteContextBuilder::default().with_route(route).build();
        let ctx = TestInsertionContextBuilder::default().with_goal(goal).with_routes(vec![route_ctx]).build();
        let jobs = [3, 7].map(|loc| TestSingleBuilder::default().location(Some(loc)).build_shared()).to_vec();
        let job = Job::Multi(if fixed {
            test_multi_with_id("rider", jobs)
        } else {
            test_multi_with_permutations("rider", jobs, vec![vec![0, 1]])
        });
        let routes = ctx.solution.routes.iter().collect::<Vec<_>>();
        let mut draws = vec![1.; routes[0].route().tour.legs().count()];
        draws[0] = 0.;
        draws.push(0.);
        let random = Arc::new(FakeRandom::new(vec![], draws));
        let op = RecreateWithBlinks::new_with_job_ordering(BlinkJobOrder::TimeWindowEnd, true, random.clone());
        let op = if initial { op.for_initial_solution() } else { op };
        let result = op.evaluator.evaluate_all(&ctx, &[&job], &routes, &op.leg_selection, op.result_selector.as_ref());
        let success = result.as_success().unwrap();
        assert!(random.is_hit(0.01), "expected the sentinel after one draw per leg");
        let positions = success.activities.iter().map(|(_, leg)| *leg).collect::<Vec<_>>();
        ((success.cost.clone(), positions), checks.load(Ordering::Relaxed))
    };

    let (expected, baseline) = evaluate(false, true);
    let (actual, optimized) = evaluate(true, true);
    assert_eq!(actual, expected);
    assert!(optimized < baseline);
    assert_eq!(evaluate(true, false), (expected, baseline));
}

#[test]
fn sampled_suffix_cannot_be_reused_at_the_sampling_threshold() {
    let sampled = LegSelection::Stochastic(test_random());
    assert!(sampled.covers_multi_suffix(15));
    assert!(!sampled.covers_multi_suffix(16));
}

#[test]
fn orders_jobs_by_skill_scarcity_then_time_window_start() {
    let vehicle = |id: &str, skills: &[&str]| {
        let mut builder = TestVehicleBuilder::default();
        builder.id(id).dimens_mut().set_vehicle_skills(skills.iter().map(|skill| (*skill).to_string()).collect());
        builder.build()
    };
    let fleet = Arc::new(
        FleetBuilder::default()
            .add_driver(test_driver())
            .add_vehicles(vec![vehicle("v1", &["common", "rare"]), vehicle("v2", &["common"])])
            .with_group_key_fn(Box::new(|_| {
                Box::new(|actor| if get_vehicle_id(&actor.vehicle) == "v1" { 0 } else { 1 })
            }))
            .build(),
    );
    let registry = Registry::new(fleet.as_ref(), test_random());
    let mut insertion_ctx = TestInsertionContextBuilder::default().with_fleet(fleet).with_registry(registry).build();
    let job = |id: &str, start: f64, end: f64, skill: &str| {
        let mut builder = TestSingleBuilder::default();
        builder.id(id).times(vec![TimeWindow::new(start, end)]).dimens_mut().set_job_skills(JobSkills::new(
            Some(vec![skill.to_string()]),
            None,
            None,
        ));
        builder.build_as_job_ref()
    };
    insertion_ctx.solution.required = vec![
        job("common", 0., 100., "common"),
        job("scarce-late", 20., 40., "rare"),
        job("scarce-early", 10., 30., "rare"),
    ];

    SkillScarcityJobSelector::default().prepare(&mut insertion_ctx);

    assert_eq!(
        insertion_ctx.solution.required.iter().map(get_job_id).cloned().collect::<Vec<_>>(),
        vec!["scarce-early", "scarce-late", "common"]
    );
}

#[test]
fn counts_a_route_as_skill_compatible_only_when_every_one_of_group_is_met() {
    let vehicle = |id: &str, skills: &[&str]| {
        let mut builder = TestVehicleBuilder::default();
        builder.id(id).dimens_mut().set_vehicle_skills(skills.iter().map(|skill| (*skill).to_string()).collect());
        builder.build()
    };
    let fleet = Arc::new(
        FleetBuilder::default()
            .add_driver(test_driver())
            .add_vehicles(vec![vehicle("v1", &["driver", "lift"]), vehicle("v2", &["driver"])])
            .with_group_key_fn(Box::new(|_| {
                Box::new(|actor| if get_vehicle_id(&actor.vehicle) == "v1" { 0 } else { 1 })
            }))
            .build(),
    );
    let registry = Registry::new(fleet.as_ref(), test_random());
    let mut insertion_ctx = TestInsertionContextBuilder::default().with_fleet(fleet).with_registry(registry).build();
    let job = |id: &str, start: f64, skills: JobSkills| {
        let mut builder = TestSingleBuilder::default();
        builder.id(id).times(vec![TimeWindow::new(start, 100.)]).dimens_mut().set_job_skills(skills);
        builder.build_as_job_ref()
    };
    let groups = |groups: &[&[&str]]| {
        groups.iter().map(|group| group.iter().map(|skill| (*skill).to_string()).collect()).collect::<Vec<_>>()
    };
    insertion_ctx.solution.required = vec![
        job("any-vehicle", 0., JobSkills::new(Some(vec!["driver".to_string()]), None, None)),
        job("driver-and-lift", 10., JobSkills::new(None, Some(groups(&[&["driver"], &["ramp", "lift"]])), None)),
    ];

    SkillScarcityJobSelector::default().prepare(&mut insertion_ctx);

    assert_eq!(
        insertion_ctx.solution.required.iter().map(get_job_id).cloned().collect::<Vec<_>>(),
        vec!["driver-and-lift", "any-vehicle"]
    );
}

#[test]
fn does_not_share_compatible_route_count_between_different_one_of_groups() {
    let vehicle = |id: &str, skills: &[&str]| {
        let mut builder = TestVehicleBuilder::default();
        builder.id(id).dimens_mut().set_vehicle_skills(skills.iter().map(|skill| (*skill).to_string()).collect());
        builder.build()
    };
    let fleet = Arc::new(
        FleetBuilder::default()
            .add_driver(test_driver())
            .add_vehicles(vec![vehicle("v1", &["a"]), vehicle("v2", &["a", "b"])])
            .with_group_key_fn(Box::new(|_| {
                Box::new(|actor| if get_vehicle_id(&actor.vehicle) == "v1" { 0 } else { 1 })
            }))
            .build(),
    );
    let registry = Registry::new(fleet.as_ref(), test_random());
    let mut insertion_ctx = TestInsertionContextBuilder::default().with_fleet(fleet).with_registry(registry).build();
    let job = |id: &str, start: f64, groups: &[&[&str]]| {
        let groups = groups.iter().map(|group| group.iter().map(|skill| (*skill).to_string()).collect()).collect();
        let mut builder = TestSingleBuilder::default();
        builder.id(id).times(vec![TimeWindow::new(start, 100.)]).dimens_mut().set_job_skills(JobSkills::new(
            None,
            Some(groups),
            None,
        ));
        builder.build_as_job_ref()
    };
    insertion_ctx.solution.required = vec![job("a-or-b", 0., &[&["a", "b"]]), job("a-and-b", 10., &[&["a"], &["b"]])];

    SkillScarcityJobSelector::default().prepare(&mut insertion_ctx);

    assert_eq!(
        insertion_ctx.solution.required.iter().map(get_job_id).cloned().collect::<Vec<_>>(),
        vec!["a-and-b", "a-or-b"]
    );
}

#[test]
fn orders_jobs_by_route_capacity_scarcity_then_time_window_start() {
    let vehicle = |id: &str, capacity: i32| TestVehicleBuilder::default().id(id).capacity(capacity).build();
    let fleet = Arc::new(
        FleetBuilder::default()
            .add_driver(test_driver())
            .add_vehicles(vec![vehicle("large", 10), vehicle("small", 4)])
            .with_group_key_fn(Box::new(|_| {
                Box::new(|actor| if get_vehicle_id(&actor.vehicle) == "large" { 0 } else { 1 })
            }))
            .build(),
    );
    let goal = TestGoalContextBuilder::default()
        .add_feature(CapacityFeatureBuilder::<SingleDimLoad>::new("capacity").build().unwrap())
        .build();
    let registry = Registry::new(fleet.as_ref(), test_random());
    let mut insertion_ctx =
        TestInsertionContextBuilder::default().with_goal(goal).with_fleet(fleet).with_registry(registry).build();
    let job = |id: &str, start: f64, end: f64, demand: i32| {
        TestSingleBuilder::default()
            .id(id)
            .times(vec![TimeWindow::new(start, end)])
            .demand(Demand::pickup(demand))
            .build_as_job_ref()
    };
    insertion_ctx.solution.required =
        vec![job("common", 0., 100., 2), job("scarce-late", 20., 40., 8), job("scarce-early", 10., 30., 8)];

    RouteScarcityJobSelector::default().prepare(&mut insertion_ctx);

    assert_eq!(
        insertion_ctx.solution.required.iter().map(get_job_id).cloned().collect::<Vec<_>>(),
        vec!["scarce-early", "scarce-late", "common"]
    );
}

#[test]
fn can_sort_jobs_by_largest_demand_first() {
    let mut jobs = [1, 3, 2]
        .into_iter()
        .map(|demand| TestSingleBuilder::default().demand(create_simple_demand(demand)).build_as_job_ref())
        .collect::<Vec<_>>();

    sort_jobs_by_demand(&mut jobs);

    assert_eq!(jobs.iter().map(get_job_demand).collect::<Vec<_>>(), vec![3, 2, 1]);
}
