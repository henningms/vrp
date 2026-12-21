#[cfg(test)]
#[path = "../../../tests/unit/format/problem/fleet_reader_test.rs"]
mod fleet_reader_test;

use super::*;
use crate::Location as ApiLocation;
use crate::format::UnknownLocationFallback;
use crate::parse_time_safe;
use crate::utils::get_approx_transportation;
use std::collections::HashSet;
use vrp_core::construction::enablers::create_typed_actor_groups;
use vrp_core::construction::features::{
    TourRuleScope, VehicleCapacityDimension, VehicleLifoTagsDimension, VehicleSkillsDimension,
    VehicleTourRuleScopeDimension,
};
use vrp_core::models::common::*;
use vrp_core::models::problem::*;

pub(super) fn get_profile_index_map(api_problem: &ApiProblem) -> HashMap<String, usize> {
    api_problem.fleet.profiles.iter().fold(Default::default(), |mut acc, profile| {
        if !acc.contains_key(&profile.name) {
            acc.insert(profile.name.clone(), acc.len());
        }
        acc
    })
}

pub(super) fn create_transport_costs(
    api_problem: &ApiProblem,
    matrices: &[Matrix],
    coord_index: Arc<CoordIndex>,
) -> GenericResult<Arc<dyn TransportCost>> {
    if !matrices.iter().all(|m| m.profile.is_some()) && !matrices.iter().all(|m| m.profile.is_none()) {
        return Err("all matrices should have profile set or none of them".into());
    }

    if matrices.iter().any(|m| m.profile.is_none()) && matrices.iter().any(|m| m.timestamp.is_some()) {
        return Err("when timestamp is set, all matrices should have profile set".into());
    }

    let matrix_profiles = get_profile_index_map(api_problem);
    if matrix_profiles.len() > matrices.len() {
        return Err(format!(
            "not enough routing matrices specified for fleet profiles defined: \
             {} must be less or equal to {}",
            matrix_profiles.len(),
            matrices.len()
        )
        .into());
    }

    let matrix_data = matrices
        .iter()
        .enumerate()
        .map(|(idx, matrix)| {
            let profile = matrix.profile.as_ref().and_then(|p| matrix_profiles.get(p)).cloned().unwrap_or(idx);
            (profile, matrix.timestamp.clone(), matrix)
        })
        .map(|(profile, timestamp, matrix)| {
            let (durations, distances) = if let Some(error_codes) = &matrix.error_codes {
                let capacity = matrix.distances.len();

                let mut durations: Vec<Duration> = Vec::with_capacity(capacity);
                let mut distances: Vec<Distance> = Vec::with_capacity(capacity);
                let err_fn = |i| move || GenericError::from(format!("invalid matrix index: {i}"));

                for (i, error) in error_codes.iter().enumerate() {
                    if *error > 0 {
                        durations.push(-1.);
                        distances.push(-1.);
                    } else {
                        durations.push(*matrix.travel_times.get(i).ok_or_else(err_fn(i))? as Float);
                        distances.push(*matrix.distances.get(i).ok_or_else(err_fn(i))? as Float);
                    }
                }

                (durations, distances)
            } else {
                (
                    matrix.travel_times.iter().map(|d| *d as Float).collect(),
                    matrix.distances.iter().map(|d| *d as Float).collect(),
                )
            };

            Ok(MatrixData::new(profile, timestamp.map(|t| parse_time(&t)), durations, distances))
        })
        .collect::<Result<Vec<_>, GenericError>>()?;

    let matrix_indices = matrix_data.iter().map(|data| data.index).collect::<HashSet<_>>().len();
    if matrix_profiles.len() != matrix_indices {
        return Err("amount of fleet profiles does not match matrix profiles".into());
    }

    if coord_index.has_custom() {
        create_matrix_transport_cost_with_fallback(matrix_data, UnknownLocationFallback::new(coord_index))
    } else {
        create_matrix_transport_cost(matrix_data)
    }
}

/// Moves the matrices' duration offsets out into one table per profile index, matched to profiles like
/// [create_transport_costs] does. Returns `None` when no cell has an offset.
pub(super) fn create_duration_offsets(
    api_problem: &ApiProblem,
    matrices: &mut [Matrix],
) -> GenericResult<Option<DurationOffsets>> {
    let matrix_profiles = get_profile_index_map(api_problem);
    let side = matrices.first().map_or(0, |matrix| (matrix.travel_times.len() as Float).sqrt().round() as usize);

    let tables = matrices
        .iter_mut()
        .enumerate()
        .filter_map(|(idx, matrix)| {
            let MatrixDurationOffsets { profiles, cells } = matrix.duration_offsets.take()?;
            let index = matrix.profile.as_ref().and_then(|p| matrix_profiles.get(p)).cloned().unwrap_or(idx);
            Some((index, cells, profiles))
        })
        .map(|(index, cells, profiles)| {
            let profiles = profiles
                .iter()
                .map(|profile| {
                    let points = profile
                        .points
                        .iter()
                        .map(|point| parse_time_safe(&point.time).map(|time| (time, point.offset)))
                        .collect::<GenericResult<Vec<_>>>()?;
                    OffsetProfile::new(points)
                })
                .collect::<GenericResult<Vec<_>>>()?;

            Ok((index, cells, profiles))
        })
        .collect::<GenericResult<Vec<_>>>()?;

    let duration_offsets = DurationOffsets::new(side, tables)?;

    Ok(if duration_offsets.is_empty() { None } else { Some(duration_offsets) })
}

/// Reads the matrices' opposite-side arrivals per profile index, matched to profiles like
/// [create_transport_costs] does.
///
/// Every marked cell counts, also into a location no place of this problem prefers the curb side
/// at: a feasibility check reads the problem without the candidate job whose new location the
/// matrix builder marked.
pub(super) fn create_opposite_side_cells(
    api_problem: &ApiProblem,
    matrices: &[Matrix],
) -> GenericResult<OppositeSideCells> {
    let matrix_profiles = get_profile_index_map(api_problem);
    let size = matrices.first().map_or(0, |matrix| (matrix.travel_times.len() as Float).sqrt().round() as usize);

    let cells = matrices
        .iter()
        .enumerate()
        .filter_map(|(idx, matrix)| {
            let cells = matrix.opposite_side_arrivals.as_ref()?;
            let profile = matrix.profile.as_ref().and_then(|p| matrix_profiles.get(p)).cloned().unwrap_or(idx);
            Some((profile, cells.clone()))
        })
        .collect::<Vec<_>>();

    OppositeSideCells::new(size, cells)
}

pub(super) fn read_fleet(
    api_problem: &ApiProblem,
    props: &ProblemProperties,
    coord_index: &CoordIndex,
) -> Result<CoreFleet, MultiFormatError> {
    let profile_indices = get_profile_index_map(api_problem);
    let mut vehicles: Vec<Arc<Vehicle>> = Default::default();

    api_problem.fleet.vehicles.iter().for_each(|vehicle| {
        let costs = Costs {
            fixed: vehicle.costs.fixed.unwrap_or(0.),
            per_distance: vehicle.costs.distance,
            per_driving_time: vehicle.costs.time,
            per_waiting_time: vehicle.costs.time,
            per_service_time: vehicle.costs.time,
        };

        let index = *profile_indices.get(&vehicle.profile.matrix).unwrap();
        let profile = Profile::new(index, vehicle.profile.scale);

        let tour_size = vehicle.limits.as_ref().and_then(|l| l.tour_size);
        let tour_rule_scope =
            vehicle.sharing.as_ref().and_then(|sharing| sharing.tour_rule_scope).map(|scope| match scope {
                VehicleSharingScope::Tour => TourRuleScope::Tour,
                VehicleSharingScope::Run => TourRuleScope::Run,
            });

        for (shift_index, shift) in vehicle.shifts.iter().enumerate() {
            let start = {
                let location = coord_index.get_by_loc(&shift.start.location).unwrap();
                let earliest = parse_time(&shift.start.earliest);
                let latest = shift.start.latest.as_ref().map(|time| parse_time(time));
                (location, earliest, latest)
            };

            let end = shift.end.as_ref().map(|end| {
                let location = coord_index.get_by_loc(&end.location).unwrap();
                let time = parse_time(&end.latest);
                (location, time)
            });

            let details = vec![VehicleDetail {
                start: Some(VehiclePlace {
                    location: start.0,
                    time: TimeInterval { earliest: Some(start.1), latest: start.2 },
                }),
                end: end.map(|(location, time)| VehiclePlace {
                    location,
                    time: TimeInterval { earliest: None, latest: Some(time) },
                }),
            }];

            vehicle.vehicle_ids.iter().for_each(|vehicle_id| {
                let mut dimens: Dimensions = Default::default();

                dimens
                    .set_vehicle_type(vehicle.type_id.clone())
                    .set_shift_index(shift_index)
                    .set_vehicle_id(vehicle_id.to_string());

                if let Some(tour_size) = tour_size {
                    dimens.set_tour_size(tour_size);
                }

                if let Some(tour_rule_scope) = tour_rule_scope {
                    dimens.set_vehicle_tour_rule_scope(tour_rule_scope);
                }

                // NOTE a zero per-run cost is left out so that such a vehicle costs exactly as one without it
                if let Some(per_run) = vehicle.costs.per_run.filter(|per_run| *per_run != 0.) {
                    dimens.set_vehicle_per_run_cost(per_run);
                }

                if let Some(per_passenger) = vehicle.costs.per_passenger.filter(|per_passenger| *per_passenger != 0.) {
                    dimens.set_vehicle_per_passenger_cost(per_passenger);
                }

                if let Some(free_duration) = vehicle.costs.free_duration.filter(|free_duration| *free_duration != 0.) {
                    dimens.set_vehicle_free_duration(free_duration);
                }

                if props.has_configurable_capacity {
                    // NOTE plain capacity is read as a single configuration as the whole fleet shares one load type
                    let configurations: Option<Vec<Vec<i32>>> = vehicle
                        .capacity_configurations
                        .as_ref()
                        .map(|configs| configs.iter().map(|c| c.capacities.clone()).collect())
                        .or_else(|| vehicle.capacity.clone().map(|capacity| vec![capacity]));

                    if let Some(configurations) = configurations {
                        dimens.set_vehicle_capacity(ConfigurableLoad::new(configurations));
                    }

                    // NOTE the names mark the vehicle as one with layouts, which the solution reports per stop
                    if let Some(configs) = vehicle.capacity_configurations.as_ref() {
                        dimens.set_capacity_layout_names(configs.iter().map(|config| config.name.clone()).collect());
                    }
                } else if props.has_multi_dimen_capacity {
                    if let Some(capacity) = &vehicle.capacity {
                        dimens.set_vehicle_capacity(MultiDimLoad::new(capacity.clone()));
                    }
                } else if let Some(capacity) = &vehicle.capacity {
                    dimens.set_vehicle_capacity(SingleDimLoad::new(*capacity.first().unwrap_or(&0)));
                }

                if let Some(skills) = vehicle.skills.as_ref() {
                    let skills_set = skills.iter().cloned().collect::<HashSet<_>>();
                    dimens.set_vehicle_skills(skills_set);
                }

                if let Some(lifo_tags) = vehicle.lifo_tags.as_ref() {
                    let lifo_tags_set = lifo_tags.iter().cloned().collect();
                    dimens.set_vehicle_lifo_tags(lifo_tags_set);
                }

                vehicles.push(Arc::new(Vehicle {
                    profile: profile.clone(),
                    costs: costs.clone(),
                    dimens,
                    details: details.clone(),
                }));
            });
        }
    });

    let drivers = vec![Arc::new(Driver {
        costs: Costs {
            fixed: 0.0,
            per_distance: 0.0,
            per_driving_time: 0.0,
            per_waiting_time: 0.0,
            per_service_time: 0.0,
        },
        dimens: Default::default(),
        details: vec![],
    })];

    // NOTE: `CoreFleet::new` requires at least one vehicle. Reject an empty fleet here rather than
    // letting that invariant trip an assertion, so that a definition which parses but cannot be
    // solved is reported like any other format problem. Validation normally catches this first and
    // says which vehicle type is at fault; this is the backstop for anything it does not cover.
    if vehicles.is_empty() {
        return Err(vec![FormatError::new(
            "E1309".to_string(),
            "fleet has no vehicles".to_string(),
            "add a vehicle type with at least one vehicle id and one shift".to_string(),
        )]
        .into());
    }

    Ok(CoreFleet::new(drivers, vehicles, |actors| {
        create_typed_actor_groups(actors, |a| {
            a.vehicle.dimens.get_vehicle_type().cloned().expect("vehicle has no type defined")
        })
    }))
}

/// Creates a matrices using approximation.
pub fn create_approx_matrices(problem: &ApiProblem) -> Vec<Matrix> {
    create_approx_matrices_with_index(problem, &CoordIndex::new(problem))
}

pub(super) fn create_approx_matrices_with_index(problem: &ApiProblem, coord_index: &CoordIndex) -> Vec<Matrix> {
    const DEFAULT_SPEED: Float = 10.;
    // get each speed value once
    let speeds = problem
        .fleet
        .profiles
        .iter()
        .map(|profile| profile.speed.unwrap_or(DEFAULT_SPEED))
        .map(|speed| speed.to_bits())
        .collect::<HashSet<_>>();
    let speeds = speeds.into_iter().map(Float::from_bits).collect::<Vec<_>>();

    let locations = coord_index
        .unique()
        .into_iter()
        .filter(|location| !matches!(location, ApiLocation::Custom { .. }))
        .collect::<Vec<_>>();
    let approx_data = get_approx_transportation(&locations, speeds.as_slice());

    problem
        .fleet
        .profiles
        .iter()
        .map(move |profile| {
            let speed = profile.speed.unwrap_or(DEFAULT_SPEED);
            let idx = speeds.iter().position(|&s| s == speed).expect("Cannot find profile speed");

            Matrix {
                profile: Some(profile.name.clone()),
                timestamp: None,
                travel_times: approx_data[idx].0.clone(),
                distances: approx_data[idx].1.clone(),
                error_codes: None,
                opposite_side_arrivals: None,
                duration_offsets: None,
            }
        })
        .collect()
}
