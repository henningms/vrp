#[cfg(test)]
#[path = "../../../../tests/unit/solver/search/recreate/recreate_with_blinks_test.rs"]
mod recreate_with_blinks_test;

use crate::construction::features::{JobSkillsDimension, VehicleSkillsDimension};
use crate::construction::heuristics::*;
use crate::construction::heuristics::{InsertionContext, JobSelector};
use crate::models::Problem;
use crate::models::problem::Job;
use crate::prelude::Cost;
use crate::solver::RefinementContext;
use crate::solver::search::recreate::Recreate;
use rosomaxa::prelude::*;
use rosomaxa::utils::fold_reduce;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A recreate method as described in "Slack Induction by String Removals for
/// Vehicle Routing Problems" (aka SISR) paper by Jan Christiaens, Greet Vanden Berghe.
///
/// Follows the canonical SISR insertion order: jobs are sorted once by the chosen criterion
/// and inserted in that order without reevaluating remaining jobs after each insertion.
pub struct RecreateWithBlinks {
    job_selectors: Vec<Box<dyn JobSelector>>,
    route_selector: Box<dyn RouteSelector>,
    leg_selection: LegSelection,
    result_selector: Box<dyn ResultSelector>,
    evaluator: BlinkInsertionEvaluator,
    weights: Vec<usize>,
}

/// Specifies the one-pass job order used by blink insertion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlinkJobOrder {
    /// Uses a random order.
    Random,
    /// Puts jobs with larger demand first.
    Demand,
    /// Puts jobs farther from the depot first.
    Far,
    /// Puts jobs closer to the depot first.
    Close,
    /// Puts jobs with shorter time windows first.
    TimeWindowLength,
    /// Puts jobs with earlier time-window starts first.
    TimeWindowStart,
    /// Puts jobs with later time-window ends first.
    TimeWindowEnd,
    /// Puts jobs with the fewest skill-compatible route groups first, breaking ties by earliest
    /// time-window start.
    SkillScarcity,
    /// Puts jobs with the fewest route groups which pass route-level hard constraints first,
    /// breaking ties by earliest time-window start. Unlike skill scarcity, this also sees capacity
    /// and actor time compatibility.
    RouteScarcity,
}

impl RecreateWithBlinks {
    /// Creates a new instance of `RecreateWithBlinks`.
    pub fn new(selectors: Vec<(Box<dyn JobSelector>, usize)>, blink_ratio: f64, random: Arc<dyn Random>) -> Self {
        let weights = selectors.iter().map(|(_, weight)| *weight).collect();
        let evaluator = BlinkInsertionEvaluator::new(blink_ratio, random);

        Self {
            job_selectors: selectors.into_iter().map(|(selector, _)| selector).collect(),
            route_selector: Box::<AllRouteSelector>::default(),
            leg_selection: LegSelection::Exhaustive,
            result_selector: Box::<BestResultSelector>::default(),
            evaluator,
            weights,
        }
    }

    /// Creates a new instance with defaults compliant with SISR paper (Section 5.3 + Table 13).
    pub fn new_with_defaults(random: Arc<dyn Random>) -> Self {
        Self::new_weighted(false, random)
    }

    /// Creates the default SISR recreate with bounded downstream-leg sampling on long routes.
    ///
    /// Pickup starting positions still use canonical blink selection. For each selected
    /// pickup position, delivery and later activities use the standard stochastic leg
    /// sampler once a route exceeds its greedy threshold. Short routes stay exhaustive.
    pub fn new_sampled_with_defaults(random: Arc<dyn Random>) -> Self {
        Self::new_weighted(true, random)
    }

    /// Creates a new instance which always uses the specified job order.
    pub fn new_with_job_order(job_order: BlinkJobOrder, random: Arc<dyn Random>) -> Self {
        Self::new_with_job_ordering(job_order, false, random)
    }

    /// Creates a new instance which always uses the specified job order and, optionally, bounded
    /// downstream-leg sampling on long routes (see [`Self::new_sampled_with_defaults`]).
    pub fn new_with_job_ordering(job_order: BlinkJobOrder, sample_legs: bool, random: Arc<dyn Random>) -> Self {
        let selector: Box<dyn JobSelector> = match job_order {
            BlinkJobOrder::Random => Box::<AllJobSelector>::default(),
            BlinkJobOrder::Demand => Box::new(DemandJobSelector),
            BlinkJobOrder::Far => Box::new(RankedJobSelector::new(true)),
            BlinkJobOrder::Close => Box::new(RankedJobSelector::new(false)),
            BlinkJobOrder::TimeWindowLength => {
                Box::new(TimeWindowJobSelector::new(TimeWindowSelectionMode::LengthAscending))
            }
            BlinkJobOrder::TimeWindowStart => {
                Box::new(TimeWindowJobSelector::new(TimeWindowSelectionMode::StartAscending))
            }
            BlinkJobOrder::TimeWindowEnd => {
                Box::new(TimeWindowJobSelector::new(TimeWindowSelectionMode::EndDescending))
            }
            BlinkJobOrder::SkillScarcity => Box::<SkillScarcityJobSelector>::default(),
            BlinkJobOrder::RouteScarcity => Box::<RouteScarcityJobSelector>::default(),
        };

        Self::new(vec![(selector, 1)], 0.01, random.clone()).with_leg_sampling(sample_legs, random)
    }

    /// Enable initial construction shortcuts and retry skipped positions before leaving a job unassigned.
    pub(crate) fn for_initial_solution(mut self) -> Self {
        self.evaluator.initial_solution = true;
        self
    }

    fn new_weighted(sample_legs: bool, random: Arc<dyn Random>) -> Self {
        Self::new(
            vec![
                // 1. Random (Weight: 4)
                (Box::<AllJobSelector>::default(), 4),
                // 2. Demand: Largest First (Weight: 4)
                (Box::new(DemandJobSelector), 4),
                // 3. Far: Largest Distance First (Weight: 2)
                (Box::new(RankedJobSelector::new(true)), 2),
                // 4. Close: Smallest Distance First (Weight: 1)
                (Box::new(RankedJobSelector::new(false)), 1),
                (Box::new(TimeWindowJobSelector::new(TimeWindowSelectionMode::LengthAscending)), 2),
                (Box::new(TimeWindowJobSelector::new(TimeWindowSelectionMode::StartAscending)), 2),
                (Box::new(TimeWindowJobSelector::new(TimeWindowSelectionMode::EndDescending)), 2),
            ],
            0.01,
            random.clone(),
        )
        .with_leg_sampling(sample_legs, random)
    }

    fn with_leg_sampling(mut self, sample_legs: bool, random: Arc<dyn Random>) -> Self {
        if sample_legs {
            self.leg_selection = LegSelection::Stochastic(random);
        }
        self
    }
}

impl Recreate for RecreateWithBlinks {
    fn run(&self, _: &RefinementContext, insertion_ctx: InsertionContext) -> InsertionContext {
        let index = insertion_ctx.environment.random.weighted(self.weights.as_slice());
        let job_selector = self.job_selectors.get(index).unwrap().as_ref();

        self.evaluator.process(
            insertion_ctx,
            job_selector,
            self.route_selector.as_ref(),
            &self.leg_selection,
            self.result_selector.as_ref(),
        )
    }
}

struct BlinkInsertionEvaluator {
    initial_solution: bool,
    blink_ratio: f64,
    random: Arc<dyn Random>,
}

impl BlinkInsertionEvaluator {
    pub fn new(blink_ratio: f64, random: Arc<dyn Random>) -> Self {
        Self { blink_ratio, random, initial_solution: false }
    }
}

impl InsertionEvaluator for BlinkInsertionEvaluator {
    fn evaluate_all(
        &self,
        insertion_ctx: &InsertionContext,
        jobs: &[&Job],
        routes: &[&RouteContext],
        leg_selection: &LegSelection,
        result_selector: &dyn ResultSelector,
    ) -> InsertionResult {
        // Canonical SISR drives one job at a time via the `process` override below.
        let job = match jobs.first() {
            Some(job) => job,
            None => return InsertionResult::make_failure(),
        };

        let eval_ctx = EvaluationContext { goal: &insertion_ctx.problem.goal, job, leg_selection, result_selector };
        let first_multi_suffix_covers_later =
            matches!(*job, Job::Multi(_)) && matches!(leg_selection, LegSelection::Exhaustive);

        let fixed_multi = self.initial_solution && matches!(job, Job::Multi(multi) if multi.has_fixed_order());
        let skipped = AtomicBool::new(false);
        let result = fold_reduce(
            routes,
            InsertionResult::make_failure,
            |best_in_thread, route_ctx| {
                let mut best_in_route = best_in_thread;
                let tour = &route_ctx.route().tour;
                let move_ctx = MoveContext::route(&insertion_ctx.solution, route_ctx, job);

                // Route-level constraints and estimates do not depend on insertion position.
                // Evaluating them inside the leg loop repeats skill, actor-time, capacity,
                // and route-objective work for every possible pickup position.
                if let Some(violation) = eval_ctx.goal.evaluate(&move_ctx) {
                    return result_selector.select_insertion(
                        insertion_ctx,
                        best_in_route,
                        InsertionResult::make_failure_with_code(violation.code, true, Some((*job).clone())),
                    );
                }
                let route_costs = eval_ctx.goal.estimate(&move_ctx);

                let leg_count = tour.legs().count();
                let mut covered = false;
                for leg_index in 0..leg_count {
                    // The Blink: "Each position is evaluated with a probability of 1 - gamma"
                    if self.random.is_hit(self.blink_ratio) {
                        if self.initial_solution {
                            skipped.store(true, Ordering::Relaxed);
                        }
                        continue;
                    }

                    // Still draw each blink so later jobs see the same random stream.
                    if covered {
                        continue;
                    }
                    let best_known_cost = match best_in_route.as_success() {
                        Some(success) if result_selector.select_cost(&success.cost, &route_costs).is_left() => continue,
                        Some(success) => Some(success.cost.clone()),
                        None => None,
                    };
                    let result = eval_job_constraint_in_route(
                        &eval_ctx,
                        &insertion_ctx.solution,
                        route_ctx,
                        InsertionPosition::Concrete(leg_index),
                        route_costs.clone(),
                        best_known_cost,
                    );
                    // A stopped failure proves that later starting positions cannot work,
                    // matching the standard insertion evaluator's ControlFlow::Break semantics.
                    let is_stopped = matches!(&result, InsertionResult::Failure(failure) if failure.stopped);

                    best_in_route = result_selector.select_insertion(insertion_ctx, best_in_route, result);
                    // `eval_multi` treats a concrete index as the start of an exhaustive
                    // suffix search. Its first non-blinked suffix therefore contains every
                    // candidate that any later suffix could return.
                    if is_stopped || first_multi_suffix_covers_later {
                        break;
                    }
                    // Sampled legs also become exhaustive near the end of the tour.
                    // Preserve failure handling and never skip a fresh permutation.
                    covered = fixed_multi
                        && best_in_route.as_success().is_some()
                        && leg_selection.covers_multi_suffix(leg_count - leg_index);
                }

                best_in_route
            },
            InsertionResult::choose_best_result,
        );

        match result {
            InsertionResult::Success(_) => result,
            InsertionResult::Failure(mut failure) => {
                // A blink may have skipped the only feasible pickup. Use the same routes
                // and hard constraints, without another random skip or delivery sample.
                if self.initial_solution && skipped.into_inner() {
                    let retry = EvaluationContext { leg_selection: &LegSelection::Exhaustive, ..eval_ctx };
                    let result = routes
                        .iter()
                        .take_while(|_| !insertion_ctx.environment.quota.as_ref().is_some_and(|q| q.is_reached()))
                        .fold(InsertionResult::make_failure(), |best, route| {
                            eval_job_insertion_in_route(insertion_ctx, &retry, route, InsertionPosition::Any, best)
                        });
                    if result.as_success().is_some() {
                        return result;
                    }
                }
                // If we failed to insert, blame the specific job we were trying to insert —
                // otherwise the failure handler treats it as systemic (no routes) and may
                // drain all remaining jobs.
                if failure.job.is_none() {
                    failure.job = Some((*job).clone());
                }
                InsertionResult::Failure(failure)
            }
        }
    }

    /// Canonical SISR insertion order: sort `required` once via the chosen `JobSelector`,
    /// then insert jobs strictly in that order without re-sorting or reselecting.
    fn process(
        &self,
        mut insertion_ctx: InsertionContext,
        job_selector: &dyn JobSelector,
        route_selector: &dyn RouteSelector,
        leg_selection: &LegSelection,
        result_selector: &dyn ResultSelector,
    ) -> InsertionContext {
        prepare_insertion_ctx(&mut insertion_ctx);

        // Sort once.
        job_selector.prepare(&mut insertion_ctx);
        route_selector.prepare(&mut insertion_ctx);

        while !insertion_ctx.solution.required.is_empty()
            && !insertion_ctx.environment.quota.as_ref().is_some_and(|q| q.is_reached())
        {
            // Drain in sorted order: take the next job rather than reselecting from the full set.
            let job = insertion_ctx.solution.required[0].clone();
            let result = {
                let jobs = [&job];
                let routes = route_selector.select(&insertion_ctx, &jobs).collect::<Vec<_>>();
                self.evaluate_all(&insertion_ctx, &jobs, &routes, leg_selection, result_selector)
            };

            match result {
                InsertionResult::Success(success) => apply_insertion_success(&mut insertion_ctx, success),
                InsertionResult::Failure(failure) => {
                    // Single-job failure semantics: record this job as unassigned and move on.
                    // `evaluate_all` above guarantees `failure.job` is set to our target.
                    let failed_job = failure.job.unwrap_or_else(|| job.clone());
                    insertion_ctx
                        .solution
                        .unassigned
                        .insert(failed_job.clone(), UnassignmentInfo::Simple(failure.constraint));
                    insertion_ctx.solution.required.retain(|j| *j != failed_job);
                }
            }
        }

        finalize_insertion_ctx(&mut insertion_ctx);

        insertion_ctx
    }
}

struct RankedJobSelector {
    asc_order: bool,
}

impl RankedJobSelector {
    pub fn new(asc_order: bool) -> Self {
        Self { asc_order }
    }

    pub fn rank_job(problem: &Arc<Problem>, job: &Job) -> Cost {
        problem
            .fleet
            .profiles
            .iter()
            .map(|profile| problem.jobs.rank(profile, job).unwrap_or(Cost::MAX))
            .min_by(|a, b| a.total_cmp(b))
            .unwrap_or_default()
    }
}

impl JobSelector for RankedJobSelector {
    fn prepare(&self, insertion_ctx: &mut InsertionContext) {
        let problem = &insertion_ctx.problem;

        insertion_ctx
            .solution
            .required
            .sort_by(|a, b| Self::rank_job(problem, a).total_cmp(&Self::rank_job(problem, b)));

        if self.asc_order {
            insertion_ctx.solution.required.reverse();
        }
    }
}

struct DemandJobSelector;

impl JobSelector for DemandJobSelector {
    fn prepare(&self, insertion_ctx: &mut InsertionContext) {
        sort_jobs_by_demand(&mut insertion_ctx.solution.required);
    }
}

fn sort_jobs_by_demand(jobs: &mut [Job]) {
    jobs.sort_by_key(|job| Reverse(get_job_demand(job)));
}

fn get_job_demand(job: &Job) -> i32 {
    use crate::construction::features::JobDemandDimension;
    use crate::models::common::{MultiDimLoad, SingleDimLoad};

    let dimens = job.dimens();
    if let Some(demand) = dimens.get_job_demand::<SingleDimLoad>() {
        demand.pickup.0.value + demand.pickup.1.value + demand.delivery.0.value + demand.delivery.1.value
    } else if let Some(demand) = dimens.get_job_demand::<MultiDimLoad>() {
        let sum_load = |load: &MultiDimLoad| load.load[..load.size].iter().sum::<i32>();
        sum_load(&demand.pickup.0)
            + sum_load(&demand.pickup.1)
            + sum_load(&demand.delivery.0)
            + sum_load(&demand.delivery.1)
    } else {
        0
    }
}

/// Specifies the sorting criterion for Time Windows (Table 13 of SISR paper).
pub enum TimeWindowSelectionMode {
    /// Sort by time window duration (End - Start).
    /// Paper: "Increasing time window length"
    LengthAscending,

    /// Sort by start time.
    /// Paper: "Increasing time window start"
    StartAscending,

    /// Sort by end time.
    /// Paper: "Decreasing time window end"
    EndDescending,
}

pub struct TimeWindowJobSelector {
    mode: TimeWindowSelectionMode,
}

impl TimeWindowJobSelector {
    pub fn new(mode: TimeWindowSelectionMode) -> Self {
        Self { mode }
    }

    /// Helper to extract the relevant time window metric from a job.
    /// Returns (min_start, max_end, min_length).
    /// Handles multiple time windows by finding the extreme boundaries.
    fn get_tw_metric(job: &Job) -> (f64, f64, f64) {
        job.places()
            .flat_map(|place| place.times.iter())
            // NOTE: ignore non-time window spans. This is the most easy way to handle
            // when multiple span types mixed.
            .filter_map(|time| time.as_time_window())
            .fold(None, |acc: Option<(f64, f64, f64)>, tw| {
                let length = tw.end - tw.start;
                Some(match acc {
                    None => (tw.start, tw.end, length),
                    Some((min_start, max_end, min_length)) => {
                        (min_start.min(tw.start), max_end.max(tw.end), min_length.min(length))
                    }
                })
            })
            .unwrap_or((0.0, f64::MAX, f64::MAX))
    }
}

impl JobSelector for TimeWindowJobSelector {
    fn prepare(&self, insertion_ctx: &mut InsertionContext) {
        insertion_ctx.solution.required.sort_by(|a, b| {
            let (start_a, end_a, len_a) = Self::get_tw_metric(a);
            let (start_b, end_b, len_b) = Self::get_tw_metric(b);

            match self.mode {
                // Increasing Length: Shortest windows first (hardest to fit)
                TimeWindowSelectionMode::LengthAscending => len_a.total_cmp(&len_b),

                // Increasing Start: Earliest start first (chronological)
                TimeWindowSelectionMode::StartAscending => start_a.total_cmp(&start_b),

                // Decreasing End: Latest end first (reverse chronological/urgency)
                TimeWindowSelectionMode::EndDescending => end_b.total_cmp(&end_a),
            }
        });
    }
}

/// Orders jobs by the number of route groups whose vehicle skills satisfy the
/// job's skill requirements. This is a one-time prioritization hint only: all
/// normal hard constraints still decide whether each insertion is feasible.
/// Earliest time-window start breaks ties to keep scarce scheduled work chronological.
#[derive(Default)]
struct SkillScarcityJobSelector {}

impl JobSelector for SkillScarcityJobSelector {
    fn prepare(&self, insertion_ctx: &mut InsertionContext) {
        let metrics = {
            let solution = &insertion_ctx.solution;
            let routes = solution.routes.iter().chain(solution.registry.next_route()).collect::<Vec<_>>();
            let mut compatible_counts = HashMap::<JobSkillKey, usize>::new();

            solution
                .required
                .iter()
                .map(|job| {
                    let compatible_routes = *compatible_counts.entry(JobSkillKey::new(job)).or_insert_with(|| {
                        routes.iter().filter(|route_ctx| is_skill_compatible(job, route_ctx)).count()
                    });
                    let (start, _, length) = TimeWindowJobSelector::get_tw_metric(job);
                    (job.clone(), (compatible_routes, start, length))
                })
                .collect::<HashMap<_, _>>()
        };

        insertion_ctx.solution.required.sort_by(|a, b| {
            let (routes_a, start_a, length_a) = metrics[a];
            let (routes_b, start_b, length_b) = metrics[b];

            routes_a
                .cmp(&routes_b)
                .then_with(|| start_a.total_cmp(&start_b))
                .then_with(|| length_a.total_cmp(&length_b))
        });
    }
}

/// Orders jobs by the number of route groups which pass the goal's route-level
/// hard constraints. This is deliberately evaluated once before SISR starts:
/// it captures scarce capacity/skills/actor availability without turning the
/// constructor back into a repeated all-jobs candidate scan.
#[derive(Default)]
struct RouteScarcityJobSelector {}

impl JobSelector for RouteScarcityJobSelector {
    fn prepare(&self, insertion_ctx: &mut InsertionContext) {
        let metrics = {
            let solution = &insertion_ctx.solution;
            let routes = solution.routes.iter().chain(solution.registry.next_route()).collect::<Vec<_>>();

            solution
                .required
                .iter()
                .map(|job| {
                    let compatible_routes = routes
                        .iter()
                        .filter(|route_ctx| {
                            insertion_ctx.problem.goal.evaluate(&MoveContext::route(solution, route_ctx, job)).is_none()
                        })
                        .count();
                    let (start, _, length) = TimeWindowJobSelector::get_tw_metric(job);
                    (job.clone(), (compatible_routes, start, length))
                })
                .collect::<HashMap<_, _>>()
        };

        insertion_ctx.solution.required.sort_by(|a, b| {
            let (routes_a, start_a, length_a) = metrics[a];
            let (routes_b, start_b, length_b) = metrics[b];

            routes_a
                .cmp(&routes_b)
                .then_with(|| start_a.total_cmp(&start_b))
                .then_with(|| length_a.total_cmp(&length_b))
        });
    }
}

/// Jobs with equal skill requirements share one compatible route count.
#[derive(Eq, Hash, PartialEq)]
struct JobSkillKey {
    all_of: Vec<String>,
    one_of: Vec<Vec<String>>,
    none_of: Vec<String>,
}

impl JobSkillKey {
    fn new(job: &Job) -> Self {
        let sorted = |skills: Option<&std::collections::HashSet<String>>| {
            let mut skills = skills.into_iter().flatten().cloned().collect::<Vec<_>>();
            skills.sort_unstable();
            skills
        };
        let job_skills = job.dimens().get_job_skills();
        let mut one_of = job_skills
            .and_then(|skills| skills.one_of.as_ref())
            .into_iter()
            .flatten()
            .map(|group| sorted(Some(group)))
            .collect::<Vec<_>>();
        one_of.sort_unstable();

        Self {
            all_of: sorted(job_skills.and_then(|skills| skills.all_of.as_ref())),
            one_of,
            none_of: sorted(job_skills.and_then(|skills| skills.none_of.as_ref())),
        }
    }
}

fn is_skill_compatible(job: &Job, route_ctx: &RouteContext) -> bool {
    let vehicle_skills = route_ctx.route().actor.vehicle.dimens.get_vehicle_skills();

    job.dimens().get_job_skills().is_none_or(|skills| skills.is_satisfied_by(vehicle_skills))
}
