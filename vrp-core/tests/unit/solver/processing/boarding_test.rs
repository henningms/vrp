use super::*;
use crate::construction::enablers::update_route_schedule;
use crate::construction::features::JobDemandDimension;
use crate::construction::heuristics::RouteContext;
use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
use crate::helpers::models::domain::ProblemBuilder;
use crate::helpers::models::problem::TestSingleBuilder;
use crate::helpers::models::solution::{ActivityBuilder, test_actor};
use crate::models::common::{Demand, Schedule, TimeWindow};
use crate::models::problem::Multi;
use crate::models::{Lock, LockDetail, LockOrder, LockPosition};
use std::sync::Arc;

fn plan(first_request: Option<f64>, second_request: Option<f64>, outside: bool) -> (Problem, Solution) {
    let problem = ProblemBuilder::default().build();
    let mut rc = RouteContext::new(test_actor());
    let ride = |request: Option<f64>, outside: bool| {
        let mut pickup = TestSingleBuilder::default().build();
        pickup.dimens.set_job_demand(Demand::pudo_pickup(1));
        if let Some(time) = request {
            pickup.dimens.set_job_requested_times([(0, time)].into_iter().collect());
        }
        pickup.dimens.set_job_outside_ride_limit(outside);
        let mut delivery = TestSingleBuilder::default().build();
        delivery.dimens.set_job_demand(Demand::pudo_delivery(1));
        Multi::new_shared(vec![Arc::new(pickup), Arc::new(delivery)], Default::default())
    };
    let a = ride(first_request, false);
    let b = ride(second_request, outside);
    for (loc, single, lo, hi) in [
        (10, &a.jobs[0], 0., 55.),
        (20, &b.jobs[0], 0., 120.),
        (30, &a.jobs[1], 100., 200.),
        (40, &b.jobs[1], 0., 200.),
    ] {
        rc.route_mut().tour.insert_last(
            ActivityBuilder::with_location_tw_and_duration(loc, TimeWindow::new(lo, hi), 10.)
                .job(Some(single.clone()))
                .build(),
        );
    }
    update_route_schedule(&mut rc, problem.activity.as_ref(), problem.transport.as_ref());
    let ctx = TestInsertionContextBuilder::default().with_routes(vec![rc]).build();
    (problem, ctx.into())
}

#[test]
fn propagates_spare_time_back_through_pickups_and_respects_each_window() {
    let (problem, mut solution) = plan(Some(80.), Some(110.), false);
    let old = solution.routes[0].tour.deep_copy();
    assert_eq!(optimize_boarding(&problem, &mut solution), 2);
    let tour = &solution.routes[0].tour;
    assert_eq!(tour[1].schedule, Schedule::new(10., 65.)); // pickup closes at 55
    assert_eq!(tour[2].schedule, Schedule::new(75., 90.)); // 10 seconds to the delivery
    assert_eq!(tour[3].schedule, Schedule::new(100., 110.));
    assert_eq!(tour[4].schedule, old[4].schedule);
    assert_eq!(tour.end().unwrap().schedule, old.end().unwrap().schedule);
    assert_eq!(old[1].place.time.start, 0.);
    assert_eq!(optimize_boarding(&problem, &mut solution), 0);
}

#[test]
fn never_passes_the_requested_time_and_leaves_unrequested_pickups_alone() {
    let (problem, mut solution) = plan(None, Some(48.), false);
    assert_eq!(optimize_boarding(&problem, &mut solution), 1);
    let tour = &solution.routes[0].tour;
    assert_eq!(tour[1].schedule.departure, 20.);
    assert_eq!(tour[2].schedule.departure, 58.);
    assert_eq!(tour[3].schedule, Schedule::new(68., 110.));
}

#[test]
fn respects_companions_and_locked_jobs() {
    let (problem, mut solution) = plan(Some(50.), Some(70.), true);
    assert_eq!(optimize_boarding(&problem, &mut solution), 0);

    let (mut problem, mut solution) = plan(Some(50.), Some(70.), false);
    let job = solution.routes[0].tour[2].retrieve_job().unwrap();
    problem.locks.push(Arc::new(Lock {
        condition_fn: Arc::new(|_| true),
        details: vec![LockDetail::new(LockOrder::Strict, LockPosition::Fixed, vec![job])],
        is_lazy: false,
    }));
    assert_eq!(optimize_boarding(&problem, &mut solution), 0);
}

#[test]
fn keeps_original_pickup_when_a_later_departure_hits_traffic() {
    use crate::models::problem::{DurationOffsetTransportCost, DurationOffsets, OffsetProfile};

    let (mut problem, mut solution) = plan(None, Some(48.), false);
    let mut cells = vec![0; 41 * 41];
    cells[20 * 41 + 30] = 1;
    let delay = OffsetProfile::new(vec![(40., 0.), (58., 10.)]).unwrap();
    let offsets = DurationOffsets::new(41, [(0, cells, vec![delay])]).unwrap();
    problem.transport = Arc::new(DurationOffsetTransportCost::new(problem.transport.clone(), Arc::new(offsets)));
    assert_eq!(optimize_boarding(&problem, &mut solution), 0);
    assert_eq!(solution.routes[0].tour[2].schedule.departure, 40.);
}
