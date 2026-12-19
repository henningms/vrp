//! Provides insertion feasibility checking against an existing solution.
//!
//! This module evaluates whether a candidate job can be feasibly inserted into the
//! current schedule without running the full solver, returning per-vehicle results
//! with cost deltas and constraint violation details.

#[cfg(test)]
#[path = "../../tests/unit/format/feasibility_test.rs"]
mod feasibility_test;

use crate::format::problem::job_reader::convert_api_job_to_core;
use crate::format::problem::{
    ApiProblem, Matrix, ProblemProperties, deserialize_matrix, deserialize_problem, get_problem_properties,
    map_to_problem_with_props,
};
use crate::format::solution::map_code_reason;
use crate::format::solution::read_init_solution;
use crate::format::{
    CoordIndex, CoordIndexExtraProperty, CoreProblem, Location, ShiftIndexDimension, VehicleTypeDimension,
};
use crate::validation::{get_stop_duration_conflict, is_valid_stop_duration};
use serde::{Deserialize, Serialize};
use std::io::BufReader;
use std::sync::Arc;
use vrp_core::construction::heuristics::{
    BestResultSelector, EvaluationContext, InsertionPosition, InsertionResult, LegSelection, ResultSelector,
    UnassignmentInfo, apply_insertion_success, eval_job_insertion_in_route,
};
use vrp_core::models::problem::{StopDurationsExtraProperty, VehicleIdDimension};
use vrp_core::prelude::*;

type ApiJob = crate::format::problem::Job;

/// Collects every place location referenced by a candidate job, in the same
/// task order `CoordIndex` uses (pickups → deliveries → replacements →
/// services). Pass the result as `extra_locations` to [`FeasibilityContext::new`]
/// (and append the same coordinates, in this order, when building the routing
/// matrix) so a candidate that introduces new coordinates is index-aligned.
/// [`FeasibilityContext::new_with_candidates`] registers them itself.
pub fn job_locations(job: &ApiJob) -> Vec<Location> {
    [job.pickups.as_ref(), job.deliveries.as_ref(), job.replacements.as_ref(), job.services.as_ref()]
        .into_iter()
        .flatten()
        .flat_map(|tasks| tasks.iter())
        .flat_map(|task| task.places.iter())
        .map(|place| place.location.clone())
        .collect()
}

fn get_stop_durations(job: &ApiJob) -> impl Iterator<Item = Float> + '_ {
    job.all_tasks_iter().flat_map(|task| task.places.iter()).filter_map(|place| place.stop_duration)
}

/// Refuses a negative or non-finite stop duration, as the problem validation does for a plan job.
fn check_valid_stop_durations(candidate: &ApiJob) -> Result<(), GenericError> {
    if get_stop_durations(candidate).all(is_valid_stop_duration) {
        Ok(())
    } else {
        Err(format!("candidate job '{}' has an invalid stopDuration: use a finite, non-negative value", candidate.id)
            .into())
    }
}

/// Refuses a passenger count below one, as the problem validation does for a plan job.
fn check_valid_passengers(candidate: &ApiJob) -> Result<(), GenericError> {
    if candidate.passengers.is_some_and(|passengers| passengers < 1) {
        Err(format!("candidate job '{}' has invalid passengers: use a positive number", candidate.id).into())
    } else {
        Ok(())
    }
}

/// Information about a constraint violation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConstraintViolationInfo {
    /// A human-readable constraint code (e.g. "CAPACITY_CONSTRAINT").
    pub code: String,
    /// A human-readable description of the violation.
    pub description: String,
}

/// Per-vehicle feasibility result.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VehicleFeasibility {
    /// The vehicle instance id (e.g. "my_vehicle_1").
    pub vehicle_id: String,
    /// The vehicle type id (e.g. "my_vehicle").
    pub type_id: String,
    /// The shift index of the vehicle.
    pub shift_index: usize,
    /// Whether the candidate job can be inserted into this vehicle's route.
    pub is_feasible: bool,
    /// The insertion cost delta if feasible.
    pub cost_delta: Option<Float>,
    /// Constraint violations if infeasible.
    pub violations: Vec<ConstraintViolationInfo>,
}

/// Top-level feasibility check result.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FeasibilityResult {
    /// Whether the candidate job can be inserted into at least one vehicle.
    pub is_feasible: bool,
    /// Per-vehicle feasibility details.
    pub vehicles: Vec<VehicleFeasibility>,
}

/// Pre-built context for performing repeated feasibility checks.
///
/// Reconstructs route state from a problem + solution pair once, then allows
/// checking multiple candidate jobs against the same solution state.
pub struct FeasibilityContext {
    problem: Arc<CoreProblem>,
    insertion_ctx: InsertionContext,
    api_problem: ApiProblem,
    properties: ProblemProperties,
}

impl FeasibilityContext {
    /// Creates a new feasibility context from API-level problem, matrices, and solution JSON.
    ///
    /// All constraint features (skills, compatibility, order, etc.) are force-enabled
    /// so that a candidate job introducing a new constraint type is still checked correctly.
    /// `extra_locations` are coordinates referenced by the candidate job(s) that
    /// will be passed to [`check_job`](Self::check_job)/[`accept_job`](Self::accept_job) but are NOT present in the
    /// stored problem (e.g. a brand-new booking pickup/dropoff). They are
    /// registered in the `CoordIndex` so the candidate's locations resolve to
    /// valid matrix indices instead of `None`. The caller MUST build `matrices`
    /// with the same problem-then-extras coordinate ordering (see
    /// [`job_locations`]); pass `&[]` when every candidate coordinate is already
    /// part of the problem.
    ///
    /// `matrices` may carry `durationOffsets`: give the cells to and from the extra locations their profiles like any
    /// other cell.
    ///
    /// Use [`FeasibilityContext::new_with_candidates`] instead whenever a candidate has a `stopDuration`: this
    /// context knows only the stop durations of the problem's own jobs.
    pub fn new(
        api_problem: ApiProblem,
        matrices: Vec<Matrix>,
        solution_json: &str,
        extra_locations: &[Location],
    ) -> Result<Self, GenericError> {
        Self::build(api_problem, matrices, solution_json, extra_locations, &[])
    }

    /// Creates a new feasibility context which knows the candidate jobs that will be passed to
    /// [`check_job`](Self::check_job)/[`accept_job`](Self::accept_job): their locations are registered as
    /// `extra_locations` are in [`FeasibilityContext::new`] (build `matrices` with the problem's coordinates followed
    /// by each candidate's [`job_locations`], in order), and their places' stop durations apply.
    ///
    /// Use it whenever a candidate has a `stopDuration`. Every candidate's stop duration applies from build time and to
    /// the existing routes too: a route already visiting a candidate's location pays the larger stop duration there
    /// whether or not that candidate is accepted. So build a context with only the candidates checked together.
    ///
    /// Returns an error when a candidate's stop duration is negative or non-finite, or positive in a problem with a
    /// feature which cannot be combined with stop durations.
    pub fn new_with_candidates(
        api_problem: ApiProblem,
        matrices: Vec<Matrix>,
        solution_json: &str,
        candidates: &[ApiJob],
    ) -> Result<Self, GenericError> {
        let conflict = get_stop_duration_conflict(&api_problem);

        for candidate in candidates {
            check_valid_stop_durations(candidate)?;

            let has_positive = get_stop_durations(candidate).any(|stop_duration| stop_duration > 0.);
            if let Some(feature) = conflict.filter(|_| has_positive) {
                return Err(format!(
                    "candidate job '{}' has a stopDuration, which cannot be combined with {feature}",
                    candidate.id
                )
                .into());
            }
        }

        let extra_locations = candidates.iter().flat_map(job_locations).collect::<Vec<_>>();

        Self::build(api_problem, matrices, solution_json, &extra_locations, candidates)
    }

    fn build(
        api_problem: ApiProblem,
        matrices: Vec<Matrix>,
        solution_json: &str,
        extra_locations: &[Location],
        candidates: &[ApiJob],
    ) -> Result<Self, GenericError> {
        let properties = get_problem_properties(&api_problem, &matrices).with_all_constraints_enabled();

        let coord_index = CoordIndex::new_with_extra_locations(&api_problem, extra_locations);
        let core_problem: CoreProblem =
            map_to_problem_with_props(api_problem.clone(), matrices, coord_index, Some(properties.clone()), candidates)
                .map_err(|e: crate::format::MultiFormatError| e.to_string())?;
        let core_problem = Arc::new(core_problem);

        let random: Arc<dyn Random> = Arc::new(DefaultRandom::default());
        let environment = Arc::new(Environment::default());

        let solution = read_init_solution(BufReader::new(solution_json.as_bytes()), core_problem.clone(), random)?;

        let insertion_ctx =
            InsertionContext::new_from_fixed_solution(core_problem.clone(), (solution, None), environment);

        Ok(Self { problem: core_problem, insertion_ctx, api_problem, properties })
    }

    /// Checks whether the given candidate API job can be feasibly inserted.
    pub fn check_job(&self, candidate: &ApiJob) -> Result<FeasibilityResult, GenericError> {
        let coord_index =
            self.problem.extras.get_coord_index().ok_or_else(|| GenericError::from("cannot get coord index"))?;
        self.check_known_stop_durations(candidate, &coord_index)?;
        check_valid_passengers(candidate)?;

        let core_job = convert_api_job_to_core(candidate, &self.api_problem, &self.properties, &coord_index);

        let result_selector = BestResultSelector::default();
        let goal = &self.problem.goal;

        let mut vehicles = Vec::new();

        // Evaluate existing routes AND idle vehicles still available in the
        // registry. `new_from_fixed_solution`/`restore` removes empty routes from
        // `solution.routes`, but the corresponding actors remain available in
        // the registry. Chaining them in mirrors the core solver's route
        // selector (`construction::heuristics::selectors`) so a candidate can be
        // placed onto an idle shift instead of being reported infeasible.
        let routes =
            self.insertion_ctx.solution.routes.iter().chain(self.insertion_ctx.solution.registry.next_route_all());

        for route_ctx in routes {
            let actor = &route_ctx.route().actor;
            let vehicle_id = actor.vehicle.dimens.get_vehicle_id().cloned().unwrap_or_default();
            let type_id = actor.vehicle.dimens.get_vehicle_type().cloned().unwrap_or_default();
            let shift_index = actor.vehicle.dimens.get_shift_index().copied().unwrap_or_default();

            let eval_ctx = EvaluationContext {
                goal,
                job: &core_job,
                leg_selection: &LegSelection::Exhaustive,
                result_selector: &result_selector,
            };

            let result = eval_job_insertion_in_route(
                &self.insertion_ctx,
                &eval_ctx,
                route_ctx,
                InsertionPosition::Any,
                InsertionResult::make_failure(),
            );

            let vehicle_result = match result {
                InsertionResult::Success(success) => {
                    let cost_delta: Float = success.cost.iter().sum();
                    VehicleFeasibility {
                        vehicle_id,
                        type_id,
                        shift_index,
                        is_feasible: true,
                        cost_delta: Some(cost_delta),
                        violations: vec![],
                    }
                }
                InsertionResult::Failure(failure) => {
                    let (code, description) = map_code_reason(failure.constraint);
                    VehicleFeasibility {
                        vehicle_id,
                        type_id,
                        shift_index,
                        is_feasible: false,
                        cost_delta: None,
                        violations: vec![ConstraintViolationInfo {
                            code: code.to_string(),
                            description: description.to_string(),
                        }],
                    }
                }
            };

            vehicles.push(vehicle_result);
        }

        let is_feasible = vehicles.iter().any(|v| v.is_feasible);

        Ok(FeasibilityResult { is_feasible, vehicles })
    }

    /// Finds the best feasible insertion for the candidate job and applies it to the internal state.
    ///
    /// After this call the insertion context is updated as if the job had been assigned,
    /// so subsequent `check_job` / `accept_job` calls see the new state.
    pub fn accept_job(&mut self, candidate: &ApiJob) -> Result<VehicleFeasibility, GenericError> {
        let coord_index =
            self.problem.extras.get_coord_index().ok_or_else(|| GenericError::from("cannot get coord index"))?;
        self.check_known_stop_durations(candidate, &coord_index)?;
        check_valid_passengers(candidate)?;

        let core_job = convert_api_job_to_core(candidate, &self.api_problem, &self.properties, &coord_index);

        let result_selector = BestResultSelector::default();
        let goal = &self.problem.goal;

        let mut best = InsertionResult::make_failure();

        // Consider existing routes AND idle vehicles available in the registry
        // (see `check_job` for why). `BestResultSelector` picks the globally
        // cheapest insertion, and `apply_insertion_success` pulls a chosen
        // registry route into `solution.routes`, so committing onto an idle
        // vehicle works with the existing core machinery.
        let routes =
            self.insertion_ctx.solution.routes.iter().chain(self.insertion_ctx.solution.registry.next_route_all());

        for route_ctx in routes {
            let eval_ctx = EvaluationContext {
                goal,
                job: &core_job,
                leg_selection: &LegSelection::Exhaustive,
                result_selector: &result_selector,
            };

            best = result_selector.select_insertion(
                &self.insertion_ctx,
                best,
                eval_job_insertion_in_route(
                    &self.insertion_ctx,
                    &eval_ctx,
                    route_ctx,
                    InsertionPosition::Any,
                    InsertionResult::make_failure(),
                ),
            );
        }

        match best {
            InsertionResult::Success(success) => {
                let actor = &success.actor;
                let vehicle_id = actor.vehicle.dimens.get_vehicle_id().cloned().unwrap_or_default();
                let type_id = actor.vehicle.dimens.get_vehicle_type().cloned().unwrap_or_default();
                let shift_index = actor.vehicle.dimens.get_shift_index().copied().unwrap_or_default();
                let cost_delta: Float = success.cost.iter().sum();

                apply_insertion_success(&mut self.insertion_ctx, success);
                self.problem.goal.accept_solution_state(&mut self.insertion_ctx.solution);

                Ok(VehicleFeasibility {
                    vehicle_id,
                    type_id,
                    shift_index,
                    is_feasible: true,
                    cost_delta: Some(cost_delta),
                    violations: vec![],
                })
            }
            InsertionResult::Failure(_) => Err("no feasible insertion found for candidate job".into()),
        }
    }

    /// Refuses a candidate needing a larger stop duration than the context's table holds: the transport and the
    /// routes' schedules were built with that table, so an answer would silently use the smaller one.
    fn check_known_stop_durations(&self, candidate: &ApiJob, coord_index: &CoordIndex) -> Result<(), GenericError> {
        check_valid_stop_durations(candidate)?;

        let stop_durations = self.problem.extras.get_stop_durations();
        let known_stop_duration =
            |location: &Location| match (stop_durations.as_ref(), coord_index.get_by_loc(location)) {
                (Some(stop_durations), Some(index)) => stop_durations.get(index),
                _ => 0.,
            };

        let has_unknown = candidate
            .all_tasks_iter()
            .flat_map(|task| task.places.iter())
            // a custom location has no position, and its index lies past the matrix
            .filter(|place| !matches!(place.location, Location::Custom { .. }))
            .any(|place| place.stop_duration.is_some_and(|value| value > known_stop_duration(&place.location)));

        if has_unknown {
            Err(format!(
                "candidate job '{}' has a stopDuration the context was not built with: build the context with \
                 FeasibilityContext::new_with_candidates",
                candidate.id
            )
            .into())
        } else {
            Ok(())
        }
    }

    /// Serializes the current solution state to a JSON string.
    ///
    /// Builds a domain `Solution` from the internal `InsertionContext` and converts it
    /// to the pragmatic API format. Useful for persisting state or rebuilding the context later.
    pub fn to_solution_json(&self) -> Result<String, GenericError> {
        use crate::format::solution::{PragmaticOutputType, create_solution, serialize_solution};
        use std::io::BufWriter;

        let cost = self.insertion_ctx.get_total_cost().unwrap_or(0.);

        let routes: Vec<vrp_core::models::solution::Route> =
            self.insertion_ctx.solution.routes.iter().map(|rc| rc.route().deep_copy()).collect();

        let registry = self.insertion_ctx.solution.registry.resources().deep_copy();

        let unassigned: Vec<(vrp_core::prelude::Job, UnassignmentInfo)> = self
            .insertion_ctx
            .solution
            .unassigned
            .iter()
            .chain(self.insertion_ctx.solution.required.iter().map(|job| (job, &UnassignmentInfo::Unknown)))
            .map(|(job, info)| (job.clone(), info.clone()))
            .collect();

        let domain_solution = vrp_core::models::Solution { cost, registry, routes, unassigned, telemetry: None };

        let api_solution = create_solution(&self.problem, &domain_solution, &PragmaticOutputType::OnlyPragmatic);

        let mut writer = BufWriter::new(Vec::new());
        serialize_solution(&api_solution, &mut writer).map_err(|e| GenericError::from(e.to_string()))?;

        String::from_utf8(writer.into_inner().map_err(|e| GenericError::from(e.to_string()))?)
            .map_err(|e| GenericError::from(e.to_string()))
    }
}

/// Convenience function: check insertion feasibility from JSON strings.
///
/// Parses problem, matrices, and solution from JSON, creates a `FeasibilityContext`,
/// evaluates the candidate job, and returns the result as a JSON string.
pub fn check_insertion_feasibility(
    problem_json: &str,
    matrices_json: Vec<&str>,
    solution_json: &str,
    candidate_job_json: &str,
) -> Result<String, GenericError> {
    let api_problem: crate::format::problem::Problem = deserialize_problem(BufReader::new(problem_json.as_bytes()))
        .map_err(|e: crate::format::MultiFormatError| e.to_string())?;

    let matrices: Vec<Matrix> = matrices_json
        .into_iter()
        .map(|m| {
            deserialize_matrix(BufReader::new(m.as_bytes())).map_err(|e: crate::format::MultiFormatError| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;

    let candidate: ApiJob = serde_json::from_str(candidate_job_json).map_err(|e: serde_json::Error| e.to_string())?;

    let ctx = FeasibilityContext::new_with_candidates(
        api_problem,
        matrices,
        solution_json,
        std::slice::from_ref(&candidate),
    )?;
    let result = ctx.check_job(&candidate)?;

    serde_json::to_string_pretty(&result).map_err(|e: serde_json::Error| e.to_string().into())
}
