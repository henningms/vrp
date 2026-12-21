use super::*;
use crate::construction::features::capacity::JobDemandDimension;
use crate::helpers::models::problem::*;
use crate::helpers::models::solution::*;

const INTERVAL_LOCATION: Location = 15;

fn create_fast_service_feature(reload_filter_enabled: bool) -> Feature {
    FastServiceFeatureBuilder::new("fast_service")
        .set_transport(TestTransportCost::new_shared())
        .set_activity(TestActivityCost::new_shared())
        .set_is_filtered_job(move |job| {
            if reload_filter_enabled {
                job.as_single()
                    .iter()
                    .flat_map(|single| single.places.iter())
                    .any(|p| p.location == Some(INTERVAL_LOCATION))
            } else {
                false
            }
        })
        .set_demand_type_fn(|single| {
            single.dimens.get_job_demand().map(|demand: &Demand<SingleDimLoad>| demand.get_type())
        })
        .build()
        .unwrap()
}

mod local_estimation {
    use super::*;
    use crate::helpers::construction::features::{create_simple_demand, create_simple_dynamic_demand};
    use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
    use crate::models::solution::Activity;
    use std::iter::once;

    fn run_estimation_test_case<T>(test_case: InsertionTestCase<T>, job: Arc<Single>, activities: Vec<Activity>) {
        let reload_filter_enabled = false;
        let InsertionTestCase { target_index, target_location, end_time, expected_cost, .. } = test_case;
        let (objective, state) = {
            let feature = create_fast_service_feature(reload_filter_enabled);
            (feature.objective.unwrap(), feature.state.unwrap())
        };
        let mut route_ctx = RouteContextBuilder::default()
            .with_route(
                RouteBuilder::default()
                    .with_start(ActivityBuilder::default().job(None).build())
                    .with_end(ActivityBuilder::default().job(None).schedule(Schedule::new(end_time, end_time)).build())
                    .add_activities(activities)
                    .build(),
            )
            .build();
        state.accept_route_state(&mut route_ctx);
        let solution_ctx = TestInsertionContextBuilder::default().build().solution;
        let activity_ctx = ActivityContext {
            index: target_index - 1,
            prev: route_ctx.route().tour.get(target_index - 1).unwrap(),
            target: &ActivityBuilder::with_location(target_location).job(Some(job)).build(),
            next: route_ctx.route().tour.get(target_index),
        };

        let result = objective.estimate(&MoveContext::activity(&solution_ctx, &route_ctx, &activity_ctx));

        assert_eq!(result, expected_cost);
    }

    struct InsertionTestCase<T> {
        target_index: usize,
        target_location: Location,
        demand: i32,
        activities: Vec<T>,
        end_time: Timestamp,
        expected_cost: Cost,
    }

    parameterized_test! {can_estimate_single_job_insertion_without_reload, test_case_data, {
        can_estimate_single_job_insertion_without_reload_impl(test_case_data);
    }}

    can_estimate_single_job_insertion_without_reload! {
        case01_delivery_deviate_route: InsertionTestCase {
            target_index: 1, target_location: 15, demand: -1, activities: vec![10, 20], end_time: 40., expected_cost: 15.,
        },
        case02_delivery_along_route: InsertionTestCase {
            target_index: 2, target_location: 15, demand: -1, activities: vec![10, 20], end_time: 40., expected_cost: 15.,
        },

        case03_pickup_deviate_route: InsertionTestCase {
            target_index: 1, target_location: 15, demand: 1, activities: vec![10, 20], end_time: 40., expected_cost: 35.,
        },
        case04_pickup_along_route: InsertionTestCase {
            target_index: 2, target_location: 15, demand: 1, activities: vec![10, 20], end_time: 40., expected_cost: 25.,
        },
    }

    fn can_estimate_single_job_insertion_without_reload_impl(test_case: InsertionTestCase<Location>) {
        let job = TestSingleBuilder::default()
            .location(Some(test_case.target_location))
            .demand(create_simple_demand(test_case.demand))
            .build_shared();
        let activities = test_case.activities.iter().map(|l| ActivityBuilder::with_location(*l).build()).collect();

        run_estimation_test_case(test_case, job, activities);
    }

    #[test]
    fn fast_service_counts_waiting_and_service_once() {
        let ctx = TestInsertionContextBuilder::default().with_routes(vec![RouteContext::new(test_actor())]).build();
        let route = &ctx.solution.routes[0];
        let tour = &route.route().tour;
        let target = ActivityBuilder::with_location_tw_and_duration(5, TimeWindow::new(20., 100.), 60.).build();
        let insertion = ActivityContext { index: 0, prev: &tour[0], target: &target, next: tour.get(1) };
        let objective = create_fast_service_feature(false).objective.unwrap();

        assert_eq!(objective.estimate(&MoveContext::activity(&ctx.solution, route, &insertion)), 80.);
    }

    #[test]
    fn job_duration_counts_arrival_delay_even_when_waiting_absorbs_it() {
        use crate::construction::enablers::update_route_schedule;

        let feature =
            create_job_duration_feature("duration", TestTransportCost::new_shared(), TestActivityCost::new_shared())
                .unwrap();
        let state = feature.state.unwrap();
        let objective = feature.objective.unwrap();
        let mut ctx = TestInsertionContextBuilder::default().with_routes(vec![RouteContext::new(test_actor())]).build();
        let rider = test_multi_job_with_locations(vec![vec![Some(10)], vec![Some(40)]]);
        let route = &mut ctx.solution.routes[0];
        for (single, loc, start) in [(&rider.jobs[0], 10, 0.), (&rider.jobs[1], 40, 100.)] {
            route.route_mut().tour.insert_last(
                ActivityBuilder::with_location_and_tw(loc, TimeWindow::new(start, 200.))
                    .job(Some(single.clone()))
                    .build(),
            );
        }
        update_route_schedule(route, &TestActivityCost::default(), &TestTransportCost::default());
        state.accept_route_state(route);
        let route = &ctx.solution.routes[0];
        let tour = &route.route().tour;
        // A single stop before both endpoints shifts the whole ride. In the middle
        // it delays arrival at the delivery, even though service still starts at 100.
        for (index, loc, expected) in [(0, 5, 0.), (1, 20, 15.), (2, 50, 0.)] {
            let target = ActivityBuilder::with_location_tw_and_duration(loc, TimeWindow::new(0., 200.), 15.).build();
            let insertion = ActivityContext { index, prev: &tour[index], target: &target, next: tour.get(index + 1) };
            assert_eq!(objective.estimate(&MoveContext::activity(&ctx.solution, route, &insertion)), expected);
        }
    }

    #[test]
    fn accumulated_estimates_match_the_change_in_ride_time_for_both_jobs() {
        use crate::construction::enablers::update_route_schedule;

        let feature =
            create_job_duration_feature("duration", TestTransportCost::new_shared(), TestActivityCost::new_shared())
                .unwrap();
        let state = feature.state.unwrap();
        let objective = feature.objective.unwrap();
        let mut ctx = TestInsertionContextBuilder::default().with_routes(vec![RouteContext::new(test_actor())]).build();
        let original = test_multi_job_with_locations(vec![vec![Some(10)], vec![Some(40)]]);
        let inserted = test_multi_job_with_locations(vec![vec![Some(15)], vec![Some(20)], vec![Some(30)]]);
        let refresh = |rc: &mut RouteContext| {
            update_route_schedule(rc, &TestActivityCost::default(), &TestTransportCost::default());
            state.accept_route_state(rc);
        };
        let route = &mut ctx.solution.routes[0];
        for (single, loc) in original.jobs.iter().zip([10, 40]) {
            route.route_mut().tour.insert_last(ActivityBuilder::with_location(loc).job(Some(single.clone())).build());
        }
        refresh(route);
        let before = objective.fitness(&ctx);
        let mut delta = 0.;
        for (i, (loc, duration)) in [(15, 5.), (20, 7.), (30, 11.)].into_iter().enumerate() {
            let target = ActivityBuilder::with_location_tw_and_duration(loc, TimeWindow::new(0., 1000.), duration)
                .job(Some(inserted.jobs[i].clone()))
                .build();
            let route = &ctx.solution.routes[0];
            let index = i + 1;
            let tour = &route.route().tour;
            let insertion = ActivityContext { index, prev: &tour[index], target: &target, next: tour.get(index + 1) };
            delta += objective.estimate(&MoveContext::activity(&ctx.solution, route, &insertion));
            let route = &mut ctx.solution.routes[0];
            route.route_mut().tour.insert_at(target, index + 1);
            refresh(route);
        }
        // Existing rider incurs 23 seconds of delay. New ride spans 15 driving and 7 servicing.
        assert_eq!(delta, 23. + 22.);
        assert_eq!(delta, objective.fitness(&ctx) - before);
    }

    parameterized_test! {can_estimate_multi_job_insertion_without_reload, test_case_data, {
        can_estimate_multi_job_insertion_without_reload_impl(test_case_data);
    }}

    can_estimate_multi_job_insertion_without_reload! {
        case01_start_next_activity: InsertionTestCase {
            target_index: 1, target_location: 15, demand: 1, activities: vec![(10, Some(-1)), (20, None)], end_time: 40., expected_cost: 5.,
        },
        case02_start_skip_activity: InsertionTestCase {
            target_index: 1, target_location: 15, demand: 1, activities: vec![(10, None), (20, Some(-1))], end_time: 40., expected_cost: 15.,
        },

        case03_end_prev_activity: InsertionTestCase {
            target_index: 3, target_location: 15, demand: -1, activities: vec![(10, Some(1)), (20, None)], end_time: 40., expected_cost: 15.,
        },
        case04_end_prev_activity: InsertionTestCase {
            target_index: 2, target_location: 15, demand: -1, activities: vec![(10, Some(1)), (20, None)], end_time: 40., expected_cost: 5.,
        },
    }

    fn can_estimate_multi_job_insertion_without_reload_impl(test_case: InsertionTestCase<(Location, Option<i32>)>) {
        let job = TestSingleBuilder::default()
            .location(Some(test_case.target_location))
            .demand(create_simple_dynamic_demand(test_case.demand))
            .build_shared();
        let jobs = test_case.activities.iter().filter_map(|(l, demand)| demand.map(|d| (l, d))).map(|(l, d)| {
            TestSingleBuilder::default().location(Some(*l)).demand(create_simple_dynamic_demand(d)).build_shared()
        });
        let jobs = once(job).chain(jobs).collect::<Vec<_>>();
        let multi = Multi::new_shared(jobs, Default::default());
        let activities = test_case
            .activities
            .iter()
            .fold((1, Vec::default()), |(idx, mut activities), (l, demand)| {
                let (idx, activity) = if demand.is_some() {
                    let job = multi.jobs[idx].clone();
                    let activity = ActivityBuilder::with_location(*l).job(Some(job)).build();
                    (idx + 1, activity)
                } else {
                    (idx, ActivityBuilder::with_location(*l).build())
                };
                activities.push(activity);

                (idx, activities)
            })
            .1;

        run_estimation_test_case(test_case, multi.jobs[0].clone(), activities);
        drop(multi);
    }
}

mod global_estimation {
    use super::*;
    use crate::construction::enablers::get_route_intervals;
    use crate::helpers::construction::heuristics::TestInsertionContextBuilder;

    #[test]
    fn can_get_solution_fitness() {
        let reload_filter_enabled = false;
        let objective = create_fast_service_feature(reload_filter_enabled).objective.expect("no objective");
        let route_ctx = RouteContextBuilder::default()
            .with_route(
                RouteBuilder::default()
                    .add_activity(ActivityBuilder::with_location(10).build())
                    .add_activity(ActivityBuilder::with_location(20).build())
                    .build(),
            )
            .build();
        let insertion_ctx = TestInsertionContextBuilder::default().with_routes(vec![route_ctx]).build();

        let fitness = objective.fitness(&insertion_ctx);

        assert_eq!(fitness, 30.)
    }

    #[test]
    fn can_get_solution_fitness_for_multi_job_from_its_first_to_its_last_activity() {
        use crate::helpers::construction::features::create_simple_dynamic_demand;

        let feature = create_fast_service_feature(false);
        let jobs = [(20, 1), (30, -1)]
            .into_iter()
            .map(|(l, d)| {
                TestSingleBuilder::default().location(Some(l)).demand(create_simple_dynamic_demand(d)).build_shared()
            })
            .collect::<Vec<_>>();
        let multi = Multi::new_shared(jobs, Default::default());
        let mut route_ctx = RouteContextBuilder::default()
            .with_route(
                RouteBuilder::default()
                    .add_activity(ActivityBuilder::with_location(10).build())
                    .add_activity(ActivityBuilder::with_location(20).job(Some(multi.jobs[0].clone())).build())
                    .add_activity(ActivityBuilder::with_location(30).job(Some(multi.jobs[1].clone())).build())
                    .add_activity(ActivityBuilder::with_location(50).build())
                    .build(),
            )
            .build();
        feature.state.as_ref().expect("no state").accept_route_state(&mut route_ctx);
        let insertion_ctx = TestInsertionContextBuilder::default().with_routes(vec![route_ctx]).build();

        let fitness = feature.objective.expect("no objective").fitness(&insertion_ctx);

        // singles: 10 and 50 from the tour start; the multi job: 30 - 20, not the whole tour
        assert_eq!(fitness, 70.);
        drop(multi);
    }

    #[test]
    fn can_get_solution_fitness_with_reload() {
        let reload_filter_enabled = true;

        let objective = create_fast_service_feature(reload_filter_enabled).objective.expect("no objective");
        let route = RouteBuilder::default()
            .add_activity(ActivityBuilder::with_location(10).build())
            .add_activity(ActivityBuilder::with_location(INTERVAL_LOCATION).build())
            .add_activity(ActivityBuilder::with_location(20).build())
            .build();
        let state = RouteStateBuilder::default()
            .set_route_state(|state| {
                state.set_reload_intervals(get_route_intervals(&route, |activity| {
                    activity.place.location == INTERVAL_LOCATION
                }))
            })
            .build();
        let route_ctx = RouteContextBuilder::default().with_route(route).with_state(state).build();
        let insertion_ctx = TestInsertionContextBuilder::default().with_routes(vec![route_ctx]).build();

        let fitness = objective.fitness(&insertion_ctx);

        assert_eq!(fitness, 15.)
    }
}
