//! A compatibility feature provides the way to avoid assigning some jobs in the same tour.

#[cfg(test)]
#[path = "../../../tests/unit/construction/features/compatibility_test.rs"]
mod compatibility_test;

use super::*;
use std::collections::{BTreeMap, BTreeSet};

custom_dimension!(pub JobCompatibility typeof String);
custom_tour_state!(CurrentCompatibility typeof TourCompatibility);

/// Specifies compatibility of the jobs in a tour.
#[derive(Clone, Debug, Eq, PartialEq)]
enum TourCompatibility {
    /// All jobs with a value have this one.
    Single(String),
    /// Jobs have different values which is possible only when they are locked or the solution is fixed.
    Mixed,
}

/// Creates a compatibility feature as a hard constraint.
pub fn create_compatibility_feature(name: &str, code: ViolationCode) -> Result<Feature, GenericError> {
    FeatureBuilder::default()
        .with_name(name)
        .with_constraint(CompatibilityConstraint { code })
        .with_state(CompatibilityState {})
        .build()
}

struct CompatibilityConstraint {
    code: ViolationCode,
}

impl FeatureConstraint for CompatibilityConstraint {
    fn evaluate(&self, move_ctx: &MoveContext<'_>) -> Option<ConstraintViolation> {
        match move_ctx {
            MoveContext::Route { route_ctx, job, .. } => job.dimens().get_job_compatibility().and_then(|job_compat| {
                match route_ctx.state().get_current_compatibility() {
                    None => None,
                    Some(TourCompatibility::Single(route_compat)) if job_compat == route_compat => None,
                    _ => ConstraintViolation::fail(self.code),
                }
            }),
            MoveContext::Activity { .. } => None,
        }
    }

    fn merge(&self, source: Job, candidate: Job) -> Result<Job, ViolationCode> {
        match (source.dimens().get_job_compatibility(), candidate.dimens().get_job_compatibility()) {
            (None, None) => Ok(source),
            (Some(s_compat), Some(c_compat)) if s_compat == c_compat => Ok(source),
            _ => Err(self.code),
        }
    }
}

struct CompatibilityState {}

impl FeatureState for CompatibilityState {
    fn accept_insertion(&self, solution_ctx: &mut SolutionContext, route_index: usize, job: &Job) {
        if job.dimens().get_job_compatibility().is_some() {
            self.accept_route_state(solution_ctx.routes.get_mut(route_index).unwrap())
        }
    }

    fn accept_route_state(&self, route_ctx: &mut RouteContext) {
        let new_comp = get_route_compatibility(route_ctx);
        let current_compat = route_ctx.state().get_current_compatibility();

        match (new_comp, current_compat) {
            (None, None) => {}
            (None, Some(_)) => {
                route_ctx.state_mut().remove_current_compatibility();
            }
            (Some(value), None) | (Some(value), Some(_)) => route_ctx.state_mut().set_current_compatibility(value),
        }
    }

    fn accept_initial_solution(&self, solution_ctx: &mut SolutionContext) {
        let SolutionContext { routes, locked, unassigned, .. } = solution_ctx;

        routes.iter_mut().for_each(|route_ctx| {
            let jobs = get_surplus_jobs(route_ctx, |job| locked.contains(job));
            jobs.into_iter().for_each(|job| {
                route_ctx.route_mut().tour.remove(&job);
                unassigned.insert(job, UnassignmentInfo::Unknown);
            });
        });
    }

    fn accept_solution_state(&self, solution_ctx: &mut SolutionContext) {
        solution_ctx
            .routes
            .iter_mut()
            .filter(|route_ctx| route_ctx.is_stale())
            .for_each(|route_ctx| self.accept_route_state(route_ctx));
    }
}

fn get_route_compatibility(route_ctx: &RouteContext) -> Option<TourCompatibility> {
    let mut values = route_ctx.route().tour.jobs().filter_map(|job| job.dimens().get_job_compatibility());

    values.next().map(|first| {
        if values.all(|value| value == first) {
            TourCompatibility::Single(first.clone())
        } else {
            TourCompatibility::Mixed
        }
    })
}

/// Gets the jobs to remove from a tour with different values. The value of locked jobs stays, otherwise the one which
/// most jobs have, and the first in lexicographical order when there are several. Locked jobs are never returned, also
/// when they are locked to another tour: the search does not move them.
fn get_surplus_jobs(route_ctx: &RouteContext, is_locked: impl Fn(&Job) -> bool) -> Vec<Job> {
    let jobs = route_ctx
        .route()
        .tour
        .jobs()
        .filter_map(|job| job.dimens().get_job_compatibility().map(|value| (job, value)))
        .collect::<Vec<_>>();

    let counts = jobs.iter().fold(BTreeMap::<_, usize>::new(), |mut acc, (_, value)| {
        *acc.entry(*value).or_default() += 1;
        acc
    });

    if counts.len() < 2 {
        return Vec::default();
    }

    let locked_values = jobs.iter().filter(|(job, _)| is_locked(job)).map(|(_, value)| *value).collect::<BTreeSet<_>>();
    let kept_value = match locked_values.len() {
        0 => counts.iter().rev().max_by_key(|(_, count)| **count).map(|(value, _)| *value),
        1 => locked_values.first().copied(),
        // any other value conflicts with at least one locked job
        _ => None,
    };

    jobs.into_iter()
        .filter(|(job, value)| Some(*value) != kept_value && !is_locked(job))
        .map(|(job, _)| job.clone())
        .collect()
}
