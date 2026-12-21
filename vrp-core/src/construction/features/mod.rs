//! Provides extensions to build vrp variants as features.

use crate::construction::heuristics::*;
use crate::models::common::*;
use crate::models::problem::*;
use crate::models::*;
use rosomaxa::prelude::*;
use std::sync::Arc;

mod breaks;
pub use self::breaks::*;

mod capacity;
pub(crate) use self::capacity::MaxVehicleLoadTourState;
pub use self::capacity::{CapacityFeatureBuilder, JobDemandDimension, VehicleCapacityDimension};

mod compatibility;
pub use self::compatibility::{JobCompatibilityDimension, create_compatibility_feature};

mod delivery_margin;
pub use self::delivery_margin::create_delivery_margin_feature;

mod fast_service;
pub use self::fast_service::{FastServiceFeatureBuilder, create_job_duration_feature};

mod fleet_usage;
pub use self::fleet_usage::*;

mod groups;
pub use self::groups::{JobGroupDimension, create_group_feature};

mod hierarchical_areas;
pub use self::hierarchical_areas::*;

mod job_sharing;
pub use self::job_sharing::{
    JobSharing, JobSharingDimension, TourRuleScope, VehicleTourRuleScopeDimension, create_job_sharing_feature,
};

mod known_edge;
pub use self::known_edge::create_known_edge_feature;

mod locked_jobs;
pub use self::locked_jobs::*;

mod minimize_unassigned;
pub use self::minimize_unassigned::*;

mod preferred_skills;
pub use self::preferred_skills::{JobPreferredSkills, JobPreferredSkillsDimension, create_preferred_skills_feature};

mod reachable;
pub use self::reachable::create_reachable_feature;

mod recharge;
pub use self::recharge::RechargeFeatureBuilder;

mod reloads;
pub use self::reloads::{ReloadFeatureFactory, ReloadIntervalsTourState, SharedResource, SharedResourceId};

mod skills;
pub use self::skills::{JobSkills, JobSkillsDimension, VehicleSkillsDimension, create_skills_feature};

mod total_value;
pub use self::total_value::*;

mod tour_compactness;
pub use self::tour_compactness::*;

mod tour_limits;
pub use self::tour_limits::*;

mod tour_order;
pub use self::tour_order::*;

mod transport;
pub use self::transport::*;

mod lifo_ordering;
pub use self::lifo_ordering::{
    LifoGroupDimension, LifoGroupId, LifoTagDimension, VehicleLifoTagsDimension, create_lifo_ordering_feature,
};

mod opposite_side_arrivals;
pub use self::opposite_side_arrivals::{OppositeSideCells, create_opposite_side_arrivals_feature};

mod requested_time;
pub use self::requested_time::{
    JobRequestedTimesDimension, RequestedTimePenalty, RequestedTimes, create_requested_time_feature,
    create_requested_time_feature_with_activity,
};

mod ride_duration;
pub(crate) use self::ride_duration::is_pickup;
pub use self::ride_duration::{
    JobMaxRideDurationDimension, JobOutsideRideLimitDimension, create_max_ride_duration_feature,
    create_max_ride_duration_feature_with_activity,
};

mod ride_stop_limits;
pub use self::ride_stop_limits::{JobRideStopLimitsDimension, RideStopLimits, create_ride_stop_limits_feature};

mod site_mixing;
pub use self::site_mixing::{JobSiteDimension, create_site_mixing_feature, create_site_visits_feature};

mod solo_riding;
pub use self::solo_riding::{JobSoloRidingDimension, create_solo_riding_feature, is_solo_job};

mod work_balance;
pub use self::work_balance::{
    create_activity_balanced_feature, create_distance_balanced_feature, create_duration_balanced_feature,
    create_max_load_balanced_feature,
};
