use super::*;
use crate::helpers::models::problem::TestSingleBuilder;
use crate::helpers::models::solution::test_actor_with_profile;
use crate::models::problem::Actor;
use rosomaxa::prelude::Float;
use std::sync::Arc;

#[test]
fn can_compute_regret_using_distinct_routes() {
    let actor_a = test_actor_with_profile(0);
    let actor_b = test_actor_with_profile(1);
    let successes =
        vec![create_success(1., actor_a.clone()), create_success(100., actor_a.clone()), create_success(5., actor_b)];

    let (regret, best) = get_regret(successes, 2).expect("cannot compute regret");

    assert_eq!(regret, InsertionCost::new(&[4.]));
    assert!(Arc::ptr_eq(&best.actor, &actor_a));
}

#[test]
fn can_compute_regret_when_number_of_routes_equals_rank() {
    let actor_a = test_actor_with_profile(0);
    let actor_b = test_actor_with_profile(1);
    let successes = vec![create_success(1., actor_a.clone()), create_success(5., actor_b)];

    let (regret, best) = get_regret(successes, 2).expect("cannot compute regret");

    assert_eq!(regret, InsertionCost::new(&[4.]));
    assert!(Arc::ptr_eq(&best.actor, &actor_a));
}

fn create_success(cost: Float, actor: Arc<Actor>) -> InsertionSuccess {
    InsertionSuccess {
        cost: InsertionCost::new(&[cost]),
        job: TestSingleBuilder::default().build_as_job_ref(),
        activities: Vec::default(),
        actor,
    }
}

#[test]
fn keeps_second_choices_even_when_one_job_wins_both_routes() {
    use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
    use crate::helpers::models::domain::TestGoalContextBuilder;
    use crate::models::{FeatureBuilder, FeatureObjective};

    struct Prices;
    impl FeatureObjective for Prices {
        fn fitness(&self, _: &InsertionContext) -> Float {
            0.
        }
        fn estimate(&self, move_ctx: &MoveContext<'_>) -> Float {
            let MoveContext::Route { route_ctx, job, .. } = move_ctx else { return 0. };
            let costs = match job.dimens().get_job_id().unwrap().as_str() {
                "flexible" => [1., 2.],
                _ => [3., 100.],
            };
            costs[route_ctx.route().actor.vehicle.profile.index]
        }
    }
    let prices = FeatureBuilder::default().with_name("prices").with_objective(Prices).build().unwrap();
    let mut ctx = TestInsertionContextBuilder::default()
        .with_goal(TestGoalContextBuilder::empty().add_feature(prices).build())
        .with_routes((0..2).map(|idx| RouteContext::new(test_actor_with_profile(idx))).collect())
        .build();
    ctx.solution.required =
        ["flexible", "scarce"].map(|id| TestSingleBuilder::default().id(id).build_as_job_ref()).to_vec();
    let routes = ctx.solution.routes.iter().collect::<Vec<_>>();
    let jobs = ctx.solution.required.iter().collect::<Vec<_>>();

    let result = RegretInsertionEvaluator::new(2, 2).evaluate_all(
        &ctx,
        &jobs,
        &routes,
        &LegSelection::Exhaustive,
        &BestResultSelector::default(),
    );
    let best = result.as_success().unwrap();
    assert_eq!(&best.job, jobs[1]);
    assert_eq!(best.actor.vehicle.profile.index, 0);
    assert_eq!(best.cost, InsertionCost::new(&[3.]));
}

#[test]
fn replaces_a_repeated_actor_without_counting_it_twice() {
    let a = test_actor_with_profile(0);
    let b = test_actor_with_profile(1);
    let c = test_actor_with_profile(2);
    let successes = vec![
        create_success(8., a.clone()),
        create_success(5., b),
        create_success(1., a.clone()),
        create_success(7., c),
    ];
    let (regret, best) = get_regret(successes, 2).unwrap();
    assert_eq!(regret, InsertionCost::new(&[4.]));
    assert!(Arc::ptr_eq(&best.actor, &a));
    assert!(get_regret([create_success(1., a.clone()), create_success(2., a)], 2).is_none());
}
