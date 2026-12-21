#[cfg(test)]
#[path = "../../../../tests/unit/solver/search/recreate/recreate_with_regret_test.rs"]
mod recreate_with_regret_test;

use crate::construction::heuristics::*;
use crate::models::problem::{Job, JobIdDimension};
use crate::solver::RefinementContext;
use crate::solver::search::{ConfigurableRecreate, Recreate};
use rosomaxa::utils::{ParallelismPolicy, Random, parallel_collect};
use std::sync::Arc;

/// A recreate strategy which computes the difference in cost of inserting customer in its
/// best and kth best route, where `k` is a user-defined parameter. Then it inserts the
/// customer with the max difference in its least cost position.
pub struct RecreateWithRegret {
    recreate: ConfigurableRecreate,
}

impl Recreate for RecreateWithRegret {
    fn run(&self, refinement_ctx: &RefinementContext, insertion_ctx: InsertionContext) -> InsertionContext {
        self.recreate.run(refinement_ctx, insertion_ctx)
    }
}

impl RecreateWithRegret {
    /// Creates a new instance of `RecreateWithRegret`.
    pub fn new(min: usize, max: usize, random: Arc<dyn Random>) -> Self {
        Self {
            recreate: ConfigurableRecreate::new(
                Box::<AllJobSelector>::default(),
                Box::<AllRouteSelector>::default(),
                LegSelection::Stochastic(random.clone()),
                ResultSelection::Stochastic(ResultSelectorProvider::new_default(random)),
                InsertionHeuristic::new(Box::new(RegretInsertionEvaluator::new(min, max))),
            ),
        }
    }

    /// Creates a regret recreate whose per-iteration job pool is capped at `cap`.
    ///
    /// Standard regret evaluates every required job against every route before
    /// committing one insertion. Repeating that scan until all removed jobs are
    /// inserted gives it quadratic growth in the size of a large ruin. A capped
    /// selector keeps the regret signal across a random subset while bounding
    /// each insertion decision; remaining jobs stay required and are considered
    /// by later iterations.
    pub fn with_cap(min: usize, max: usize, random: Arc<dyn Random>, cap: usize) -> Self {
        assert!(cap > 0);

        Self {
            recreate: ConfigurableRecreate::new(
                Box::new(CappedJobSelector::new(cap)),
                Box::<AllRouteSelector>::default(),
                LegSelection::Stochastic(random.clone()),
                ResultSelection::Stochastic(ResultSelectorProvider::new_default(random)),
                InsertionHeuristic::new(Box::new(RegretInsertionEvaluator::new(min, max))),
            ),
        }
    }
}

struct RegretInsertionEvaluator {
    min: usize,
    max: usize,
    fallback_evaluator: PositionInsertionEvaluator,
}

impl RegretInsertionEvaluator {
    /// Creates a new instance of `RegretInsertionEvaluator`.
    pub fn new(min: usize, max: usize) -> Self {
        assert!(min > 0);
        assert!(min <= max);

        Self { min, max, fallback_evaluator: PositionInsertionEvaluator::default() }
    }
}

impl InsertionEvaluator for RegretInsertionEvaluator {
    fn evaluate_all(
        &self,
        insertion_ctx: &InsertionContext,
        jobs: &[&Job],
        routes: &[&RouteContext],
        leg_selection: &LegSelection,
        result_selector: &dyn ResultSelector,
    ) -> InsertionResult {
        let regret_rank = insertion_ctx.environment.random.uniform_int(self.min as i32, self.max as i32) as usize;

        // NOTE no need to proceed with regret, fallback to more performant reducer
        if regret_rank == 1 || jobs.len() <= 1 || routes.len() < regret_rank {
            return self.fallback_evaluator.evaluate_all(insertion_ctx, jobs, routes, leg_selection, result_selector);
        }

        // Compare routes for the same job. Keeping only the winner of each route (or
        // the best route per job) discards the very alternatives needed for regret.
        let results = parallel_collect(jobs, ParallelismPolicy::Default, |job| {
            let eval_ctx = EvaluationContext { goal: &insertion_ctx.problem.goal, job, leg_selection, result_selector };
            let successes = routes.iter().filter_map(|route_ctx| {
                eval_job_insertion_in_route(
                    insertion_ctx,
                    &eval_ctx,
                    route_ctx,
                    InsertionPosition::Any,
                    InsertionResult::make_failure(),
                )
                .try_into()
                .ok()
            });
            get_regret(successes, regret_rank)
        });

        let mut results = results.into_iter().flatten().collect::<Vec<_>>();
        if !results.is_empty() {
            // Keep the seeded tie-break independent of the order in which jobs are supplied.
            if insertion_ctx.environment.random.is_seeded() {
                results.sort_by(|a, b| a.1.job.dimens().get_job_id().cmp(&b.1.job.dimens().get_job_id()));
            }
            results.sort_by(|a, b| b.0.cmp(&a.0));

            let (_, best_success) = results.swap_remove(0);

            InsertionResult::Success(best_success)
        } else {
            self.fallback_evaluator.evaluate_all(insertion_ctx, jobs, routes, leg_selection, result_selector)
        }
    }
}

/// Keep only the cheapest k distinct actors per job. Ties preserve route order.
fn get_regret(
    successes: impl IntoIterator<Item = InsertionSuccess>,
    regret_rank: usize,
) -> Option<(InsertionCost, InsertionSuccess)> {
    debug_assert!(regret_rank > 1);

    let mut best = Vec::<InsertionSuccess>::new();
    for success in successes {
        if best.len() == regret_rank && best[regret_rank - 1].cost <= success.cost {
            continue;
        }
        if let Some(idx) = best.iter().position(|other| other.actor == success.actor) {
            if best[idx].cost <= success.cost {
                continue;
            }
            best.remove(idx);
        }
        let idx = best.partition_point(|other| other.cost <= success.cost);
        best.insert(idx, success);
        best.truncate(regret_rank);
    }

    if best.len() < regret_rank {
        return None;
    }
    let kth = best.pop().unwrap();
    let first = best.swap_remove(0);
    Some((kth.cost - &first.cost, first))
}
