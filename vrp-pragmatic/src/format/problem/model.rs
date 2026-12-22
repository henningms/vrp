#[cfg(test)]
#[path = "../../../tests/unit/format/problem/model_test.rs"]
mod model_test;

extern crate serde_json;

use super::ferry::FerryCrossing;
use crate::format::{FormatError, Location, MultiFormatError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufReader, BufWriter, Error, Read, Write};
use vrp_core::prelude::Float;
// region Plan

/// Relation type.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RelationType {
    /// Relation type which locks jobs to specific vehicle in any order.
    Any,
    /// Relation type which locks jobs in specific order allowing insertion of other jobs in between.
    Sequence,
    /// Relation type which locks jobs in strict order, no insertions in between are allowed.
    Strict,
}

/// Relation is the way to lock specific jobs to specific vehicles.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    /// Relation type.
    #[serde(rename(deserialize = "type", serialize = "type"))]
    pub type_field: RelationType,
    /// List of job ids.
    pub jobs: Vec<String>,
    /// Vehicle id.
    pub vehicle_id: String,
    /// Vehicle shift index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift_index: Option<usize>,
}

/// A job skills limitation for a vehicle.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JobSkills {
    /// Vehicle should have all of these skills defined.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub all_of: Option<Vec<String>>,
    /// Vehicle should have at least one skill of every group. A flat list of skills is read as one group.
    #[serde(default, deserialize_with = "deserialize_one_of", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<JobSkillGroups>"))]
    pub one_of: Option<Vec<Vec<String>>>,
    /// Vehicle should have none of these skills defined.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none_of: Option<Vec<String>>,
}

/// Skills a job prefers its vehicle to have: a soft counterpart of [`JobSkills`]. Every unmet group of an
/// assigned job counts one unit in the `minimize-unmet-preferred-skills` objective.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JobPreferredSkills {
    /// Vehicle should have at least one skill of every group. A flat list of skills is read as one group.
    #[serde(default, deserialize_with = "deserialize_one_of", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<JobSkillGroups>"))]
    pub one_of: Option<Vec<Vec<String>>>,
}

/// Job skills `oneOf`: a list of skill groups, or a flat list of skills read as one group.
#[derive(Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged, expecting = "a list of skill groups or a list of skills")]
enum JobSkillGroups {
    // tried first, so that `[]` is no groups rather than one empty group (rejected by E9103)
    Groups(Vec<Vec<String>>),
    Skills(Vec<String>),
}

fn deserialize_one_of<'de, D>(deserializer: D) -> Result<Option<Vec<Vec<String>>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<JobSkillGroups>::deserialize(deserializer)?.map(|one_of| match one_of {
        JobSkillGroups::Groups(groups) => groups,
        JobSkillGroups::Skills(skills) => vec![skills],
    }))
}

/// Specifies a place for sub job.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobPlace {
    /// A job place location.
    pub location: Location,
    /// A job place duration (service time).
    pub duration: Float,
    /// A list of job place time windows with time specified in RFC3339 format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<Vec<Vec<String>>>,
    /// A tag which will be propagated back within corresponding activity in solution.
    /// You can use it to identify used place in solution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The requested/preferred service-start time in RFC3339 format.
    /// When used with MatchRequestedTime objective, the solver will try to minimize
    /// deviation from this time rather than only serving within the time window.
    #[serde(skip_serializing_if = "Option::is_none", rename = "requestedTime")]
    pub requested_time: Option<String>,
    /// Which side of the road the vehicle should arrive with this place on. Read by whoever builds
    /// the routing matrix, which marks the cells into this location that arrive on the opposite
    /// side in `oppositeSideArrivals`; the solver does not read it.
    #[serde(skip_serializing_if = "Option::is_none", rename = "curbSide")]
    pub curb_side: Option<CurbSide>,
    /// Time to stop at the place's location (pull in, park, open doors), in seconds. Charged once per arrival at the
    /// location from another location, on top of `duration`; places at one location share the largest.
    #[serde(skip_serializing_if = "Option::is_none", rename = "stopDuration")]
    pub stop_duration: Option<Float>,
}

/// Which side of the road a vehicle should arrive with a place on.
#[derive(Clone, Copy, Deserialize, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum CurbSide {
    /// Prefer arriving with the place on the vehicle's curb side, the side of the road it drives on,
    /// so a rider does not cross the road.
    Prefer,
}

/// Specifies a job task.
#[derive(Clone, Deserialize, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobTask {
    /// A list of possible places where given task can be performed.
    #[serde(default)]
    pub places: Vec<JobPlace>,
    /// Job place demand as positional array (mutually exclusive with namedDemand).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub demand: Option<Vec<i32>>,
    /// Job place demand using named dimensions (mutually exclusive with demand).
    /// Requires capacityDimensions to be defined on the fleet.
    /// Example: {"wheelchair": 1, "seated": 0}
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "namedDemand")]
    pub named_demand: Option<HashMap<String, i32>>,
    /// An order, bigger value - later assignment in the route.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub order: Option<i32>,
    /// When true, this pickup or delivery is left out of the job's `maxRideDuration`: the ride is
    /// measured between the job's other pickups and deliveries. Use it for the own stops of a second
    /// person travelling with the rider the limit belongs to.
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "outsideRideLimit")]
    pub outside_ride_limit: Option<bool>,
}

/// Limits on the stops a vehicle makes while a job is on board. At least one limit has to be set.
/// The stops where the job itself is picked up and delivered are not counted.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RideStopLimits {
    /// Max number of stops where other jobs are picked up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pickups: Option<usize>,

    /// Max number of stops where other jobs are delivered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deliveries: Option<usize>,

    /// Max number of stops where other jobs are picked up or delivered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stops: Option<usize>,
}

/// Labels a job carries with the labels it must not share a run or a tour with. Two jobs conflict when
/// either one lists a label the other carries.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JobSharing {
    /// Labels the job carries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,

    /// Labels of jobs with several tasks which must not be on board together with this job.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<JobSharingRule>,

    /// Labels of jobs which must not be served in the same tour as this job.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tour: Option<JobSharingRule>,
}

/// Labels a job must not share a run or a tour with.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JobSharingRule {
    /// The job shares a run or a tour with no job carrying any of these labels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none_of: Option<Vec<String>>,
}

/// A customer job model. Actual tasks of the job specified by list of pickups and deliveries
/// which follows these rules:
/// * all of them should be completed or none of them.
/// * all pickups must be completed before any of deliveries.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Job {
    /// A job id.
    pub id: String,

    /// A list of pickup tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pickups: Option<Vec<JobTask>>,

    /// A list of delivery tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deliveries: Option<Vec<JobTask>>,

    /// A list of replacement tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacements: Option<Vec<JobTask>>,

    /// A list of service tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub services: Option<Vec<JobTask>>,

    /// A job skills limitations for serving a job.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<JobSkills>,

    /// Skills the job prefers its vehicle to have. Unlike skills, an unmet preference does not prevent an
    /// assignment: it is minimized by the `minimize-unmet-preferred-skills` objective.
    #[serde(skip_serializing_if = "Option::is_none", rename = "preferredSkills")]
    pub preferred_skills: Option<JobPreferredSkills>,

    /// Job value, bigger value - more chances for assignment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Float>,

    /// Job group: jobs of the same group are assigned to the same tour or unassigned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,

    /// A compatibility group: jobs with different compatibility cannot be assigned to the same tour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<String>,

    /// When true, ensures this pickup-delivery job rides alone in vehicle:
    /// no other pickup-delivery job can be onboard between its pickup and delivery.
    #[serde(skip_serializing_if = "Option::is_none", rename = "soloRiding")]
    pub solo_riding: Option<bool>,

    /// Limits the stops the vehicle makes while this pickup-delivery job is on board, e.g. a passenger
    /// who must board last or a direct ride with no stops on the way.
    #[serde(skip_serializing_if = "Option::is_none", rename = "rideStopLimits")]
    pub ride_stop_limits: Option<RideStopLimits>,

    /// Labels the job carries and the labels it must not share a run (pickup-delivery jobs on board
    /// together) or a tour with, e.g. riders of different passenger services which must not travel together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sharing: Option<JobSharing>,

    /// LIFO (Last-In-First-Out) tag/category.
    /// Specifies which LIFO stack this job belongs to (e.g., "wheelchair", "stroller").
    /// Different tags maintain separate stacks, so wheelchairs and strollers don't interfere.
    /// The job ID is automatically used to link pickups to their deliveries within the stack.
    #[serde(skip_serializing_if = "Option::is_none", rename = "lifoTag")]
    pub lifo_tag: Option<String>,

    /// When true, enforces that pickups and deliveries must occur in the exact order specified.
    /// Without this, the solver may reorder pickups among themselves and deliveries among themselves.
    /// Useful for companion trips where the sequence pickup1 → pickup2 → delivery1 → delivery2 must be exact.
    #[serde(skip_serializing_if = "Option::is_none", rename = "fixedOrder")]
    pub fixed_order: Option<bool>,

    /// Maximum ride duration in seconds for pickup/delivery jobs.
    /// This limits the time between when a pickup is completed (departure from pickup)
    /// and when the corresponding delivery begins (arrival at delivery).
    /// Only applies to jobs with both pickups and deliveries.
    #[serde(skip_serializing_if = "Option::is_none", rename = "maxRideDuration")]
    pub max_ride_duration: Option<Float>,

    /// A site key, e.g. the school a rider travels to or from. Used by the `minimize-site-mixing`
    /// objective, which penalizes riders of different sites being on board at the same time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,

    /// The number of passengers the job carries, e.g. a rider with companions, charged by a vehicle's
    /// `perPassenger` cost. A positive number, default is 1. It does not change the job's demand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passengers: Option<i32>,
}

// region Clustering

/// Specifies clustering algorithm.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type")]
pub enum Clustering {
    /// Vicinity clustering.
    #[serde(rename(deserialize = "vicinity", serialize = "vicinity"))]
    #[cfg_attr(feature = "schema", schemars(title = "ClusteringVicinity"))]
    Vicinity {
        /// Specifies a vehicle profile used to calculate commute duration and distance between
        /// activities in the single stop.
        profile: VehicleProfile,
        /// Specifies threshold information.
        threshold: VicinityThresholdPolicy,
        /// Specifies visiting policy.
        visiting: VicinityVisitPolicy,
        /// Specifies service time policy.
        serving: VicinityServingPolicy,
        /// Specifies filtering policy.
        filtering: Option<VicinityFilteringPolicy>,
    },
}

/// Defines a various thresholds to control cluster size.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VicinityThresholdPolicy {
    /// Moving duration limit.
    pub duration: Float,
    /// Moving distance limit.
    pub distance: Float,
    /// Minimum shared time for jobs (non-inclusive).
    pub min_shared_time: Option<Float>,
    /// The smallest time window of the cluster after service time shrinking.
    pub smallest_time_window: Option<Float>,
    /// The maximum amount of jobs per cluster.
    pub max_jobs_per_cluster: Option<usize>,
}

/// Specifies cluster visiting policy.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum VicinityVisitPolicy {
    /// It is required to return to the first job's location (cluster center) before visiting a next job.
    Return,
    /// Clustered jobs are visited one by one from the cluster center finishing in the end at the
    /// first job's location.
    Continue,
}

/// Specifies service time policy.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type")]
pub enum VicinityServingPolicy {
    /// Keep original service time.
    #[serde(rename(deserialize = "original", serialize = "original"))]
    Original {
        /// Parking time.
        parking: Float,
    },
    /// Correct service time by some multiplier.
    #[serde(rename(deserialize = "multiplier", serialize = "multiplier"))]
    Multiplier {
        /// Multiplier value applied to original job's duration.
        value: Float,
        /// Parking time.
        parking: Float,
    },
    /// Use fixed value for all clustered jobs.
    #[serde(rename(deserialize = "fixed", serialize = "fixed"))]
    Fixed {
        /// Fixed value used for all jobs in the cluster.
        value: Float,
        /// Parking time.
        parking: Float,
    },
}

/// Specifies filtering policy for vicinity clustering.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VicinityFilteringPolicy {
    /// Ids of the jobs which cannot be used within clustering.
    pub exclude_job_ids: Vec<String>,
}

// endregion

/// A plan specifies work which has to be done.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Plan {
    /// List of jobs.
    pub jobs: Vec<Job>,

    /// List of relations between jobs and vehicles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relations: Option<Vec<Relation>>,

    /// Specifies clustering parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clustering: Option<Clustering>,
}

// endregion

// region Fleet

/// Specifies vehicle costs.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VehicleCosts {
    /// Fixed is cost of vehicle usage per tour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<Float>,

    /// Cost per distance unit.
    pub distance: Float,

    /// Cost per time unit.
    pub time: Float,

    /// Cost per run: a stretch of a tour while at least one pickup-delivery job is on board.
    #[serde(rename = "perRun", skip_serializing_if = "Option::is_none")]
    pub per_run: Option<Float>,

    /// Cost per passenger of every job the vehicle's tour serves: each job is charged once, for its `passengers`.
    #[serde(rename = "perPassenger", skip_serializing_if = "Option::is_none")]
    pub per_passenger: Option<Float>,

    /// Duration of a tour, in seconds, for which the time cost is not charged: `time` applies only to the part of
    /// the tour duration above it.
    #[serde(rename = "freeDuration", skip_serializing_if = "Option::is_none")]
    pub free_duration: Option<Float>,
}

/// Specifies vehicle shift start.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ShiftStart {
    /// Earliest possible departure date time in RFC3339 format.
    pub earliest: String,

    /// Latest possible departure date time in RFC3339 format. If omitted, departure time
    /// theoretically can be shifted till arrival. Set this value, if you want to limit
    /// departure time optimization.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,

    /// Shift start location.
    pub location: Location,
}

/// Specifies vehicle shift end.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ShiftEnd {
    /// Earliest possible arrival date time in RFC3339 format.
    /// At the moment, not supported, reserved for future.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earliest: Option<String>,

    /// Latest possible arrival date time in RFC3339 format.
    pub latest: String,

    /// Shift end location.
    pub location: Location,
}

/// Specifies vehicle shift.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VehicleShift {
    /// Vehicle shift start.
    pub start: ShiftStart,

    /// Vehicle shift end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<ShiftEnd>,

    /// Ordered list of required stops which must be visited (in order).
    #[serde(skip_serializing_if = "Option::is_none", rename = "requiredStops")]
    pub required_stops: Option<Vec<JobPlace>>,

    /// Ordered list of preferred via stops (soft constraint).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<Vec<JobPlace>>,

    /// Vehicle breaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breaks: Option<Vec<VehicleBreak>>,

    /// Vehicle reloads which allows vehicle to visit place where goods can be loaded or
    /// unloaded during single tour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reloads: Option<Vec<VehicleReload>>,

    /// Vehicle recharge stations information.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recharges: Option<VehicleRecharges>,
}

/// Specifies a place where vehicle can load or unload cargo.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VehicleReload {
    /// A place location.
    pub location: Location,

    /// A total loading/reloading duration (service time).
    pub duration: Float,

    /// A list of time windows with time specified in RFC3339 format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<Vec<Vec<String>>>,

    /// A tag which will be propagated back within corresponding activity in solution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,

    /// A shared reload resource id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<String>,
}

/// Specifies vehicle recharge stations data.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VehicleRecharges {
    /// Maximum traveled distance before recharge station has to be visited.
    pub max_distance: Float,

    /// Specifies list of recharge station. Each can be visited only once.
    pub stations: Vec<VehicleRechargeStation>,
}

/// Specifies type alias for vehicle recharge station.
pub type VehicleRechargeStation = JobPlace;

/// Vehicle limits.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VehicleLimits {
    /// Max traveling distance per shift/tour.
    /// No distance restrictions when omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_distance: Option<Float>,

    /// Max duration per tour.
    /// No time restrictions when omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(alias = "shiftTime")]
    pub max_duration: Option<Float>,

    /// Max amount job activities.
    /// No job activities restrictions when omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tour_size: Option<usize>,
}

/// Vehicle optional break time variant.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum VehicleOptionalBreakTime {
    /// Break time is defined by a time window with time specified in RFC3339 format.
    TimeWindow(Vec<String>),
    /// Break time is defined by a time offset range.
    TimeOffset(Vec<Float>),
}

/// Vehicle required break time variant.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum VehicleRequiredBreakTime {
    /// Break time is defined by exact time in RFC3339 format.
    /// Break should be taken not earlier and not later than time range specified.
    #[cfg_attr(feature = "schema", schemars(title = "VehicleRequiredBreakTimeExact"))]
    ExactTime {
        /// Start of the range.
        earliest: String,
        /// End of the range.
        latest: String,
    },
    /// Break time is defined by amount of seconds since driving time.
    /// Break should be taken not earlier and not later than time range specified.
    #[cfg_attr(feature = "schema", schemars(title = "VehicleRequiredBreakTimeOffset"))]
    OffsetTime {
        /// Start of the range.
        earliest: Float,
        /// End of the range.
        latest: Float,
    },
}

/// Vehicle break place.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VehicleOptionalBreakPlace {
    /// Break duration.
    pub duration: Float,
    /// Break location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// A tag which will be propagated back within corresponding activity in solution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// Vehicle break policy.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum VehicleOptionalBreakPolicy {
    /// Allows to skip break if actual tour schedule doesn't intersect with vehicle time window.
    SkipIfNoIntersection,
    /// Allows to skip break if vehicle arrives before break's time window end.
    SkipIfArrivalBeforeEnd,
}

/// Specifies a vehicle break.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum VehicleBreak {
    /// An optional break which is more flexible, but might be not assigned.
    #[cfg_attr(feature = "schema", schemars(title = "VehicleBreakOptional"))]
    Optional {
        /// Break time.
        time: VehicleOptionalBreakTime,
        /// Vehicle break places.
        places: Vec<VehicleOptionalBreakPlace>,
        /// Specifies vehicle break policy.
        policy: Option<VehicleOptionalBreakPolicy>,
    },
    /// A break which has to be assigned. It is less flexible than optional break, but has strong
    /// assignment guarantee.
    #[cfg_attr(feature = "schema", schemars(title = "VehicleBreakRequired"))]
    Required {
        /// Break time.
        time: VehicleRequiredBreakTime,
        /// Break duration.
        duration: Float,
    },
}

/// Represents a single capacity configuration for vehicles with configurable capacity.
/// Used for scenarios like wheelchair-accessible vehicles where capacity dimensions are dependent.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CapacityConfiguration {
    /// Optional name for this configuration (e.g., "all-seated", "one-wheelchair").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Capacity values for each dimension in this configuration.
    pub capacities: Vec<i32>,
}

/// Specifies a vehicle type.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VehicleType {
    /// Vehicle type id.
    pub type_id: String,

    /// Concrete vehicle ids.
    pub vehicle_ids: Vec<String>,

    /// Vehicle profile.
    pub profile: VehicleProfile,

    /// Vehicle costs.
    pub costs: VehicleCosts,

    /// Vehicle shifts.
    pub shifts: Vec<VehicleShift>,

    /// Vehicle capacity (mutually exclusive with capacityConfigurations).
    /// Use this for independent capacity dimensions (e.g., weight + volume).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub capacity: Option<Vec<i32>>,

    /// Multiple capacity configurations (mutually exclusive with capacity).
    /// Use this for dependent capacity dimensions where loading one thing reduces
    /// capacity in another dimension (e.g., wheelchair spaces reduce seated capacity).
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "capacityConfigurations")]
    pub capacity_configurations: Option<Vec<CapacityConfiguration>>,

    /// Vehicle skills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,

    /// Vehicle limits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<VehicleLimits>,

    /// LIFO (Last-In-First-Out) tags that this vehicle enforces.
    /// Jobs with matching lifoTag must follow stack-like ordering on this vehicle.
    /// Different tags maintain separate stacks (e.g., ["wheelchair"] only enforces LIFO for wheelchair jobs).
    /// Useful for vehicles with limited maneuvering space (e.g., wheelchair minibuses, narrow cargo holds).
    #[serde(skip_serializing_if = "Option::is_none", rename = "lifoTags")]
    pub lifo_tags: Option<Vec<String>>,

    /// How the vehicle applies the jobs' sharing rules.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sharing: Option<VehicleSharing>,
}

/// Specifies how a vehicle applies the jobs' sharing rules.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VehicleSharing {
    /// Where the jobs' tour sharing rule holds on this vehicle. Default is `tour`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tour_rule_scope: Option<VehicleSharingScope>,
}

/// Where the jobs' tour sharing rule holds on a vehicle.
#[derive(Clone, Copy, Deserialize, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum VehicleSharingScope {
    /// Jobs with conflicting tour labels do not share a tour.
    #[default]
    Tour,
    /// Jobs with several tasks and conflicting tour labels do not share a run, but may share a tour, e.g. when the
    /// vehicle stands for capacity hired run by run.
    Run,
}

/// Specifies a vehicle profile.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VehicleProfile {
    /// Routing matrix profile name.
    pub matrix: String,

    /// Traveling duration scale factor.
    /// Default value is 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<Float>,
}

/// Specifies routing matrix profile.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MatrixProfile {
    /// Profile name.
    pub name: String,

    /// Approximation speed (meters per second). Used only when routing matrix is not specified.
    /// Default value is 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<Float>,
}

/// Specifies vehicle resource type.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type")]
pub enum VehicleResource {
    /// A shared reload resource.
    #[serde(rename(deserialize = "reload", serialize = "reload"))]
    #[cfg_attr(feature = "schema", schemars(title = "VehicleResourceReload"))]
    Reload {
        /// Resource id.
        id: String,
        /// A total resource capacity.
        capacity: Vec<i32>,
    },
}

/// Specifies fleet.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Fleet {
    /// Vehicle types.
    pub vehicles: Vec<VehicleType>,

    /// Routing profiles.
    pub profiles: Vec<MatrixProfile>,

    /// Specifies vehicle resources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<Vec<VehicleResource>>,

    /// Named capacity dimensions for self-documenting JSON.
    /// When specified, jobs can use namedDemand with dimension names as keys.
    /// Example: ["seated", "wheelchair", "stroller"]
    #[serde(skip_serializing_if = "Option::is_none", rename = "capacityDimensions")]
    pub capacity_dimensions: Option<Vec<String>>,
}

// endregion

// region Objective

/// Specifies objective function types.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Objective {
    /// An objective to minimize total cost as a linear combination of total time and distance.
    MinimizeCost,

    /// An objective to minimize total distance.
    MinimizeDistance,

    /// An objective to minimize total duration.
    MinimizeDuration,

    /// An objective to minimize total tour amount.
    MinimizeTours,

    /// An objective to minimize mixing of job sites within a run (a stretch of a tour with riders on
    /// board): every distinct site beyond the first one in a run counts as one unit.
    MinimizeSiteMixing,

    /// An objective to minimize site visits: distinct job sites summed over runs, so every run serving
    /// a site counts as one unit. Pushes riders of the same site into the same run.
    MinimizeSiteVisits,

    /// An objective to minimize unmet job preferred skills: every `preferredSkills.oneOf` group of an assigned
    /// job which its vehicle does not meet counts as one unit.
    MinimizeUnmetPreferredSkills,

    /// An objective to minimize opposite-side arrivals: every leg along a matrix cell marked in
    /// `oppositeSideArrivals` counts as one unit.
    MinimizeOppositeSideArrivals,

    /// An objective to maximize total tour amount.
    MaximizeTours,

    /// An objective to maximize value of served jobs.
    MaximizeValue {
        /// Specifies a weight of skipped breaks.
        #[serde(skip_serializing_if = "Option::is_none")]
        breaks: Option<Float>,
    },

    /// An objective to minimize number of unassigned jobs.
    MinimizeUnassigned {
        /// A skipped break weight to increase/decrease break is importance.
        /// Default is 1.
        #[serde(skip_serializing_if = "Option::is_none")]
        breaks: Option<Float>,
    },

    /// An objective to minimize sum of arrival times from all routes.
    MinimizeArrivalTime,

    /// An objective to balance max load across all tours.
    BalanceMaxLoad,

    /// An objective to balance activities across all tours.
    BalanceActivities,

    /// An objective to balance distance across all tours.
    BalanceDistance,

    /// An objective to balance duration across all tours.
    BalanceDuration,

    /// An objective to control how tours are built.
    // NOTE: `rename_all` on the enum applies to variant names, not to fields of a struct variant,
    // so it has to be repeated here to keep the field camelCase like the rest of the format
    #[serde(rename_all = "camelCase")]
    CompactTour {
        /// Specifies radius of neighbourhood. Min is 1.
        #[serde(alias = "job_radius")]
        job_radius: usize,
    },

    /// An objective to control order of job activities in the tour.
    TourOrder,

    /// An objective to prefer jobs to be served as soon as possible.
    FastService,

    /// Minimizes the seconds between first departure and last arrival, summed over multi jobs.
    MinimizeJobDuration,

    /// Minimizes seconds of missing margin before each rider's delivery window closes.
    #[serde(rename_all = "camelCase")]
    MinimizeDeliveryMarginShortfall {
        /// Target time remaining at delivery service start, in seconds.
        target_margin: Float,
    },

    /// An objective to minimize deviation from requested service-start times.
    /// Jobs with requestedTime specified on their places will be penalized
    /// based on how far the actual service start deviates from the requested time.
    MatchRequestedTime {
        /// Penalty per minute for starting service early (before requested time).
        /// Default is 1.0.
        #[serde(skip_serializing_if = "Option::is_none", rename = "earlyPenalty")]
        early_penalty: Option<Float>,
        /// Penalty per minute for starting service late (after requested time).
        /// Default is 1.0.
        #[serde(skip_serializing_if = "Option::is_none", rename = "latePenalty")]
        late_penalty: Option<Float>,
    },

    /// An objective to consider hierarchy of areas while serving jobs.
    HierarchicalAreas {
        /// Number of levels in area hierarchy.
        levels: usize,
    },

    /// A multi objective allows to define multiple competitive objectives at the same layer of hierarchy.
    MultiObjective {
        /// An objective composition type.
        strategy: MultiStrategy,
        /// Competitive objectives except `Composite` type (nesting is currently not supported).
        objectives: Vec<Objective>,
    },
}

/// An mupltiple objective strategy type specifies how competitive objective functions are compared
/// among each other.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "name", rename_all = "kebab-case")]
pub enum MultiStrategy {
    /// A sum type simply sums all objective values together.
    Sum,

    /// A weighted sum type uses linear combination of weights and the corresponding fitness values.
    WeightedSum {
        /// Individual weights. Size of vector must be the same as amount of objective functions.
        weights: Vec<Float>,
    },
}

// endregion

// region Common

/// A VRP problem definition.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Problem {
    /// Problem plan: customers to serve.
    pub plan: Plan,

    /// Problem resources: vehicles to be used, routing info.
    pub fleet: Fleet,

    /// Specifies objective functions in lexicographical order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub objectives: Option<Vec<Objective>>,

    /// Ferry crossings available to routing. Absent for a problem with no open-water legs, in
    /// which case the wire format and every downstream code path are unchanged from before
    /// ferry crossings existed.
    #[serde(rename = "ferryCrossings", skip_serializing_if = "Option::is_none")]
    pub ferry_crossings: Option<Vec<FerryCrossing>>,
}

/// A routing matrix.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Matrix {
    /// A name of profile.
    pub profile: Option<String>,

    /// A date in RFC3999 for which routing info is applicable.
    pub timestamp: Option<String>,

    /// Travel durations (in seconds).
    #[serde(alias = "durations")]
    pub travel_times: Vec<i64>,

    /// Travel distances (in meters).
    pub distances: Vec<i64>,

    /// Error codes to mark unreachable locations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_codes: Option<Vec<i64>>,

    /// Indices into the flattened matrix of cells whose route arrives with its destination on the
    /// vehicle's opposite side. Counted by the `minimize-opposite-side-arrivals` objective.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opposite_side_arrivals: Option<Vec<usize>>,

    /// Delays which depend on the departure time, on chosen cells: a profile table and each cell's profile.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_offsets: Option<MatrixDurationOffsets>,
}

/// Departure-time dependent delays added on top of the matrix durations of chosen cells.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MatrixDurationOffsets {
    /// Offset profiles; a cell refers to them by one-based index.
    pub profiles: Vec<DurationOffsetProfile>,

    /// One entry per cell in the order of `travelTimes`: `0` for no offset, `k` for `profiles[k - 1]`.
    pub cells: Vec<u16>,
}

/// A piecewise linear offset over the departure time.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DurationOffsetProfile {
    /// Points in ascending time order; the offset is linear between them and held outside them.
    pub points: Vec<DurationOffsetPoint>,
}

/// A point of an offset profile.
#[derive(Clone, Deserialize, Debug, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DurationOffsetPoint {
    /// A departure time in RFC3339 format.
    pub time: String,

    /// An extra duration in seconds, not scaled by the vehicle profile.
    pub offset: Float,
}

// endregion

impl Job {
    /// Returns iterator over all tasks.
    pub fn all_tasks_iter(&self) -> impl Iterator<Item = &JobTask> {
        self.pickups
            .iter()
            .chain(self.deliveries.iter())
            .chain(self.services.iter())
            .chain(self.replacements.iter())
            .flatten()
    }
}

/// Deserializes problem in json format from `BufReader`.
pub fn deserialize_problem<R: Read>(reader: BufReader<R>) -> Result<Problem, MultiFormatError> {
    serde_json::from_reader(reader).map_err(|err| {
        vec![FormatError::new(
            "E0000".to_string(),
            "cannot deserialize problem".to_string(),
            format!("check input json: '{err}'"),
        )]
        .into()
    })
}

/// Deserializes routing matrix in json format from `BufReader`.
pub fn deserialize_matrix<R: Read>(reader: BufReader<R>) -> Result<Matrix, MultiFormatError> {
    serde_json::from_reader(reader).map_err(|err| {
        vec![FormatError::new(
            "E0001".to_string(),
            "cannot deserialize matrix".to_string(),
            format!("check input json: '{err}'"),
        )]
        .into()
    })
}

/// Deserializes json list of locations from `BufReader`.
pub fn deserialize_locations<R: Read>(reader: BufReader<R>) -> Result<Vec<Location>, MultiFormatError> {
    serde_json::from_reader(reader).map_err(|err| {
        vec![FormatError::new(
            "E0000".to_string(),
            "cannot deserialize locations".to_string(),
            format!("check input json: '{err}'"),
        )]
        .into()
    })
}

/// Serializes `problem` in json from `writer`.
pub fn serialize_problem<W: Write>(problem: &Problem, writer: &mut BufWriter<W>) -> Result<(), Error> {
    serde_json::to_writer_pretty(writer, problem).map_err(Error::from)
}
