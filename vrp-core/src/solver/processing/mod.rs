//! Contains pre and post processing logic.

use crate::construction::heuristics::InsertionContext;
use rosomaxa::prelude::*;

mod passenger_runs;
pub use self::passenger_runs::optimize_passenger_runs;

mod boarding;
pub use self::boarding::optimize_boarding;

mod advance_departure;
pub use self::advance_departure::AdvanceDeparture;

mod reschedule_reserved_time;
pub use self::reschedule_reserved_time::{RescheduleReservedTime, ReservedTimesExtraProperty};

mod unassignment_reason;
pub use self::unassignment_reason::UnassignmentReason;

mod vicinity_clustering;
pub use self::vicinity_clustering::*;
