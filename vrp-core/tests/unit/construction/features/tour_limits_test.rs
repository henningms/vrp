use crate::construction::features::*;
use crate::helpers::models::problem::*;
use crate::helpers::models::solution::*;
use crate::models::common::Location;
use crate::models::problem::Job;
use std::sync::Arc;

mod activity {
    use super::*;
    use crate::helpers::construction::heuristics::TestInsertionContextBuilder;

    const VIOLATION_CODE: ViolationCode = ViolationCode(1);

    parameterized_test! {can_limit_by_job_activities, (activities, job_size, limit, expected), {
        can_limit_by_job_activities_impl(activities, job_size, limit, expected);
    }}

    can_limit_by_job_activities! {
        case01: (3, 1, Some(3), ConstraintViolation::fail(VIOLATION_CODE)),
        case02: (3, 1, None, None),
        case03: (2, 1, Some(3), None),

        case04: (2, 2, Some(3), ConstraintViolation::fail(VIOLATION_CODE)),
        case05: (2, 2, None, None),
        case06: (1, 2, Some(3), None),
    }

    fn can_limit_by_job_activities_impl(
        activities: usize,
        job_size: usize,
        limit: Option<usize>,
        expected: Option<ConstraintViolation>,
    ) {
        let job = if job_size == 1 {
            TestSingleBuilder::default().id("job1").build_as_job_ref()
        } else {
            Job::Multi(test_multi_job_with_locations((0..job_size).map(|idx| vec![Some(idx as Location)]).collect()))
        };
        let solution_ctx = TestInsertionContextBuilder::default().build().solution;
        let route_ctx = RouteContextBuilder::default()
            .with_route(
                RouteBuilder::default()
                    .with_vehicle(&test_fleet(), "v1")
                    .add_activities((0..activities).map(|idx| ActivityBuilder::with_location(idx).build()))
                    .build(),
            )
            .build();
        let constraint = create_activity_limit_feature("activity_limit", VIOLATION_CODE, Arc::new(move |_| limit))
            .unwrap()
            .constraint
            .unwrap();

        let result = constraint.evaluate(&MoveContext::route(&solution_ctx, &route_ctx, &job));

        assert_eq!(result, expected);
    }
}

mod traveling {
    use super::*;
    use crate::construction::enablers::{TotalDistanceTourState, TotalDurationTourState};
    use crate::construction::features::tour_limits::create_travel_limit_feature;
    use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
    use crate::models::common::*;
    use crate::models::problem::{Actor, TransportCost, TravelTime};
    use crate::models::solution::{Activity, Route};

    const DISTANCE_CODE: ViolationCode = ViolationCode(2);
    const DURATION_CODE: ViolationCode = ViolationCode(3);

    fn create_test_data(
        vehicle_id: &str,
        target: &str,
        limit: (Option<Distance>, Option<Duration>),
    ) -> (Feature, RouteContext) {
        create_test_data_with_route(
            vehicle_id,
            target,
            limit,
            vec![ActivityBuilder::with_location(50).build()],
            (50., 50.),
            TestTransportCost::new_shared(),
        )
    }

    fn create_test_data_with_route(
        vehicle_id: &str,
        target: &str,
        limit: (Option<Distance>, Option<Duration>),
        activities: Vec<Activity>,
        (total_distance, total_duration): (Distance, Duration),
        transport: Arc<dyn TransportCost>,
    ) -> (Feature, RouteContext) {
        let fleet = FleetBuilder::default().add_driver(test_driver()).add_vehicle(test_vehicle_with_id("v1")).build();
        let mut state = RouteState::default();
        state.set_total_distance(total_distance);
        state.set_total_duration(total_duration);
        let target = target.to_owned();
        let route_ctx = RouteContextBuilder::default()
            .with_route(RouteBuilder::default().with_vehicle(&fleet, vehicle_id).add_activities(activities).build())
            .with_state(state)
            .build();
        let tour_distance_limit = Arc::new({
            let target = target.clone();
            move |actor: &Actor| {
                if get_vehicle_id(actor.vehicle.as_ref()) == target.as_str() { limit.0 } else { None }
            }
        });
        let tour_duration_limit =
            Arc::new(
                move |actor: &Actor| {
                    if get_vehicle_id(actor.vehicle.as_ref()) == target.as_str() { limit.1 } else { None }
                },
            );
        let feature = create_travel_limit_feature(
            "travel_limit",
            transport,
            TestActivityCost::new_shared(),
            DISTANCE_CODE,
            DURATION_CODE,
            tour_distance_limit,
            tour_duration_limit,
        )
        .unwrap();

        (feature, route_ctx)
    }

    parameterized_test! {can_check_traveling_limits, (vehicle, target, location, limit, expected), {
        can_check_traveling_limits_impl(vehicle, target, location, limit, expected);
    }}

    can_check_traveling_limits! {
        case01: ("v1", "v1", 76, (Some(100.), None), ConstraintViolation::skip(DISTANCE_CODE)),
        case02: ("v1", "v1", 74, (Some(100.), None), None),
        case03: ("v1", "v2", 76, (Some(100.), None), None),

        case04: ("v1", "v1", 76, (None, Some(100.)), ConstraintViolation::skip(DURATION_CODE)),
        case05: ("v1", "v1", 74, (None, Some(100.)), None),
        case06: ("v1", "v2", 76, (None, Some(100.)), None),
    }

    fn can_check_traveling_limits_impl(
        vehicle: &str,
        target: &str,
        location: Location,
        limit: (Option<Distance>, Option<Duration>),
        expected: Option<ConstraintViolation>,
    ) {
        let (feature, route_ctx) = create_test_data(vehicle, target, limit);
        let solution_ctx = TestInsertionContextBuilder::default().build().solution;

        let result = feature.constraint.unwrap().evaluate(&MoveContext::activity(
            &solution_ctx,
            &route_ctx,
            &ActivityContext {
                index: 0,
                prev: &ActivityBuilder::with_location(50).build(),
                target: &ActivityBuilder::with_location(location).build(),
                next: Some(&ActivityBuilder::with_location(50).build()),
            },
        ));

        assert_eq!(result, expected);
    }

    parameterized_test! {can_consider_waiting_time, (first_job_end, expected), {
        can_consider_waiting_time_impl(first_job_end, expected);
    }}

    // the tour takes 100 and 175 with the target, which waits from 75 to 100 after the job at 50: leaving later
    // removes the waiting unless it makes that job late
    can_consider_waiting_time! {
        case01_after_fixed_job: (50., ConstraintViolation::skip(DURATION_CODE)),
        case02_after_flexible_job: (1000., None),
    }

    fn can_consider_waiting_time_impl(first_job_end: Timestamp, expected: Option<ConstraintViolation>) {
        let first_job = ActivityBuilder::with_location_and_tw(50, TimeWindow::new(50., first_job_end))
            .schedule(Schedule::new(50., 50.))
            .build();
        let (feature, route_ctx) = create_test_data_with_route(
            "v1",
            "v1",
            (None, Some(160.)),
            vec![first_job],
            (100., 100.),
            TestTransportCost::new_shared(),
        );
        let solution_ctx = TestInsertionContextBuilder::default().build().solution;
        let tour = &route_ctx.route().tour;

        let result = feature.constraint.unwrap().evaluate(&MoveContext::activity(
            &solution_ctx,
            &route_ctx,
            &ActivityContext {
                index: 1,
                prev: tour.get(1).unwrap(),
                target: &ActivityBuilder::with_location_and_tw(75, TimeWindow::new(100., 100.)).build(),
                next: tour.end(),
            },
        ));

        assert_eq!(result, expected);
    }

    parameterized_test! {can_check_first_activity_as_left_later, (window_start, limit, is_time_dependent, expected), {
        can_check_first_activity_as_left_later_impl(window_start, limit, is_time_dependent, expected);
    }}

    // the empty tour leaves at 0 and reaches 10 at 10, and a job there takes 10 to serve and 10 to drive back
    can_check_first_activity_as_left_later! {
        case01_no_waiting: (0., 30., false, None),
        case02_waiting_removed_by_leaving_later: (100., 30., false, None),
        case03_too_long_anyway: (100., 25., false, ConstraintViolation::skip(DURATION_CODE)),
        case04_travel_depends_on_the_departure: (100., 30., true, ConstraintViolation::skip(DURATION_CODE)),
    }

    fn can_check_first_activity_as_left_later_impl(
        window_start: Timestamp,
        limit: Duration,
        is_time_dependent: bool,
        expected: Option<ConstraintViolation>,
    ) {
        let transport = TestTransportCost::new_shared();
        let transport: Arc<dyn TransportCost> =
            if is_time_dependent { Arc::new(TimeDependentTransportCost(transport)) } else { transport };
        let (feature, route_ctx) =
            create_test_data_with_route("v1", "v1", (None, Some(limit)), vec![], (0., 0.), transport);
        let solution_ctx = TestInsertionContextBuilder::default().build().solution;
        let tour = &route_ctx.route().tour;

        let result = feature.constraint.unwrap().evaluate(&MoveContext::activity(
            &solution_ctx,
            &route_ctx,
            &ActivityContext {
                index: 0,
                prev: tour.start().unwrap(),
                target: &ActivityBuilder::with_location_tw_and_duration(10, TimeWindow::new(window_start, 1000.), 10.)
                    .build(),
                next: tour.end(),
            },
        ));

        assert_eq!(result, expected);
    }

    /// Reports travel times which depend on the departure, as timestamped matrices do, without changing them.
    struct TimeDependentTransportCost(Arc<dyn TransportCost>);

    impl TransportCost for TimeDependentTransportCost {
        fn duration_approx(&self, profile: &Profile, from: Location, to: Location) -> Duration {
            self.0.duration_approx(profile, from, to)
        }

        fn distance_approx(&self, profile: &Profile, from: Location, to: Location) -> Distance {
            self.0.distance_approx(profile, from, to)
        }

        fn duration(&self, route: &Route, from: Location, to: Location, travel_time: TravelTime) -> Duration {
            self.0.duration(route, from, to, travel_time)
        }

        fn distance(&self, route: &Route, from: Location, to: Location, travel_time: TravelTime) -> Distance {
            self.0.distance(route, from, to, travel_time)
        }

        fn size(&self) -> usize {
            self.0.size()
        }

        fn has_time_dependent_durations(&self) -> bool {
            true
        }
    }
}

mod notify_failure {
    use super::super::*;
    use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
    use crate::helpers::models::domain::test_random;
    use crate::helpers::models::problem::*;
    use crate::models::solution::Registry;

    fn create_limit_state() -> TravelLimitState {
        TravelLimitState {
            tour_duration_limit_fn: Arc::new(|actor: &Actor| {
                let id = actor.vehicle.dimens.get_vehicle_id().unwrap();
                if actor.vehicle.dimens.get_vehicle_id().unwrap().contains("limit") {
                    println!("return Some(100): {id}");
                    Some(100.)
                } else {
                    println!("return None: {id}");
                    None
                }
            }),
            transport: TestTransportCost::new_shared(),
            activity: TestActivityCost::new_shared(),
        }
    }

    fn create_solution_context(vehicle_ids: &[&str]) -> SolutionContext {
        let fleet = FleetBuilder::default()
            .add_driver(test_driver_with_costs(empty_costs()))
            .add_vehicles(vehicle_ids.iter().map(|id| TestVehicleBuilder::default().id(id).build()).collect())
            .build();

        TestInsertionContextBuilder::default()
            .with_registry(Registry::new(&fleet, test_random()))
            .with_fleet(Arc::new(fleet))
            .build()
            .solution
    }

    #[test]
    fn assigns_job_to_vehicle_with_duration_limit() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        // create job with time window that require departure time adjustment
        let job1 = SingleBuilder::default()
            .id("job1")
            .location(10)?
            .times(vec![TimeWindow::new(110., 200.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job1]);

        assert!(result, "should return true when successfully handling failure");
        assert_eq!(solution_ctx.routes.len(), 1, "should add one route to solution context");
        assert_eq!(solution_ctx.routes[0].route().tour[0].schedule.departure, 190., "should adjust departure time");
        Ok(())
    }

    #[test]
    fn assigns_job_to_vehicle_with_duration_limit_and_late_job_time_window() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        // create job with time window that require departure time adjustment
        let job1 = SingleBuilder::default()
            .id("job1")
            .location(10)?
            .times(vec![TimeWindow::new(110., 2000.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job1]);

        assert!(result, "should return true when successfully handling failure");
        assert_eq!(solution_ctx.routes.len(), 1, "should add one route to solution context");
        assert_eq!(solution_ctx.routes[0].route().tour[0].schedule.departure, 100., "should adjust departure time");
        Ok(())
    }

    #[test]
    fn returns_false_when_no_vehicle_with_duration_limit() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1", "v2"]);

        let job1 = SingleBuilder::default()
            .id("job1")
            .location(10)?
            .times(vec![TimeWindow::new(110., 200.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job1]);

        assert!(!result, "should return false when no vehicle with duration limit is available");
        assert_eq!(solution_ctx.routes.len(), 0, "should not add any route to solution context");
        Ok(())
    }

    #[test]
    fn returns_false_when_have_empty_routes_with_duration_limits() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit", "v2_limit"]);

        // Add a route with duration limit to solution context
        let actor = solution_ctx.registry.next_route().map(|route_ctx| route_ctx.route().actor.clone()).next().unwrap();
        let mut route_ctx = solution_ctx.registry.get_route(&actor).unwrap();
        route_ctx.state_mut().set_limit_duration(100.);
        solution_ctx.routes.push(route_ctx);

        let job1 = SingleBuilder::default()
            .id("job1")
            .location(10)?
            .times(vec![TimeWindow::new(110., 200.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[0], &[job1]);

        assert!(!result, "should return false when routes with duration limits already exist");
        assert_eq!(solution_ctx.routes.len(), 1, "should not add any additional route");
        Ok(())
    }

    #[test]
    fn returns_true_when_routes_have_no_limits() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit", "v2"]);

        // add a route without duration limit to solution context
        let actor = solution_ctx
            .registry
            .resources()
            .available()
            .find(|actor| actor.vehicle.dimens.get_vehicle_id().unwrap().contains("v2"))
            .unwrap();
        solution_ctx.routes.push(solution_ctx.registry.get_route(&actor).unwrap());

        let job1 = SingleBuilder::default()
            .id("job1")
            .location(10)?
            .times(vec![TimeWindow::new(110., 200.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[0], &[job1]);

        assert!(result, "should return true when has routes without duration limits");
        assert_eq!(solution_ctx.routes.len(), 2, "should add an additional route");
        assert_eq!(solution_ctx.registry.next_route().count(), 0, "should remove used actor from available");
        Ok(())
    }

    #[test]
    fn handles_multiple_jobs_with_different_time_windows() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        let job1 =
            SingleBuilder::default().id("job1").location(20)?.times(vec![TimeWindow::new(50., 80.)])?.build_as_job()?;

        let job2 = SingleBuilder::default()
            .id("job2")
            .location(10)?
            .times(vec![TimeWindow::new(110., 200.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job1, job2]);

        assert!(result, "should return true when successfully handling failure");
        assert_eq!(solution_ctx.routes.len(), 1, "should add one route to solution context");
        Ok(())
    }

    #[test]
    fn handles_job_with_multiple_time_windows() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        let job = SingleBuilder::default()
            .id("job1")
            .location(10)?
            .times(vec![TimeWindow::new(1100., 2000.), TimeWindow::new(110., 200.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job]);

        assert!(result, "should return true when successfully handling failure");
        assert_eq!(solution_ctx.routes.len(), 1, "should add one route to solution context");
        Ok(())
    }

    #[test]
    fn handles_jobs_with_no_time_windows() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        // Create job with no time windows
        let job = SingleBuilder::default().id("job1").location(10)?.times(vec![])?.build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job]);

        assert!(!result, "should return false when job has no time windows");
        assert!(solution_ctx.routes.is_empty(), "should not add any route to solution context");
        Ok(())
    }

    #[test]
    fn handles_jobs_with_max_time_window() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        // Create job with max time window
        let job = SingleBuilder::default().id("job1").location(10)?.times(vec![TimeWindow::max()])?.build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job]);

        assert!(!result, "should return false when job has max time window");
        assert!(solution_ctx.routes.is_empty(), "should not add any route to solution context");
        Ok(())
    }

    #[test]
    fn handles_job_outside_vehicle_shift_time() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1", "v2"]);

        // NOTE default shift time is [0, 1000]
        let job1 = SingleBuilder::default()
            .id("job1")
            .location(10)?
            .times(vec![TimeWindow::new(1100., 2000.)])?
            .build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job1]);

        assert!(!result, "should return false when job is outside vehicle shift time");
        assert_eq!(solution_ctx.routes.len(), 0, "should not add any route to solution context");
        Ok(())
    }

    #[test]
    fn handles_multi_jobs() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        // create multi job
        let single1 =
            SingleBuilder::default().id("s1").location(10)?.times(vec![TimeWindow::new(50., 80.)])?.build()?;

        let single2 =
            SingleBuilder::default().id("s2").location(20)?.times(vec![TimeWindow::new(110., 200.)])?.build()?;

        let job = MultiBuilder::default().id("job1").add_job(single1).add_job(single2).build_as_job()?;

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[job]);

        assert!(result, "should return true when successfully handling multi job");
        assert_eq!(solution_ctx.routes.len(), 1, "should add one route to solution context");
        Ok(())
    }

    #[test]
    fn handles_empty_jobs_list() -> GenericResult<()> {
        let mut solution_ctx = create_solution_context(&["v1_limit"]);

        let result = create_limit_state().notify_failure(&mut solution_ctx, &[], &[]);

        assert!(!result, "should return false with empty jobs list");
        assert_eq!(solution_ctx.routes.len(), 0, "should not add any route to solution context");
        Ok(())
    }
}

mod state {
    use super::super::*;
    use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
    use crate::helpers::models::domain::TestGoalContextBuilder;
    use crate::helpers::models::problem::*;
    use crate::helpers::models::solution::{ActivityBuilder, RouteBuilder, RouteContextBuilder};
    use crate::models::common::{TimeInterval, TimeWindow};
    use crate::models::problem::{VehicleDetail, VehiclePlace};

    #[test]
    fn can_respect_duration_limit_when_receding_departure_of_route_without_state() {
        let (transport, activity) = (TestTransportCost::new_shared(), TestActivityCost::new_shared());
        let limit = 30.;
        let fleet = FleetBuilder::default()
            .add_driver(test_driver())
            .add_vehicle(Vehicle {
                details: vec![VehicleDetail {
                    start: Some(VehiclePlace { location: 0, time: TimeInterval { earliest: Some(0.), latest: None } }),
                    ..test_vehicle_detail()
                }],
                ..test_vehicle_with_id("v1")
            })
            .build();
        let mut route = RouteBuilder::default()
            .with_vehicle(&fleet, "v1")
            .add_activity(ActivityBuilder::with_location_and_tw(10, TimeWindow::new(60., 100.)).build())
            .build();
        route.tour.get_mut(0).unwrap().schedule.departure = 50.;
        let limit_feature = create_travel_limit_feature(
            "travel_limit",
            transport.clone(),
            activity.clone(),
            ViolationCode(2),
            ViolationCode(3),
            Arc::new(|_| None),
            Arc::new(move |_| Some(limit)),
        )
        .unwrap();
        let goal = TestGoalContextBuilder::with_transport_feature().add_feature(limit_feature).build();
        let mut insertion_ctx = TestInsertionContextBuilder::default()
            .with_goal(goal)
            .with_routes(vec![RouteContextBuilder::default().with_route(route).build()])
            .build();
        insertion_ctx.restore();

        let route_ctx = &mut insertion_ctx.solution.routes[0];
        assert_eq!(route_ctx.state().get_total_duration().copied(), Some(20.));
        recede_departure_time(route_ctx, activity.as_ref(), transport.as_ref());

        assert_eq!(route_ctx.state().get_total_duration().copied(), Some(limit));
    }
}
