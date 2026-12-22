use crate::format::feasibility::{FeasibilityContext, job_locations};
use crate::format::problem::*;
use crate::format::solution::{Interval, Solution};
use crate::format::{CoordIndex, Location};
use crate::format_time;
use crate::helpers::*;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;
use vrp_core::construction::heuristics::InsertionContext;
use vrp_core::models::Problem as CoreProblem;
use vrp_core::prelude::{Float, GenericError};
use vrp_core::solver::{Solver, VrpConfigBuilder};
use vrp_core::utils::{Environment, Parallelism};

/// Helper: build a minimal problem with given vehicles and jobs, plus a matching matrix.
fn build_problem_and_matrix(vehicles: Vec<VehicleType>, jobs: Vec<Job>) -> (Problem, Matrix) {
    let problem = Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles, ..create_default_fleet() },
        objectives: None,
        ferry_crossings: None,
    };
    let matrix = create_matrix_from_problem(&problem);
    (problem, matrix)
}

/// Helper: build a minimal solution JSON for one vehicle with given stops served.
fn build_solution_json(
    vehicle_id: &str,
    type_id: &str,
    depot: (f64, f64),
    stops: Vec<(&str, &str, (f64, f64))>, // (job_id, activity_type, location)
    capacity: i32,
) -> String {
    let depot_loc = format!(r#"{{ "lat": {}, "lng": {} }}"#, depot.0, depot.1);

    let mut load = capacity;
    let mut stop_json_parts = Vec::new();

    // departure stop
    stop_json_parts.push(format!(
        r#"{{
            "location": {depot_loc},
            "time": {{ "arrival": "1970-01-01T00:00:00Z", "departure": "1970-01-01T00:00:00Z" }},
            "distance": 0,
            "load": [{load}],
            "activities": [{{ "jobId": "departure", "type": "departure" }}]
        }}"#
    ));

    // job stops
    for (job_id, activity_type, loc) in &stops {
        let loc_json = format!(r#"{{ "lat": {}, "lng": {} }}"#, loc.0, loc.1);
        // Simple load tracking for single-dim: delivery decreases, pickup increases
        match *activity_type {
            "delivery" => load -= 1,
            "pickup" => load += 1,
            _ => {}
        }
        stop_json_parts.push(format!(
            r#"{{
                "location": {loc_json},
                "time": {{ "arrival": "1970-01-01T00:00:01Z", "departure": "1970-01-01T00:00:02Z" }},
                "distance": 1,
                "load": [{load}],
                "activities": [{{ "jobId": "{job_id}", "type": "{activity_type}" }}]
            }}"#
        ));
    }

    // arrival stop
    stop_json_parts.push(format!(
        r#"{{
            "location": {depot_loc},
            "time": {{ "arrival": "1970-01-01T00:00:10Z", "departure": "1970-01-01T00:00:10Z" }},
            "distance": 2,
            "load": [{load}],
            "activities": [{{ "jobId": "arrival", "type": "arrival" }}]
        }}"#
    ));

    let stops_json = stop_json_parts.join(",\n");

    format!(
        r#"{{
            "statistic": {{ "cost": 0, "distance": 0, "duration": 0,
                "times": {{ "driving": 0, "serving": 0, "waiting": 0, "break": 0 }} }},
            "tours": [{{
                "vehicleId": "{vehicle_id}",
                "typeId": "{type_id}",
                "shiftIndex": 0,
                "stops": [{stops_json}],
                "statistic": {{ "cost": 0, "distance": 0, "duration": 0,
                    "times": {{ "driving": 0, "serving": 0, "waiting": 0, "break": 0 }} }}
            }}]
        }}"#
    )
}

/// Builds a single vehicle whose shift runs [0, `shift_end`] at depot (0,0),
/// capacity 10. Used by the append-with-slack repro tests.
fn windowed_vehicle(shift_end: i32) -> VehicleType {
    VehicleType {
        shifts: vec![VehicleShift {
            start: ShiftStart { earliest: crate::format_time(0.), latest: None, location: (0.0, 0.0).to_loc() },
            end: Some(ShiftEnd {
                earliest: None,
                latest: crate::format_time(shift_end as f64),
                location: (0.0, 0.0).to_loc(),
            }),
            breaks: None,
            reloads: None,
            recharges: None,
            required_stops: None,
            via: None,
        }],
        ..create_vehicle_with_capacity("veh", vec![10])
    }
}

/// Like `build_problem_and_matrix`, but the routing matrix additionally covers
/// `extra` coordinates referenced by a candidate that is absent from the stored
/// problem (mirrors `check_job_resolves_candidate_coordinate_absent_from_problem`).
fn build_problem_and_matrix_with_extra(
    vehicles: Vec<VehicleType>,
    jobs: Vec<Job>,
    extra: &[Location],
) -> (Problem, Matrix) {
    let problem = Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles, ..create_default_fleet() },
        objectives: None,
        ferry_crossings: None,
    };
    let unique = CoordIndex::new_with_extra_locations(&problem, extra).unique();
    let data: Vec<i64> = unique
        .iter()
        .cloned()
        .flat_map(|a| {
            let (a_lat, a_lng) = a.to_lat_lng();
            unique.iter().map(move |b| {
                let (b_lat, b_lng) = b.to_lat_lng();
                ((a_lat - b_lat).powf(2.) + (a_lng - b_lng).powf(2.)).sqrt().round() as i64
            })
        })
        .collect();
    (problem, create_matrix(data))
}

/// Solution JSON for the append-with-slack scenario: `veh_1` departs depot at
/// t=0, serves job1 @ (1,0) inside its [100,110] window, job2 @ (2,0) inside its
/// [200,210] window, returns to depot at t=203. Stop times must intersect each
/// job's window or the activity matcher rejects the init solution.
fn windowed_solution_json() -> String {
    r#"{
        "statistic": { "cost": 0, "distance": 0, "duration": 0,
            "times": { "driving": 0, "serving": 0, "waiting": 0, "break": 0 } },
        "tours": [{
            "vehicleId": "veh_1",
            "typeId": "veh",
            "shiftIndex": 0,
            "stops": [
                {
                    "location": { "lat": 0.0, "lng": 0.0 },
                    "time": { "arrival": "1970-01-01T00:00:00Z", "departure": "1970-01-01T00:00:00Z" },
                    "distance": 0, "load": [10],
                    "activities": [{ "jobId": "departure", "type": "departure" }]
                },
                {
                    "location": { "lat": 1.0, "lng": 0.0 },
                    "time": { "arrival": "1970-01-01T00:01:40Z", "departure": "1970-01-01T00:01:41Z" },
                    "distance": 1, "load": [9],
                    "activities": [{ "jobId": "job1", "type": "delivery" }]
                },
                {
                    "location": { "lat": 2.0, "lng": 0.0 },
                    "time": { "arrival": "1970-01-01T00:03:20Z", "departure": "1970-01-01T00:03:21Z" },
                    "distance": 2, "load": [8],
                    "activities": [{ "jobId": "job2", "type": "delivery" }]
                },
                {
                    "location": { "lat": 0.0, "lng": 0.0 },
                    "time": { "arrival": "1970-01-01T00:03:23Z", "departure": "1970-01-01T00:03:23Z" },
                    "distance": 4, "load": [8],
                    "activities": [{ "jobId": "arrival", "type": "arrival" }]
                }
            ],
            "statistic": { "cost": 0, "distance": 0, "duration": 0,
                "times": { "driving": 0, "serving": 0, "waiting": 0, "break": 0 } }
        }]
    }"#
    .to_string()
}

/// Repro for the insertion-check append bug.
///
/// Route: one vehicle, shift [0, 1000] at depot (0,0), serving two jobs with
/// TIGHT EARLY windows — job1 @ (1,0) window [100,110], job2 @ (2,0) window
/// [200,210]. Candidate @ (3,0) is windowed LATE [300,900] with hours of
/// trailing slack before shift end (1000).
///
/// Inserting the candidate BEFORE either early stop cannot meet those windows,
/// but appending it after the last stop (leg job2->arrival) is trivially
/// feasible: reach candidate at ~202, wait to 300, serve, return to depot ~304
/// << shift end 1000.
///
/// Expected: is_feasible == true. FAILS today if the leg fold short-circuits at
/// an early stopped violation and never evaluates the append leg.
#[test]
fn can_append_candidate_after_last_stop_with_slack() {
    let jobs = vec![
        create_delivery_job_with_times("job1", (1.0, 0.0), vec![(100, 110)], 1.),
        create_delivery_job_with_times("job2", (2.0, 0.0), vec![(200, 210)], 1.),
    ];
    let candidate = create_delivery_job_with_times("candidate", (3.0, 0.0), vec![(300, 900)], 1.);
    let extra = job_locations(&candidate);

    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![windowed_vehicle(1000)], jobs, &extra);

    let solution_json = windowed_solution_json();

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &extra).expect("cannot build context");
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(
        result.is_feasible,
        "candidate must be appendable after the last stop given hours of trailing slack; got {:?}",
        result.vehicles
    );
}

/// Negative sibling / fail-open guard. Same shape as
/// `can_append_candidate_after_last_stop_with_slack`, but the shift ends at 210
/// — right after the last early stop — leaving no room to serve the candidate
/// (window [300,900] is entirely past shift end). Genuinely infeasible: must be
/// reported infeasible before AND after any fix.
#[test]
fn cannot_append_candidate_when_shift_end_leaves_no_slack() {
    let jobs = vec![
        create_delivery_job_with_times("job1", (1.0, 0.0), vec![(100, 110)], 1.),
        create_delivery_job_with_times("job2", (2.0, 0.0), vec![(200, 210)], 1.),
    ];
    let candidate = create_delivery_job_with_times("candidate", (3.0, 0.0), vec![(300, 900)], 1.);
    let extra = job_locations(&candidate);

    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![windowed_vehicle(210)], jobs, &extra);

    let solution_json = windowed_solution_json();

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &extra).expect("cannot build context");
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(
        !result.is_feasible,
        "candidate must be infeasible when shift end leaves no slack to serve it; got {:?}",
        result.vehicles
    );
}

/// State-init exoneration / clean-twin parity test.
///
/// Round-3 suspect (task 4b): `FeasibilityContext::new` builds the context via
/// `InsertionContext::new_from_solution` but supposedly never initializes route
/// state, so `get_latest_arrival_at` at the append leg would be stale/absent and
/// the append slack miscomputed (false negative).
///
/// This is REFUTED in code: `new_from_solution` -> `restore()` ->
/// `goal.accept_solution_state` (context.rs), and every init route is
/// `is_stale: true`, so the transport feature RECOMPUTES each route schedule +
/// latest-arrival states from the CURRENT matrix. Instrumentation confirms
/// `get_latest_arrival_at` returns `Some(..)` for interior stops; it returns
/// `None` only at the (intentionally popped) end-depot slot, where the fallback
/// `next.place.time.end` = shift end is the *loosest* possible bound — so a
/// missing append state can only make the check MORE permissive, never
/// pessimistic. Field observation demands pessimistic-on-append; the state path
/// cannot produce it.
///
/// This test locks that in: on a route with genuine waiting time (job1 reachable
/// at t~=1 but window opens at 100 -> non-trivial recomputed schedule), the
/// fast-path `check_job` verdict for an appendable candidate must AGREE with a
/// full `/solve` on the same problem+matrix (the "clean twin"). Both feasible.
#[test]
fn append_check_agrees_with_full_solve_on_windowed_route_with_waiting() {
    let base_jobs = vec![
        create_delivery_job_with_times("job1", (1.0, 0.0), vec![(100, 110)], 1.),
        create_delivery_job_with_times("job2", (2.0, 0.0), vec![(200, 210)], 1.),
    ];
    let candidate = create_delivery_job_with_times("candidate", (3.0, 0.0), vec![(300, 900)], 1.);
    let extra = job_locations(&candidate);

    // Fast path: check_job against the stored (candidate-free) solution.
    let (base_problem, base_matrix) =
        build_problem_and_matrix_with_extra(vec![windowed_vehicle(1000)], base_jobs.clone(), &extra);
    let ctx = FeasibilityContext::new(base_problem, vec![base_matrix], &windowed_solution_json(), &extra)
        .expect("cannot build context");
    let fast = ctx.check_job(&candidate).expect("check_job failed");

    // Clean twin: full solve of the SAME inputs with the candidate as a job.
    let mut all_jobs = base_jobs;
    all_jobs.push(candidate);
    let (full_problem, full_matrix) =
        build_problem_and_matrix_with_extra(vec![windowed_vehicle(1000)], all_jobs, &extra);
    let solved = solve_with_metaheuristic_and_iterations(full_problem, Some(vec![full_matrix]), 200);
    let solve_places_candidate = solved.unassigned.as_ref().is_none_or(|u| u.is_empty());

    assert!(fast.is_feasible, "fast-path check_job must accept the appendable candidate; got {:?}", fast.vehicles);
    assert!(solve_places_candidate, "full /solve must assign the candidate");
    assert_eq!(
        fast.is_feasible, solve_places_candidate,
        "fast-path verdict must agree with the full solver on identical inputs"
    );
}

#[test]
fn checks_a_candidate_with_the_duration_offset_on_its_leg() {
    // the windowed route serves job1 (1, 0) by 110 and job2 (2, 0) by 210; a candidate at (3, 0) open [300, 302]
    // fits only after job2 (leave 201, arrive 202, wait). A constant 200 s offset on job2 -> candidate arrives at 402.
    let jobs = vec![
        create_delivery_job_with_times("job1", (1.0, 0.0), vec![(100, 110)], 1.),
        create_delivery_job_with_times("job2", (2.0, 0.0), vec![(200, 210)], 1.),
    ];
    let candidate = create_delivery_job_with_times("candidate", (3.0, 0.0), vec![(300, 302)], 1.);
    let extra = job_locations(&candidate);
    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![windowed_vehicle(1000)], jobs, &extra);
    let coord_index = CoordIndex::new_with_extra_locations(&problem, &extra);
    let index = |location: (f64, f64)| coord_index.get_by_loc(&location.to_loc()).unwrap();
    let delayed = set_duration_offsets(
        matrix.clone(),
        vec![create_duration_offset_profile(&[(0., 200.)])],
        &[(index((2., 0.)), index((3., 0.)), 1)],
    );
    let check = |matrix: Matrix| {
        FeasibilityContext::new(problem.clone(), vec![matrix], &windowed_solution_json(), &extra)
            .expect("cannot build context")
            .check_job(&candidate)
            .expect("check_job failed")
            .is_feasible
    };

    assert!(check(matrix));
    assert!(!check(delayed));
}

#[test]
fn can_check_feasible_insertion_with_capacity() {
    // One vehicle with capacity 10, one job already assigned
    let (problem, matrix) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![10])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Candidate: a delivery job with demand=1 — should fit (9 remaining capacity)
    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(result.is_feasible);
    assert_eq!(result.vehicles.len(), 1);
    assert!(result.vehicles[0].is_feasible);
    assert!(result.vehicles[0].cost_delta.is_some());
    assert!(result.vehicles[0].violations.is_empty());
}

#[test]
fn can_detect_infeasible_capacity_constraint() {
    // One vehicle with capacity 1, one job already assigned (fills capacity)
    let (problem, matrix) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![1])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 1);

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Candidate: another delivery with demand=1 — should NOT fit
    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(!result.is_feasible);
    assert_eq!(result.vehicles.len(), 1);
    assert!(!result.vehicles[0].is_feasible);
    assert!(result.vehicles[0].cost_delta.is_none());
    assert!(!result.vehicles[0].violations.is_empty());
    assert_eq!(result.vehicles[0].violations[0].code, "CAPACITY_CONSTRAINT");
}

#[test]
fn can_check_multi_vehicle_mixed_results() {
    // Two vehicles: one with capacity 1 (full), one with capacity 10 (has room)
    let vehicles = vec![
        VehicleType {
            type_id: "small".to_string(),
            vehicle_ids: vec!["small_1".to_string()],
            capacity: Some(vec![1]),
            ..create_default_vehicle("small")
        },
        VehicleType {
            type_id: "large".to_string(),
            vehicle_ids: vec!["large_1".to_string()],
            capacity: Some(vec![10]),
            ..create_default_vehicle("large")
        },
    ];

    let jobs = vec![create_delivery_job("job1", (1.0, 0.0)), create_delivery_job("job2", (2.0, 0.0))];

    let (problem, matrix) = build_problem_and_matrix(vehicles, jobs);

    // Small vehicle is full (1 delivery assigned), large has one delivery too
    let small_depot_loc = r#"{ "lat": 0.0, "lng": 0.0 }"#;
    let large_depot_loc = r#"{ "lat": 0.0, "lng": 0.0 }"#;

    let solution_json = format!(
        r#"{{
            "statistic": {{ "cost": 0, "distance": 0, "duration": 0,
                "times": {{ "driving": 0, "serving": 0, "waiting": 0, "break": 0 }} }},
            "tours": [
                {{
                    "vehicleId": "small_1",
                    "typeId": "small",
                    "shiftIndex": 0,
                    "stops": [
                        {{ "location": {small_depot_loc}, "time": {{ "arrival": "1970-01-01T00:00:00Z", "departure": "1970-01-01T00:00:00Z" }}, "distance": 0, "load": [1], "activities": [{{ "jobId": "departure", "type": "departure" }}] }},
                        {{ "location": {{ "lat": 1.0, "lng": 0.0 }}, "time": {{ "arrival": "1970-01-01T00:00:01Z", "departure": "1970-01-01T00:00:02Z" }}, "distance": 1, "load": [0], "activities": [{{ "jobId": "job1", "type": "delivery" }}] }},
                        {{ "location": {small_depot_loc}, "time": {{ "arrival": "1970-01-01T00:00:10Z", "departure": "1970-01-01T00:00:10Z" }}, "distance": 2, "load": [0], "activities": [{{ "jobId": "arrival", "type": "arrival" }}] }}
                    ],
                    "statistic": {{ "cost": 0, "distance": 0, "duration": 0, "times": {{ "driving": 0, "serving": 0, "waiting": 0, "break": 0 }} }}
                }},
                {{
                    "vehicleId": "large_1",
                    "typeId": "large",
                    "shiftIndex": 0,
                    "stops": [
                        {{ "location": {large_depot_loc}, "time": {{ "arrival": "1970-01-01T00:00:00Z", "departure": "1970-01-01T00:00:00Z" }}, "distance": 0, "load": [10], "activities": [{{ "jobId": "departure", "type": "departure" }}] }},
                        {{ "location": {{ "lat": 2.0, "lng": 0.0 }}, "time": {{ "arrival": "1970-01-01T00:00:01Z", "departure": "1970-01-01T00:00:02Z" }}, "distance": 1, "load": [9], "activities": [{{ "jobId": "job2", "type": "delivery" }}] }},
                        {{ "location": {large_depot_loc}, "time": {{ "arrival": "1970-01-01T00:00:10Z", "departure": "1970-01-01T00:00:10Z" }}, "distance": 2, "load": [9], "activities": [{{ "jobId": "arrival", "type": "arrival" }}] }}
                    ],
                    "statistic": {{ "cost": 0, "distance": 0, "duration": 0, "times": {{ "driving": 0, "serving": 0, "waiting": 0, "break": 0 }} }}
                }}
            ]
        }}"#
    );

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    let candidate = create_delivery_job("candidate1", (3.0, 0.0));
    let result = ctx.check_job(&candidate).expect("check_job failed");

    // Should be feasible overall (fits in large)
    assert!(result.is_feasible);
    assert_eq!(result.vehicles.len(), 2);

    // Find results by vehicle id
    let small = result.vehicles.iter().find(|v| v.vehicle_id == "small_1").unwrap();
    let large = result.vehicles.iter().find(|v| v.vehicle_id == "large_1").unwrap();

    assert!(!small.is_feasible, "small vehicle should be infeasible");
    assert!(large.is_feasible, "large vehicle should be feasible");
}

#[test]
fn can_check_pickup_delivery_job_insertion() {
    // A vehicle with capacity 10, one existing delivery
    let (problem, matrix) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![10])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Candidate: a pickup-delivery (multi) job
    let candidate = create_pickup_delivery_job("pd_candidate", (2.0, 0.0), (3.0, 0.0));
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(result.is_feasible);
    assert_eq!(result.vehicles.len(), 1);
    assert!(result.vehicles[0].is_feasible);
}

#[test]
fn can_detect_skills_constraint_violation() {
    // Vehicle with skills ["fragile"], existing job has NO skills requirement.
    // Candidate requires ["electronics"] which vehicle doesn't have.
    // The skills constraint is still active thanks to with_all_constraints_enabled().
    let vehicles =
        vec![VehicleType { skills: Some(vec!["fragile".to_string()]), ..create_default_vehicle("my_vehicle") }];

    // Existing job has no skills — verifies the constraint is active even when
    // the original problem wouldn't normally enable it.
    let jobs = vec![create_delivery_job("job1", (1.0, 0.0))];
    let (problem, matrix) = build_problem_and_matrix(vehicles, jobs);

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Candidate requires skill "electronics" which vehicle doesn't have
    let candidate =
        create_delivery_job_with_skills("candidate1", (2.0, 0.0), all_of_skills(vec!["electronics".to_string()]));
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(!result.is_feasible);
    assert_eq!(result.vehicles.len(), 1);
    assert!(!result.vehicles[0].is_feasible);
    assert_eq!(result.vehicles[0].violations[0].code, "SKILL_CONSTRAINT");
}

#[test]
fn can_check_feasibility_at_scale_500_jobs_50_vehicles() {
    let num_vehicles: usize = 50;
    let jobs_per_vehicle: usize = 10; // 500 jobs total
    let total_jobs = num_vehicles * jobs_per_vehicle;
    let capacity = 100;

    // Use index-based locations: index 0 = depot, indices 1..=500 = job locations
    // Candidate will reuse an existing index for location lookup
    let total_locations = total_jobs + 1; // depot + jobs
    let matrix_size = total_locations * total_locations;

    // Generate vehicles: all share the same depot at index 0
    let vehicles: Vec<VehicleType> = (0..num_vehicles)
        .map(|i| {
            let id = format!("v{i}");
            VehicleType {
                type_id: id.clone(),
                vehicle_ids: vec![format!("{id}_1")],
                profile: create_default_vehicle_profile(),
                costs: create_default_vehicle_costs(),
                shifts: vec![VehicleShift {
                    start: ShiftStart {
                        earliest: "1970-01-01T00:00:00Z".to_string(),
                        latest: None,
                        location: Location::Reference { index: 0 },
                    },
                    end: Some(ShiftEnd {
                        earliest: None,
                        latest: "1970-01-01T00:16:40Z".to_string(),
                        location: Location::Reference { index: 0 },
                    }),
                    breaks: None,
                    reloads: None,
                    recharges: None,
                    required_stops: None,
                    via: None,
                }],
                capacity: Some(vec![capacity]),
                capacity_configurations: None,
                skills: None,
                limits: None,
                lifo_tags: None,
                sharing: None,
            }
        })
        .collect();

    // Generate 500 jobs at indices 1..=500
    let jobs: Vec<Job> =
        (0..total_jobs).map(|idx| create_delivery_job_with_index(&format!("job{idx}"), idx + 1)).collect();

    let problem = Problem {
        plan: Plan { jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles, ..create_default_fleet() },
        objectives: None,
        ferry_crossings: None,
    };

    let matrix = Matrix {
        profile: Some("car".to_string()),
        timestamp: None,
        travel_times: vec![10; matrix_size],
        distances: vec![10; matrix_size],
        error_codes: None,
        opposite_side_arrivals: None,
        duration_offsets: None,
    };

    // Build solution: each vehicle serves its 10 jobs
    let tours: Vec<String> = (0..num_vehicles)
        .map(|v| {
            let vid = format!("v{v}_1");
            let tid = format!("v{v}");
            let mut load = capacity;

            let mut stops = Vec::new();
            // departure at depot (index 0)
            stops.push(format!(
                r#"{{ "location": {{ "index": 0 }}, "time": {{ "arrival": "1970-01-01T00:00:00Z", "departure": "1970-01-01T00:00:00Z" }}, "distance": 0, "load": [{load}], "activities": [{{ "jobId": "departure", "type": "departure" }}] }}"#
            ));

            // job stops
            for j in 0..jobs_per_vehicle {
                let idx = v * jobs_per_vehicle + j;
                let loc_idx = idx + 1;
                load -= 1;
                stops.push(format!(
                    r#"{{ "location": {{ "index": {loc_idx} }}, "time": {{ "arrival": "1970-01-01T00:00:01Z", "departure": "1970-01-01T00:00:02Z" }}, "distance": 10, "load": [{load}], "activities": [{{ "jobId": "job{idx}", "type": "delivery" }}] }}"#
                ));
            }

            // arrival at depot
            stops.push(format!(
                r#"{{ "location": {{ "index": 0 }}, "time": {{ "arrival": "1970-01-01T00:00:10Z", "departure": "1970-01-01T00:00:10Z" }}, "distance": 20, "load": [{load}], "activities": [{{ "jobId": "arrival", "type": "arrival" }}] }}"#
            ));

            let stops_json = stops.join(",\n");
            format!(
                r#"{{ "vehicleId": "{vid}", "typeId": "{tid}", "shiftIndex": 0, "stops": [{stops_json}], "statistic": {{ "cost": 0, "distance": 0, "duration": 0, "times": {{ "driving": 0, "serving": 0, "waiting": 0, "break": 0 }} }} }}"#
            )
        })
        .collect();

    let tours_json = tours.join(",\n");
    let solution_json = format!(
        r#"{{ "statistic": {{ "cost": 0, "distance": 0, "duration": 0, "times": {{ "driving": 0, "serving": 0, "waiting": 0, "break": 0 }} }}, "tours": [{tours_json}] }}"#
    );

    // Build context (one-time cost)
    let ctx_start = Instant::now();
    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");
    let ctx_duration = ctx_start.elapsed();

    // Candidate at an existing index (reuses location 1 from the matrix)
    let candidate = create_delivery_job_with_index("candidate_new", 1);

    // Single check
    let check_start = Instant::now();
    let result = ctx.check_job(&candidate).expect("check_job failed");
    let check_duration = check_start.elapsed();

    // Batch of 10 checks (reusing same candidate to isolate check_job cost)
    let batch_start = Instant::now();
    for _ in 0..10 {
        ctx.check_job(&candidate).expect("batch check failed");
    }
    let batch_duration = batch_start.elapsed();

    eprintln!();
    eprintln!("=== Feasibility scale test: 500 jobs, 50 vehicles ===");
    eprintln!("Context build:    {:?}", ctx_duration);
    eprintln!("Single check_job: {:?}", check_duration);
    eprintln!("10x check_job:    {:?} ({:?}/check)", batch_duration, batch_duration / 10);
    eprintln!("=====================================================");
    eprintln!();

    // Verify correctness
    assert!(result.is_feasible);
    assert_eq!(result.vehicles.len(), num_vehicles);
    assert!(result.vehicles.iter().all(|v| v.is_feasible));
    assert!(check_duration.as_millis() < 5000, "check_job took too long: {:?}", check_duration);
}

#[test]
fn can_accept_job_and_update_state() {
    // One vehicle with capacity 10, one job already assigned
    let (problem, matrix) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![10])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Accept a new job — should succeed
    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let result = ctx.accept_job(&candidate).expect("accept_job failed");

    assert!(result.is_feasible);
    assert_eq!(result.vehicle_id, "my_vehicle_1");
    assert!(result.cost_delta.is_some());

    // Now check another job against the updated state — should still fit (8 remaining)
    let candidate2 = create_delivery_job("candidate2", (3.0, 0.0));
    let check = ctx.check_job(&candidate2).expect("check_job failed");
    assert!(check.is_feasible);
}

#[test]
fn can_reject_infeasible_accept() {
    // One vehicle with capacity 1, already full
    let (problem, matrix) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![1])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 1);

    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Try to accept — should fail
    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let result = ctx.accept_job(&candidate);
    assert!(result.is_err());
}

#[test]
fn can_serialize_solution_after_accept() {
    let (problem, matrix) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![10])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Accept a job
    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    ctx.accept_job(&candidate).expect("accept_job failed");

    // Serialize the solution
    let json = ctx.to_solution_json().expect("to_solution_json failed");

    // The JSON should contain the new job
    assert!(json.contains("candidate1"), "serialized solution should contain the accepted job");
    // And also the original job
    assert!(json.contains("job1"), "serialized solution should contain the original job");
}

#[test]
fn can_accept_multiple_jobs_sequentially() {
    // One vehicle with capacity 3, one job already assigned (2 remaining)
    let (problem, matrix) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![3])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 3);

    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    // Accept first — should succeed (1 remaining)
    let c1 = create_delivery_job("c1", (2.0, 0.0));
    ctx.accept_job(&c1).expect("first accept should succeed");

    // Accept second — should succeed (0 remaining)
    let c2 = create_delivery_job("c2", (3.0, 0.0));
    ctx.accept_job(&c2).expect("second accept should succeed");

    // Accept third — should fail (no capacity)
    let c3 = create_delivery_job("c3", (4.0, 0.0));
    let result = ctx.accept_job(&c3);
    assert!(result.is_err(), "third accept should fail due to capacity");
}

/// Compares feasibility check vs solver re-optimization at scale.
///
/// 1. Builds a 500-job / 50-vehicle problem, solves from scratch to get a baseline
/// 2. Adds one new job → feasibility check (fast path)
/// 3. Adds the same job → solver with initial solution, 500 generations (slow path)
/// 4. Reports timing and solution quality for both
#[test]
fn compare_feasibility_vs_solver_500_jobs_50_vehicles() {
    let num_vehicles: usize = 50;
    let jobs_per_vehicle: usize = 10; // 500 total
    let total_jobs = num_vehicles * jobs_per_vehicle;
    let capacity = 100;
    let total_locations = total_jobs + 1; // depot (0) + 500 job locations (1..=500)
    let matrix_size = total_locations * total_locations;

    // --- Build the base problem (500 jobs) ---
    let vehicles: Vec<VehicleType> = (0..num_vehicles)
        .map(|i| {
            let id = format!("v{i}");
            VehicleType {
                type_id: id.clone(),
                vehicle_ids: vec![format!("{id}_1")],
                profile: create_default_vehicle_profile(),
                costs: create_default_vehicle_costs(),
                shifts: vec![VehicleShift {
                    start: ShiftStart {
                        earliest: "1970-01-01T00:00:00Z".to_string(),
                        latest: None,
                        location: Location::Reference { index: 0 },
                    },
                    end: Some(ShiftEnd {
                        earliest: None,
                        latest: "1970-01-01T00:16:40Z".to_string(),
                        location: Location::Reference { index: 0 },
                    }),
                    breaks: None,
                    reloads: None,
                    recharges: None,
                    required_stops: None,
                    via: None,
                }],
                capacity: Some(vec![capacity]),
                capacity_configurations: None,
                skills: None,
                limits: None,
                lifo_tags: None,
                sharing: None,
            }
        })
        .collect();

    let base_jobs: Vec<Job> =
        (0..total_jobs).map(|idx| create_delivery_job_with_index(&format!("job{idx}"), idx + 1)).collect();

    let base_matrix = Matrix {
        profile: Some("car".to_string()),
        timestamp: None,
        travel_times: vec![10; matrix_size],
        distances: vec![10; matrix_size],
        error_codes: None,
        opposite_side_arrivals: None,
        duration_offsets: None,
    };

    // --- Solve the base problem to get a good initial solution ---
    let base_problem = Problem {
        plan: Plan { jobs: base_jobs.clone(), ..create_empty_plan() },
        fleet: Fleet { vehicles: vehicles.clone(), ..create_default_fleet() },
        objectives: None,
        ferry_crossings: None,
    };

    eprintln!();
    eprintln!("=== Step 1: Solving base problem (500 jobs, 50 vehicles, 200 gen) ===");

    let base_solve_start = Instant::now();
    let base_solution =
        solve_with_metaheuristic_and_iterations(base_problem.clone(), Some(vec![base_matrix.clone()]), 200);
    let base_solve_duration = base_solve_start.elapsed();

    let base_cost = base_solution.statistic.cost;
    let base_unassigned = base_solution.unassigned.as_ref().map_or(0, |u| u.len());
    let base_routes = base_solution.tours.len();

    eprintln!("Base solve:       {:?}", base_solve_duration);
    eprintln!("Base cost:        {:.2}", base_cost);
    eprintln!("Base routes:      {}", base_routes);
    eprintln!("Base unassigned:  {}", base_unassigned);

    // --- Feasibility check: can the new job fit into the existing solution? ---
    eprintln!();
    eprintln!("=== Step 2: Feasibility check for new job ===");

    // Serialize the base solution to JSON for the feasibility context
    let mut writer = std::io::BufWriter::new(Vec::new());
    crate::format::solution::serialize_solution(&base_solution, &mut writer).unwrap();
    let solution_json = String::from_utf8(writer.into_inner().unwrap()).unwrap();

    let candidate = create_delivery_job_with_index("new_job", 1); // reuse existing location

    let feas_ctx_start = Instant::now();
    let feas_ctx = FeasibilityContext::new(base_problem.clone(), vec![base_matrix.clone()], &solution_json, &[])
        .expect("cannot build feasibility context");
    let feas_ctx_duration = feas_ctx_start.elapsed();

    let feas_check_start = Instant::now();
    let feas_result = feas_ctx.check_job(&candidate).expect("feasibility check failed");
    let feas_check_duration = feas_check_start.elapsed();

    let feasible_count = feas_result.vehicles.iter().filter(|v| v.is_feasible).count();
    let best_cost_delta =
        feas_result.vehicles.iter().filter_map(|v| v.cost_delta).min_by(|a, b| a.partial_cmp(b).unwrap());

    eprintln!("Context build:    {:?}", feas_ctx_duration);
    eprintln!("check_job:        {:?}", feas_check_duration);
    eprintln!("Is feasible:      {}", feas_result.is_feasible);
    eprintln!("Feasible vehicles: {}/{}", feasible_count, feas_result.vehicles.len());
    eprintln!("Best cost delta:  {:?}", best_cost_delta);

    // --- Solver with initial solution: add new job and re-optimize ---
    eprintln!();
    eprintln!("=== Step 3: Solver re-optimization (501 jobs, initial solution, 500 gen) ===");

    // Build new problem with the extra job
    let mut new_jobs = base_jobs;
    new_jobs.push(candidate);

    let new_problem = Problem {
        plan: Plan { jobs: new_jobs, ..create_empty_plan() },
        fleet: Fleet { vehicles, ..create_default_fleet() },
        objectives: None,
        ferry_crossings: None,
    };

    let solver_start = Instant::now();

    let environment = Arc::new(Environment { parallelism: Parallelism::new_with_cpus(4), ..Environment::default() });

    // Build core problem with the new job included
    let core_problem: Arc<CoreProblem> =
        Arc::new((new_problem.clone(), vec![base_matrix.clone()]).read_pragmatic().expect("cannot read new problem"));

    // Read the base solution as an initial solution for the new problem.
    // Jobs not in the solution (our new job) go into the "required" pool.
    let init_solution = crate::format::solution::read_init_solution(
        std::io::BufReader::new(solution_json.as_bytes()),
        core_problem.clone(),
        environment.random.clone(),
    )
    .expect("cannot read init solution");

    let init_ctx =
        InsertionContext::new_from_solution(core_problem.clone(), (init_solution, None), environment.clone());

    let config = VrpConfigBuilder::new(core_problem.clone())
        .set_environment(environment)
        .prebuild()
        .expect("cannot prebuild")
        .with_init_solutions(vec![init_ctx], None)
        .with_max_generations(Some(500))
        .build()
        .expect("cannot build config");

    let solver_solution = Solver::new(core_problem.clone(), config).solve().expect("solver failed");
    let solver_duration = solver_start.elapsed();

    let solver_cost = solver_solution.cost;
    let solver_unassigned = solver_solution.unassigned.len();
    let solver_routes = solver_solution.routes.len();

    eprintln!("Solver total:     {:?}", solver_duration);
    eprintln!("Solver cost:      {:.2}", solver_cost);
    eprintln!("Solver routes:    {}", solver_routes);
    eprintln!("Solver unassigned: {}", solver_unassigned);

    // --- Summary ---
    eprintln!();
    eprintln!("=== Summary ===");
    eprintln!("                      Feasibility     Solver (500 gen)");
    eprintln!("Time:                 {:>12?}     {:>12?}", feas_check_duration, solver_duration);
    eprintln!("New job placed:       {:>12}     {:>12}", feas_result.is_feasible, solver_unassigned == 0);
    eprintln!("Cost estimate:        {:>12.2}     {:>12.2}", base_cost + best_cost_delta.unwrap_or(0.), solver_cost);
    eprintln!("=================");
    eprintln!();

    // Basic assertions
    assert!(feas_result.is_feasible, "new job should be feasible");
    assert_eq!(solver_unassigned, 0, "solver should assign all jobs");
}

/// A candidate that only fits on an *idle* vehicle (one present in the fleet but
/// with no tour in the saved solution) must still be reported feasible.
///
/// Regression guard: `new_from_solution`/`restore` drops empty routes from
/// `solution.routes`, but the idle vehicle's actor stays available in the
/// registry. `check_job` must consider registry-available routes — otherwise
/// idle shifts are invisible and the fast path can never fill them.
#[test]
fn check_job_considers_idle_vehicle_with_no_tour() {
    // busy vehicle (cap 1, already full) + idle vehicle (cap 10, no tour)
    let vehicles = vec![
        VehicleType {
            type_id: "busy".to_string(),
            vehicle_ids: vec!["busy_1".to_string()],
            capacity: Some(vec![1]),
            ..create_default_vehicle("busy")
        },
        VehicleType {
            type_id: "idle".to_string(),
            vehicle_ids: vec!["idle_1".to_string()],
            capacity: Some(vec![10]),
            ..create_default_vehicle("idle")
        },
    ];

    let (problem, matrix) = build_problem_and_matrix(vehicles, vec![create_delivery_job("job1", (1.0, 0.0))]);

    // Only the busy vehicle has a tour; the idle vehicle is absent (no route).
    let solution_json = build_solution_json("busy_1", "busy", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 1);

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(result.is_feasible, "candidate should be feasible on the idle vehicle");
    let idle = result.vehicles.iter().find(|v| v.vehicle_id == "idle_1").expect("idle vehicle should be evaluated");
    assert!(idle.is_feasible, "idle vehicle should accept the candidate");
}

/// `accept_job` must be able to commit an insertion onto an idle vehicle and
/// serialize the newly-opened tour.
#[test]
fn accept_job_places_candidate_on_idle_vehicle() {
    let vehicles = vec![
        VehicleType {
            type_id: "busy".to_string(),
            vehicle_ids: vec!["busy_1".to_string()],
            capacity: Some(vec![1]),
            ..create_default_vehicle("busy")
        },
        VehicleType {
            type_id: "idle".to_string(),
            vehicle_ids: vec!["idle_1".to_string()],
            capacity: Some(vec![10]),
            ..create_default_vehicle("idle")
        },
    ];

    let (problem, matrix) = build_problem_and_matrix(vehicles, vec![create_delivery_job("job1", (1.0, 0.0))]);

    let solution_json = build_solution_json("busy_1", "busy", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 1);

    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let result = ctx.accept_job(&candidate).expect("accept_job should place candidate on idle vehicle");

    assert!(result.is_feasible);
    assert_eq!(result.vehicle_id, "idle_1", "candidate should be placed on the idle vehicle");

    let json = ctx.to_solution_json().expect("to_solution_json failed");
    assert!(json.contains("candidate1"), "serialized solution should contain the accepted job");
    assert!(json.contains("idle_1"), "serialized solution should contain the newly-opened idle tour");
}

/// When a candidate fits both an active route and an idle vehicle, `accept_job`
/// must prefer extending the active route (cheaper — no fixed cost) over opening
/// the idle vehicle. Guards against the fix making the fast path open shifts
/// unnecessarily. Relies on the default non-zero vehicle fixed cost.
#[test]
fn accept_job_prefers_active_route_over_opening_idle_vehicle() {
    let vehicles = vec![
        VehicleType {
            type_id: "active".to_string(),
            vehicle_ids: vec!["active_1".to_string()],
            capacity: Some(vec![10]),
            ..create_default_vehicle("active")
        },
        VehicleType {
            type_id: "idle".to_string(),
            vehicle_ids: vec!["idle_1".to_string()],
            capacity: Some(vec![10]),
            ..create_default_vehicle("idle")
        },
    ];

    let (problem, matrix) = build_problem_and_matrix(vehicles, vec![create_delivery_job("job1", (1.0, 0.0))]);

    // active_1 has room; idle_1 has no tour.
    let solution_json =
        build_solution_json("active_1", "active", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let result = ctx.accept_job(&candidate).expect("accept_job failed");

    assert!(result.is_feasible);
    assert_eq!(
        result.vehicle_id, "active_1",
        "candidate should extend the active route rather than open the idle vehicle"
    );
}

#[test]
fn check_job_resolves_candidate_coordinate_absent_from_problem() {
    // Regression: a candidate at a coordinate NOT present in the stored problem
    // must be registered via `extra_locations` so it resolves to a real matrix
    // entry. Before the fix it resolved to `None`, yielding a bogus verdict;
    // building a matrix that covers the candidate without registering it also
    // fails with E1504 (matrix/coord-index dimension mismatch).
    let (problem, _) = build_problem_and_matrix(
        vec![create_vehicle_with_capacity("my_vehicle", vec![10])],
        vec![create_delivery_job("job1", (1.0, 0.0))],
    );

    // Candidate delivery at a brand-new coordinate (not the depot or job1).
    let candidate = create_delivery_job("candidate_new_coord", (5.0, 0.0));
    let extra = job_locations(&candidate);
    assert_eq!(extra.len(), 1, "candidate has a single delivery place");

    // Build a matrix covering problem coords + the candidate coord, in the same
    // problem-then-extras order the solver's CoordIndex assigns.
    let unique = CoordIndex::new_with_extra_locations(&problem, &extra).unique();
    let data: Vec<i64> = unique
        .iter()
        .cloned()
        .flat_map(|a| {
            let (a_lat, a_lng) = a.to_lat_lng();
            unique.iter().map(move |b| {
                let (b_lat, b_lng) = b.to_lat_lng();
                ((a_lat - b_lat).powf(2.) + (a_lng - b_lng).powf(2.)).sqrt().round() as i64
            })
        })
        .collect();
    let matrix = create_matrix(data);

    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &extra).expect("cannot build context");
    let result = ctx.check_job(&candidate).expect("check_job failed");

    assert!(
        result.is_feasible,
        "candidate at a coordinate absent from the problem should be feasible when reachable; got {:?}",
        result.vehicles
    );
}

/// Builds a single vehicle whose shift starts at depot (0,0) with NO end (open
/// route), capacity 10. Mirrors an open shift (driver goes off-duty
/// wherever the last drop-off is; no forced return-to-depot).
fn open_windowed_vehicle() -> VehicleType {
    VehicleType {
        shifts: vec![VehicleShift {
            start: ShiftStart { earliest: crate::format_time(0.), latest: None, location: (0.0, 0.0).to_loc() },
            end: None,
            breaks: None,
            reloads: None,
            recharges: None,
            required_stops: None,
            via: None,
        }],
        ..create_vehicle_with_capacity("veh", vec![10])
    }
}

fn open_windowed_solution_json() -> String {
    r#"{
        "statistic": { "cost": 0, "distance": 0, "duration": 0,
            "times": { "driving": 0, "serving": 0, "waiting": 0, "break": 0 } },
        "tours": [{
            "vehicleId": "veh_1",
            "typeId": "veh",
            "shiftIndex": 0,
            "stops": [
                {
                    "location": { "lat": 0.0, "lng": 0.0 },
                    "time": { "arrival": "1970-01-01T00:00:00Z", "departure": "1970-01-01T00:00:00Z" },
                    "distance": 0, "load": [10],
                    "activities": [{ "jobId": "departure", "type": "departure" }]
                },
                {
                    "location": { "lat": 1.0, "lng": 0.0 },
                    "time": { "arrival": "1970-01-01T00:01:40Z", "departure": "1970-01-01T00:01:41Z" },
                    "distance": 1, "load": [9],
                    "activities": [{ "jobId": "job1", "type": "delivery" }]
                },
                {
                    "location": { "lat": 2.0, "lng": 0.0 },
                    "time": { "arrival": "1970-01-01T00:03:20Z", "departure": "1970-01-01T00:03:21Z" },
                    "distance": 2, "load": [8],
                    "activities": [{ "jobId": "job2", "type": "delivery" }]
                }
            ],
            "statistic": { "cost": 0, "distance": 0, "duration": 0,
                "times": { "driving": 0, "serving": 0, "waiting": 0, "break": 0 } }
        }]
    }"#
    .to_string()
}

/// Regression for the OPEN-route insertion-check append false negative.
///
/// Same shape as `can_append_candidate_after_last_stop_with_slack`, but the shift
/// has NO end (open route) and the solution has NO arrival stop. This mirrors a
/// production payload (open shifts) that produced a spurious
/// `TIME_WINDOW_CONSTRAINT` while a full solve placed the same candidate trivially.
///
/// Root cause (fixed in `initial_reader::create_core_route`): for an open route
/// `CoreTour::new` creates only a start activity, so `tour.end()` — which returns
/// `activities.last()` — returned the START activity. The end-schedule block then
/// overwrote the start's schedule with the LAST stop's time (job2's departure),
/// so the forward `update_schedules` pass anchored on that bogus late departure,
/// pushing every job past its window and short-circuiting the leg fold before the
/// feasible append leg was ever evaluated. Guarding the block on
/// `actor.detail.end.is_some()` (a genuine end) instead of `tour.end().is_some()`
/// fixes it. Closed routes are unaffected (they have a real end activity).
#[test]
fn can_append_candidate_after_last_stop_on_open_route() {
    let jobs = vec![
        create_delivery_job_with_times("job1", (1.0, 0.0), vec![(100, 110)], 1.),
        create_delivery_job_with_times("job2", (2.0, 0.0), vec![(200, 210)], 1.),
    ];
    let candidate = create_delivery_job_with_times("candidate", (3.0, 0.0), vec![(300, 900)], 1.);
    let extra = job_locations(&candidate);
    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![open_windowed_vehicle()], jobs, &extra);
    let solution_json = open_windowed_solution_json();
    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &extra).expect("cannot build context");
    let result = ctx.check_job(&candidate).expect("check_job failed");
    assert!(
        result.is_feasible,
        "candidate must be appendable after the last stop on an OPEN route with trailing slack; got {:?}",
        result.vehicles
    );
}

/// Fail-open guard for the open-route path: the fix must not make the check
/// blindly permissive. The candidate sits far away (loc 50) with a tight window
/// [100,110] that cannot be met at ANY position — appending after job2 (served
/// ~201) arrives long past 110, and inserting it before/between the early jobs
/// pushes job1 (window [100,110]) past its own window (50-unit detour). So the
/// check must still report infeasible.
#[test]
fn cannot_insert_unreachable_candidate_on_open_route() {
    let jobs = vec![
        create_delivery_job_with_times("job1", (1.0, 0.0), vec![(100, 110)], 1.),
        create_delivery_job_with_times("job2", (2.0, 0.0), vec![(200, 210)], 1.),
    ];
    let candidate = create_delivery_job_with_times("candidate", (50.0, 0.0), vec![(100, 110)], 1.);
    let extra = job_locations(&candidate);
    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![open_windowed_vehicle()], jobs, &extra);
    let solution_json = open_windowed_solution_json();
    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &extra).expect("cannot build context");
    let result = ctx.check_job(&candidate).expect("check_job failed");
    assert!(
        !result.is_feasible,
        "far candidate with a tight window unreachable at any position must be infeasible; got {:?}",
        result.vehicles
    );
}

/// The mechanical proof that `check_job` and the full solve agree on ferry crossings: both reach
/// their transport through `map_to_problem_with_props` -> `get_problem_blocks`, so a
/// `FeasibilityContext` built from a problem with crossings must carry the same ferry-aware
/// transport a full solve would install, not the plain road transport.
#[test]
fn feasibility_context_transport_is_ferry_aware() {
    use vrp_core::models::common::Profile;
    use vrp_core::models::problem::FerryTransportExtraProperty;

    // quays (1,0) and (99,0) sit right beside the vehicle start and the job, so the ferry leg
    // (1 approach + 5 crossing + 1 egress = 7) is far shorter than the direct road leg (100),
    // exactly mirroring `problem_reader_test.rs`'s installation-site test.
    let mut crossing = create_ferry_crossing("crossing1", (1., 0.), (99., 0.));
    crossing.crossing_sec = 5.;
    crossing.boarding_buffer_sec = 0.;
    crossing.sailings = FerrySailings { a_to_b: vec![FerrySailing { dep: 0., arr: 5. }], b_to_a: vec![] };

    let vehicle = create_default_vehicle_type();
    let vehicle_id = vehicle.vehicle_ids[0].clone();
    let type_id = vehicle.type_id.clone();

    let problem = Problem {
        plan: Plan { jobs: vec![create_delivery_job("job1", (100., 0.))], ..create_empty_plan() },
        fleet: Fleet { vehicles: vec![vehicle], ..create_default_fleet() },
        objectives: None,
        ferry_crossings: Some(vec![crossing]),
    };
    let matrix = create_matrix_from_problem(&problem);

    // idle vehicle, no stops served - only the ferry-aware transport itself is under test here.
    let solution_json = build_solution_json(&vehicle_id, &type_id, (0., 0.), vec![], 10);

    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");

    let ferry_transport = ctx.problem.extras.get_ferry_transport().expect("ferry transport published");
    assert_eq!(ferry_transport.index.crossings().len(), 1);

    // plan jobs enter the coordinate index before fleet locations, so job1 is 0 and the vehicle's
    // (0,0) start/end is 1.
    let profile = Profile::default();
    let road_duration = ferry_transport.road.duration_approx(&profile, 1, 0);
    let context_duration = ctx.problem.transport.duration_approx(&profile, 1, 0);

    assert_eq!(road_duration, 100.);
    assert_eq!(context_duration, 7., "FeasibilityContext's transport must be the ferry-aware one");
}

/// job1 and job2 as in `can_append_candidate_after_last_stop_with_slack`.
fn windowed_jobs() -> Vec<Job> {
    vec![
        create_delivery_job_with_times("job1", (1.0, 0.0), vec![(100, 110)], 1.),
        create_delivery_job_with_times("job2", (2.0, 0.0), vec![(200, 210)], 1.),
    ]
}

/// The candidate's window [215, 230] opens after job2's closes, so it can only follow job2. The vehicle leaves job2
/// at (2,0) at 201 and pulls in at (3,0) at 202: the window is met with a stop duration of 20 (ready at 222) and missed
/// with 60 (ready at 262).
fn stop_candidate(stop_duration: Option<Float>) -> Job {
    set_stop_duration(create_delivery_job_with_times("candidate", (3.0, 0.0), vec![(215, 230)], 1.), stop_duration)
}

fn windowed_context_with_candidates(vehicle: VehicleType, candidate: &Job) -> Result<FeasibilityContext, GenericError> {
    let (problem, matrix) =
        build_problem_and_matrix_with_extra(vec![vehicle], windowed_jobs(), &job_locations(candidate));

    FeasibilityContext::new_with_candidates(
        problem,
        vec![matrix],
        &windowed_solution_json(),
        std::slice::from_ref(candidate),
    )
}

#[test]
fn gives_a_candidate_at_a_new_location_its_stop_duration() {
    for (stop_duration, is_feasible) in [(None, true), (Some(20.), true), (Some(60.), false)] {
        let candidate = stop_candidate(stop_duration);
        let ctx = windowed_context_with_candidates(windowed_vehicle(1000), &candidate).expect("cannot build context");

        let result = ctx.check_job(&candidate).expect("check_job failed");

        assert_eq!(result.is_feasible, is_feasible, "{stop_duration:?}: {:?}", result.vehicles);
    }
}

#[test]
fn reports_the_stop_duration_of_an_accepted_candidate() {
    let candidate = stop_candidate(Some(20.));
    let mut ctx = windowed_context_with_candidates(windowed_vehicle(1000), &candidate).expect("cannot build context");

    assert!(ctx.accept_job(&candidate).expect("accept_job failed").is_feasible);

    let solution: Solution = serde_json::from_str(&ctx.to_solution_json().unwrap()).unwrap();
    let stop = solution.tours[0]
        .stops
        .iter()
        .filter_map(|stop| stop.as_point())
        .find(|stop| stop.activities.iter().any(|activity| activity.job_id == "candidate"))
        .expect("a stop with the candidate");
    assert_eq!(stop.time.arrival, format_time(202.));
    assert_eq!(stop.parking, Some(Interval { start: format_time(202.), end: format_time(222.) }));
}

#[test]
fn refuses_a_candidate_whose_stop_duration_the_context_was_not_built_with() {
    let candidate = stop_candidate(Some(20.));
    let extra = job_locations(&candidate);
    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![windowed_vehicle(1000)], windowed_jobs(), &extra);
    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &windowed_solution_json(), &extra)
        .expect("cannot build context");

    let error = ctx.check_job(&candidate).expect_err("an unknown stop duration");

    assert!(error.to_string().contains("new_with_candidates"), "{error}");
    assert!(ctx.accept_job(&candidate).is_err());
    assert!(ctx.check_job(&stop_candidate(None)).is_ok());
}

#[test]
fn rejects_candidates_with_an_invalid_or_unsupported_stop_duration() {
    let error = windowed_context_with_candidates(windowed_vehicle(1000), &stop_candidate(Some(-1.)))
        .err()
        .expect("an invalid stop duration");
    assert!(error.to_string().contains("invalid stopDuration"), "{error}");

    let mut vehicle = windowed_vehicle(1000);
    vehicle.shifts[0].breaks = Some(vec![VehicleBreak::Required {
        time: VehicleRequiredBreakTime::OffsetTime { earliest: 500., latest: 500. },
        duration: 10.,
    }]);
    let error = windowed_context_with_candidates(vehicle, &stop_candidate(Some(20.))).err().expect("a conflict");
    assert!(error.to_string().contains("required breaks"), "{error}");
}

#[test]
fn rejects_an_invalid_stop_duration_on_a_context_not_built_with_the_candidate() {
    let extra = job_locations(&stop_candidate(None));
    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![windowed_vehicle(1000)], windowed_jobs(), &extra);
    let mut ctx = FeasibilityContext::new(problem, vec![matrix], &windowed_solution_json(), &extra)
        .expect("cannot build context");

    for stop_duration in [-1., Float::NAN, Float::INFINITY] {
        let candidate = stop_candidate(Some(stop_duration));

        let check_error = ctx.check_job(&candidate).expect_err("an invalid stop duration");
        let accept_error = ctx.accept_job(&candidate).expect_err("an invalid stop duration");

        let expected = "candidate job 'candidate' has an invalid stopDuration: use a finite, non-negative value";
        assert_eq!(check_error.to_string(), expected, "{stop_duration}");
        assert_eq!(accept_error.to_string(), expected, "{stop_duration}");
    }
}

#[test]
fn refuses_a_candidate_needing_a_larger_stop_duration_at_a_known_location() {
    let mut jobs = windowed_jobs();
    jobs[1] = set_stop_duration(jobs[1].clone(), Some(10.));
    let (problem, matrix) = build_problem_and_matrix(vec![windowed_vehicle(1000)], jobs);
    let ctx =
        FeasibilityContext::new(problem, vec![matrix], &windowed_solution_json(), &[]).expect("cannot build context");
    // at job2's location
    let candidate =
        |stop_duration| set_stop_duration(create_delivery_job("candidate", (2.0, 0.0)), Some(stop_duration));

    let error = ctx.check_job(&candidate(20.)).expect_err("a larger stop duration");
    assert!(error.to_string().contains("new_with_candidates"), "{error}");

    for stop_duration in [10., 5.] {
        let result = ctx.check_job(&candidate(stop_duration)).expect("a stop duration the context knows");
        assert!(result.is_feasible, "{stop_duration}: {:?}", result.vehicles);
    }
}

fn create_per_passenger_context(per_passenger: Option<Float>) -> FeasibilityContext {
    let vehicle = create_vehicle_with_capacity("my_vehicle", vec![10]);
    let vehicle = VehicleType { costs: VehicleCosts { per_passenger, ..vehicle.costs.clone() }, ..vehicle };
    let job = Job { passengers: Some(2), ..create_delivery_job("job1", (1.0, 0.0)) };
    let (problem, matrix) = build_problem_and_matrix(vec![vehicle], vec![job]);
    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context")
}

#[test]
fn per_passenger_cost_is_part_of_the_cost_delta_and_the_written_solution() {
    let candidate = Job { passengers: Some(3), ..create_delivery_job("candidate1", (2.0, 0.0)) };
    let cost_delta = |ctx: &FeasibilityContext| {
        ctx.check_job(&candidate).expect("check_job failed").vehicles[0].cost_delta.expect("no cost delta")
    };
    let tour_cost = |ctx: &FeasibilityContext| {
        let solution: Solution = serde_json::from_str(&ctx.to_solution_json().unwrap()).unwrap();
        solution.tours[0].statistic.cost
    };
    let (mut with_fee, mut without_fee) =
        (create_per_passenger_context(Some(100.)), create_per_passenger_context(None));

    assert_eq!(cost_delta(&with_fee) - cost_delta(&without_fee), 300.);
    assert_eq!(tour_cost(&with_fee) - tour_cost(&without_fee), 200.);

    with_fee.accept_job(&candidate).expect("cannot accept candidate");
    without_fee.accept_job(&candidate).expect("cannot accept candidate");

    assert_eq!(tour_cost(&with_fee) - tour_cost(&without_fee), 500.);
}

fn create_free_duration_context(free_duration: Option<Float>) -> FeasibilityContext {
    let vehicle = create_vehicle_with_capacity("my_vehicle", vec![10]);
    let costs = VehicleCosts { distance: 0., time: 1., free_duration, ..vehicle.costs.clone() };
    let vehicle = VehicleType { costs, ..vehicle };
    let job = create_delivery_job("job1", (1.0, 0.0));
    let candidate_location = Location::Coordinate { lat: 2.0, lng: 0.0 };
    let extra = [candidate_location];
    let (problem, matrix) = build_problem_and_matrix_with_extra(vec![vehicle], vec![job], &extra);
    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0.0, 0.0), vec![("job1", "delivery", (1.0, 0.0))], 10);

    FeasibilityContext::new(problem, vec![matrix], &solution_json, &extra).expect("cannot build context")
}

#[test]
fn free_duration_is_part_of_the_cost_delta_and_the_written_solution() {
    // the saved tour takes 3 with the service, the candidate makes it 6
    let candidate = create_delivery_job("candidate1", (2.0, 0.0));
    let cost_delta = |ctx: &FeasibilityContext| {
        ctx.check_job(&candidate).expect("check_job failed").vehicles[0].cost_delta.expect("no cost delta")
    };
    let tour_cost = |ctx: &FeasibilityContext| {
        let solution: Solution = serde_json::from_str(&ctx.to_solution_json().unwrap()).unwrap();
        solution.tours[0].statistic.cost
    };
    let (mut free, mut paid) = (create_free_duration_context(Some(4.)), create_free_duration_context(None));

    assert_eq!(cost_delta(&paid) - cost_delta(&free), 3. - 2.);
    assert_eq!(tour_cost(&paid), 10. + 3.);
    assert_eq!(tour_cost(&free), 10.);

    free.accept_job(&candidate).expect("cannot accept candidate");
    paid.accept_job(&candidate).expect("cannot accept candidate");

    assert_eq!(tour_cost(&paid), 10. + 6.);
    assert_eq!(tour_cost(&free), 10. + 2.);
}

#[test]
fn refuses_a_candidate_with_invalid_passengers() {
    let ctx = create_per_passenger_context(Some(100.));

    let result = ctx.check_job(&Job { passengers: Some(0), ..create_delivery_job("candidate1", (2.0, 0.0)) });

    assert!(result.is_err_and(|err| err.to_string().contains("invalid passengers")));
}

/// A saved tour must keep out a candidate with another compatibility value, also when the candidate is
/// checked before anything is inserted into the tour.
#[test]
fn check_job_respects_compatibility_of_jobs_in_saved_tour() {
    let vehicles = vec![VehicleType { capacity: Some(vec![10]), ..create_default_vehicle("my_vehicle") }];
    let jobs = vec![create_delivery_job_with_compatibility("job1", (1., 0.), "food")];
    let (problem, matrix) = build_problem_and_matrix(vehicles, jobs);
    let solution_json =
        build_solution_json("my_vehicle_1", "my_vehicle", (0., 0.), vec![("job1", "delivery", (1., 0.))], 1);
    let ctx = FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context");
    let check = |compatibility: &str| {
        ctx.check_job(&create_delivery_job_with_compatibility("candidate", (1., 0.), compatibility))
            .expect("check_job failed")
    };

    assert!(check("food").is_feasible);

    let result = check("junk");
    assert!(!result.is_feasible);
    assert_eq!(result.vehicles[0].violations[0].code, "COMPATIBILITY_CONSTRAINT");
}

/// Creates two contexts with the same saved tour with two jobs: the first one has different compatibility values there,
/// the second one has none.
fn create_mixed_compatibility_contexts(
    capacity: i32,
    limits: Option<VehicleLimits>,
) -> (FeasibilityContext, FeasibilityContext) {
    let create_context = |jobs: Vec<Job>| {
        let vehicles = vec![VehicleType {
            capacity: Some(vec![capacity]),
            limits: limits.clone(),
            ..create_default_vehicle("my_vehicle")
        }];
        // NOTE: the problem has the compatibility feature only when there is a job with a value in the plan
        let (problem, matrix) = build_problem_and_matrix(vehicles, jobs);
        let stops = vec![("job1", "delivery", (1., 0.)), ("job2", "delivery", (4., 0.))];
        let solution_json = build_solution_json("my_vehicle_1", "my_vehicle", (0., 0.), stops, 2);

        FeasibilityContext::new(problem, vec![matrix], &solution_json, &[]).expect("cannot build context")
    };

    (
        create_context(vec![
            create_delivery_job_with_compatibility("job1", (1., 0.), "food"),
            create_delivery_job_with_compatibility("job2", (4., 0.), "junk"),
        ]),
        create_context(vec![create_delivery_job("job1", (1., 0.)), create_delivery_job("job2", (4., 0.))]),
    )
}

fn get_vehicle_answer(ctx: &FeasibilityContext, candidate: &Job) -> (Option<Float>, Vec<String>) {
    let result = ctx.check_job(candidate).expect("check_job failed");
    assert_eq!(result.vehicles.len(), 1);

    (result.vehicles[0].cost_delta, result.vehicles[0].violations.iter().map(|v| v.code.clone()).collect())
}

parameterized_test! {check_job_sees_all_jobs_of_saved_tour_with_mixed_compatibility, (capacity, max_duration, expected, expected_with_value), {
    check_job_sees_all_jobs_of_saved_tour_with_mixed_compatibility_impl(capacity, max_duration, expected, expected_with_value);
}}

check_job_sees_all_jobs_of_saved_tour_with_mixed_compatibility! {
    case_01_fits: (3, None, None, "COMPATIBILITY_CONSTRAINT"),
    // capacity is checked before compatibility
    case_02_capacity: (2, None, Some("CAPACITY_CONSTRAINT"), "CAPACITY_CONSTRAINT"),
    // the tour takes 10 with the two jobs, the candidate adds its service time
    case_03_duration: (3, Some(10.), Some("MAX_DURATION_CONSTRAINT"), "COMPATIBILITY_CONSTRAINT"),
}

fn check_job_sees_all_jobs_of_saved_tour_with_mixed_compatibility_impl(
    capacity: i32,
    max_duration: Option<Float>,
    expected: Option<&str>,
    expected_with_value: &str,
) {
    let limits = max_duration.map(|max_duration| VehicleLimits {
        max_distance: None,
        max_duration: Some(max_duration),
        tour_size: None,
    });
    let candidate = create_delivery_job("candidate", (4., 0.));

    // NOTE: jobs of a tour are enumerated in different order from one context to another
    (0..20).for_each(|_| {
        let (mixed, plain) = create_mixed_compatibility_contexts(capacity, limits.clone());

        let (cost_delta, violations) = get_vehicle_answer(&mixed, &candidate);

        assert_eq!(violations, expected.map(String::from).into_iter().collect::<Vec<_>>());
        // the tour visits the candidate's location already
        assert_eq!(cost_delta, expected.is_none().then_some(0.));
        assert_eq!((cost_delta, violations), get_vehicle_answer(&plain, &candidate));

        ["food", "junk", "toys"].into_iter().for_each(|compatibility| {
            let candidate = create_delivery_job_with_compatibility("candidate", (4., 0.), compatibility);
            assert_eq!(get_vehicle_answer(&mixed, &candidate), (None, vec![expected_with_value.to_string()]));
        });
    });
}

#[test]
fn to_solution_json_keeps_saved_tour_with_mixed_compatibility() {
    let get_plan = |ctx: &FeasibilityContext| {
        let solution: Solution = serde_json::from_str(&ctx.to_solution_json().unwrap()).unwrap();
        let job_ids = solution.tours.iter().map(get_ids_from_tour).collect::<Vec<_>>();
        assert!(solution.unassigned.is_none());

        (job_ids, solution.statistic.cost)
    };
    let (mut mixed, plain) = create_mixed_compatibility_contexts(3, None);

    let (job_ids, cost) = get_plan(&mixed);
    assert_eq!(job_ids, vec![["departure", "job1", "job2", "arrival"].map(|id| to_strings(vec![id])).to_vec()]);
    assert_eq!((job_ids, cost), get_plan(&plain));

    mixed.accept_job(&create_delivery_job("candidate", (4., 0.))).expect("cannot accept candidate");
    let (job_ids, _) = get_plan(&mixed);
    let job_ids = job_ids.into_iter().flatten().flatten().collect::<HashSet<_>>();
    assert_eq!(job_ids, to_strings(vec!["departure", "job1", "job2", "candidate", "arrival"]).into_iter().collect());
}
