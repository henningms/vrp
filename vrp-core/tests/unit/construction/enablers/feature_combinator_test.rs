use super::*;
use crate::construction::enablers::TotalDistanceTourState;
use crate::construction::features::{create_activity_balanced_feature, create_distance_balanced_feature};
use crate::helpers::models::domain::TestGoalContextBuilder;
use crate::helpers::models::solution::{ActivityBuilder, RouteBuilder, RouteContextBuilder};

#[test]
fn can_keep_state_of_other_features_when_combined_one_accepts_route() {
    let combined = FeatureCombinator::default()
        .add_features(&[
            create_activity_balanced_feature("activities").unwrap(),
            create_distance_balanced_feature("distance").unwrap(),
        ])
        .combine()
        .unwrap();
    let goal = TestGoalContextBuilder::with_transport_feature().add_feature(combined).build();
    let mut route_ctx = RouteContextBuilder::default()
        .with_route(
            RouteBuilder::with_default_vehicle().add_activity(ActivityBuilder::with_location(10).build()).build(),
        )
        .build();

    goal.accept_route_state(&mut route_ctx);

    assert_eq!(route_ctx.state().get_total_distance().copied(), Some(20.));
}
