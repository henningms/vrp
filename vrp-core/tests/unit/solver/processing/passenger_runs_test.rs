use super::*;
use crate::construction::features::{JobSkills, JobSkillsDimension, VehicleSkillsDimension, create_skills_feature};
use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
use crate::helpers::models::domain::TestGoalContextBuilder;
use crate::helpers::models::problem::TestSingleBuilder;
use crate::helpers::models::solution::{ActivityBuilder, test_actor};
use crate::models::ViolationCode;
use crate::models::common::{Dimensions, Location, TimeWindow};
use crate::models::problem::Multi;
use std::sync::Arc;

// The second runs cross. Swapping them saves two 70-unit detours, provided
// the far vehicle can get back to 85 on time and has the right equipment.
fn crossing_runs(earliest: f64, requires_lift: bool) -> InsertionContext {
    let goal = TestGoalContextBuilder::with_transport_feature()
        .add_feature(create_skills_feature("skills", ViolationCode(2)).unwrap())
        .build();
    let route = |lift: bool, trips: [(Location, Location, f64); 2]| {
        let mut actor = test_actor();
        if lift {
            let vehicle = Arc::get_mut(&mut Arc::get_mut(&mut actor).unwrap().vehicle).unwrap();
            vehicle.dimens.set_vehicle_skills(["lift".to_string()].into_iter().collect());
        }
        let mut rc = RouteContext::new(actor);
        for (from, to, start) in trips {
            let mut dims = Dimensions::default();
            dims.set_job_passengers(if from == 85 { 2 } else { 1 });
            if requires_lift && from == 85 {
                dims.set_job_skills(JobSkills::new(Some(vec!["lift".to_string()]), None, None));
            }
            let jobs = [from, to]
                .into_iter()
                .map(|loc| TestSingleBuilder::default().location(Some(loc)).build_shared())
                .collect();
            let multi = Multi::new_shared(jobs, dims);
            for (i, (loc, time)) in [(from, start), (to, 0.)].into_iter().enumerate() {
                let activity = ActivityBuilder::with_location_and_tw(loc, TimeWindow::new(time, 1000.))
                    .job(Some(multi.jobs[i].clone()))
                    .build();
                rc.route_mut().tour.insert_last(activity);
            }
        }
        goal.accept_route_state(&mut rc);
        rc
    };
    let routes = vec![route(true, [(5, 10, 0.), (85, 90, earliest)]), route(false, [(95, 90, 0.), (15, 10, 0.)])];
    TestInsertionContextBuilder::default().with_goal(goal).with_routes(routes).build()
}

#[test]
fn assigns_the_larger_party_to_the_cheaper_vehicle_even_at_equal_distance() {
    let mut ctx = crossing_runs(0., false);
    let route = ctx.solution.routes[0].route_mut();
    let vehicle = Arc::get_mut(&mut Arc::get_mut(&mut route.actor).unwrap().vehicle).unwrap();
    vehicle.dimens.set_vehicle_per_passenger_cost(100.);
    ctx.problem.goal.accept_route_state(&mut ctx.solution.routes[0]);
    let before = ctx.get_total_cost().unwrap();
    assert_eq!(optimize_passenger_runs(&mut ctx), 1);
    assert_eq!(ctx.get_total_cost(), Some(before - 100.));
    assert_eq!(ctx.solution.routes[1].route().tour[3].place.location, 85);
}

#[test]
fn shortens_empty_legs_without_changing_passenger_service() {
    let mut ctx = crossing_runs(110., false);
    let before = ctx.deep_copy();
    assert_eq!(optimize_passenger_runs(&mut ctx), 1);
    assert!(ctx.get_total_cost().unwrap() < before.get_total_cost().unwrap());
    for r in 0..2 {
        let tour = &ctx.solution.routes[r].route().tour;
        assert_eq!(tour.job_count(), 2);
        for i in 1..=4 {
            let old = &before.solution.routes[if i <= 2 { r } else { 1 - r }].route().tour[i];
            assert_eq!(tour[i].retrieve_job(), old.retrieve_job());
            assert_eq!(tour[i].schedule.departure, old.schedule.departure);
            assert_eq!(
                tour[i].schedule.arrival.max(tour[i].place.time.start),
                old.schedule.arrival.max(old.place.time.start)
            );
        }
    }
    assert_eq!(optimize_passenger_runs(&mut ctx), 0);
}

#[test]
fn rejects_late_connections_missing_lifts_and_locked_assignments() {
    assert_eq!(optimize_passenger_runs(&mut crossing_runs(0., false)), 0);
    assert_eq!(optimize_passenger_runs(&mut crossing_runs(110., true)), 0);
    let mut ctx = crossing_runs(110., false);
    ctx.solution.locked.insert(ctx.solution.routes[0].route().tour[3].retrieve_job().unwrap());
    assert_eq!(optimize_passenger_runs(&mut ctx), 0);
}

#[test]
fn trims_only_waiting_before_the_first_pickup_within_the_allowed_start_interval() {
    for (latest, expected) in [(None, 15.), (Some(10.), 10.)] {
        let mut ctx = crossing_runs(110., false);
        let route = ctx.solution.routes[0].route_mut();
        Arc::get_mut(&mut route.actor).unwrap().detail.start.as_mut().unwrap().time.latest = latest;
        route.tour.get_mut(1).unwrap().place.time.start = 20.;
        ctx.problem.goal.accept_route_state(&mut ctx.solution.routes[0]);
        let before = ctx.solution.routes[0].route().tour.deep_copy();

        trim_initial_waits(&mut ctx);
        let after = &ctx.solution.routes[0].route().tour;
        assert_eq!(after[0].schedule.departure, expected);
        assert_eq!(after[1].schedule.departure, before[1].schedule.departure);
        for i in 2..before.total() {
            assert_eq!(after[i].schedule, before[i].schedule);
        }
    }
}
