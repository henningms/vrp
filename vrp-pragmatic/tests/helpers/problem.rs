use crate::format::problem::Objective::{MinimizeCost, MinimizeUnassigned};
use crate::format::problem::*;
use crate::format::{CoordIndex, Location};
use crate::format_time;
use crate::helpers::ToLocation;
use vrp_core::models::common::Duration;
use vrp_core::prelude::Float;

pub fn create_job_place(location: (f64, f64), tag: Option<String>) -> JobPlace {
    JobPlace {
        times: None,
        location: location.to_loc(),
        duration: 1.,
        tag,
        requested_time: None,
        curb_side: None,
        stop_duration: None,
    }
}

pub fn create_task(location: (f64, f64), tag: Option<String>) -> JobTask {
    JobTask {
        places: vec![create_job_place(location, tag)],
        demand: Some(vec![1]),
        named_demand: None,
        order: None,
        outside_ride_limit: None,
    }
}

pub fn create_job(id: &str) -> Job {
    Job {
        id: id.to_string(),
        pickups: None,
        deliveries: None,
        replacements: None,
        services: None,
        skills: None,
        preferred_skills: None,
        value: None,
        group: None,
        compatibility: None,
        solo_riding: None,
        ride_stop_limits: None,
        sharing: None,
        lifo_tag: None,
        fixed_order: None,
        max_ride_duration: None,
        site: None,
        passengers: None,
    }
}

pub fn set_stop_duration(mut job: Job, stop_duration: Option<Float>) -> Job {
    job.pickups
        .iter_mut()
        .chain(job.deliveries.iter_mut())
        .chain(job.services.iter_mut())
        .chain(job.replacements.iter_mut())
        .flatten()
        .flat_map(|task| task.places.iter_mut())
        .for_each(|place| place.stop_duration = stop_duration);

    job
}

pub fn create_delivery_job(id: &str, location: (f64, f64)) -> Job {
    Job { deliveries: Some(vec![create_task(location, None)]), ..create_job(id) }
}

pub fn create_delivery_job_with_order(id: &str, location: (f64, f64), order: i32) -> Job {
    Job {
        deliveries: Some(vec![JobTask {
            places: vec![create_job_place(location, None)],
            demand: Some(vec![1]),
            named_demand: None,
            order: Some(order),
            outside_ride_limit: None,
        }]),
        ..create_job(id)
    }
}

pub fn create_delivery_job_with_group(id: &str, location: (f64, f64), group: &str) -> Job {
    Job {
        deliveries: Some(vec![JobTask {
            places: vec![create_job_place(location, None)],
            demand: Some(vec![1]),
            named_demand: None,
            order: None,
            outside_ride_limit: None,
        }]),
        group: Some(group.to_string()),
        ..create_job(id)
    }
}

pub fn create_delivery_job_with_compatibility(id: &str, location: (f64, f64), compatibility: &str) -> Job {
    Job {
        deliveries: Some(vec![JobTask {
            places: vec![create_job_place(location, None)],
            demand: Some(vec![1]),
            named_demand: None,
            order: None,
            outside_ride_limit: None,
        }]),
        compatibility: Some(compatibility.to_string()),
        ..create_job(id)
    }
}

pub fn create_delivery_job_with_skills(id: &str, location: (f64, f64), skills: JobSkills) -> Job {
    Job { skills: Some(skills), ..create_delivery_job(id, location) }
}

pub fn create_delivery_job_with_demand(id: &str, location: (f64, f64), demand: Vec<i32>) -> Job {
    Job { deliveries: Some(vec![JobTask { demand: Some(demand), ..create_task(location, None) }]), ..create_job(id) }
}

pub fn create_delivery_job_with_duration(id: &str, location: (f64, f64), duration: Duration) -> Job {
    Job {
        deliveries: Some(vec![JobTask {
            places: vec![JobPlace { duration, ..create_job_place(location, None) }],
            demand: Some(vec![1]),
            named_demand: None,
            order: None,
            outside_ride_limit: None,
        }]),
        ..create_job(id)
    }
}

pub fn create_delivery_job_with_times(
    id: &str,
    location: (f64, f64),
    times: Vec<(i32, i32)>,
    duration: Duration,
) -> Job {
    Job {
        deliveries: Some(vec![JobTask {
            places: vec![JobPlace { duration, times: convert_times(&times), ..create_job_place(location, None) }],
            demand: Some(vec![1]),
            named_demand: None,
            order: None,
            outside_ride_limit: None,
        }]),
        ..create_job(id)
    }
}

pub fn create_delivery_job_with_value(id: &str, location: (f64, f64), value: Float) -> Job {
    Job { deliveries: Some(vec![create_task(location, None)]), value: Some(value), ..create_job(id) }
}

pub fn create_pickup_job(id: &str, location: (f64, f64)) -> Job {
    Job { pickups: Some(vec![create_task(location, None)]), ..create_job(id) }
}

pub fn create_pickup_job_with_demand(id: &str, location: (f64, f64), demand: Vec<i32>) -> Job {
    Job { pickups: Some(vec![JobTask { demand: Some(demand), ..create_task(location, None) }]), ..create_job(id) }
}

pub fn create_replacement_job(id: &str, location: (f64, f64)) -> Job {
    Job { replacements: Some(vec![create_task(location, None)]), ..create_job(id) }
}

pub fn create_service_job(id: &str, location: (f64, f64)) -> Job {
    Job { services: Some(vec![JobTask { demand: None, ..create_task(location, None) }]), ..create_job(id) }
}

pub fn create_pickup_delivery_job(id: &str, pickup_location: (f64, f64), delivery_location: (f64, f64)) -> Job {
    Job {
        pickups: Some(vec![create_task(pickup_location, Some("p1".to_string()))]),
        deliveries: Some(vec![create_task(delivery_location, Some("d1".to_string()))]),
        ..create_job(id)
    }
}

pub fn create_pickup_delivery_job_with_params(
    id: &str,
    demand: Vec<i32>,
    pickup: ((f64, f64), Duration, Vec<(i32, i32)>),
    delivery: ((f64, f64), Duration, Vec<(i32, i32)>),
) -> Job {
    Job {
        pickups: Some(vec![JobTask {
            places: vec![JobPlace {
                duration: pickup.1,
                times: convert_times(&pickup.2),
                ..create_job_place(pickup.0, Some("p1".to_string()))
            }],
            demand: Some(demand.clone()),
            named_demand: None,
            order: None,
            outside_ride_limit: None,
        }]),
        deliveries: Some(vec![JobTask {
            places: vec![JobPlace {
                duration: delivery.1,
                times: convert_times(&delivery.2),
                ..create_job_place(delivery.0, Some("d1".to_string()))
            }],
            demand: Some(demand),
            named_demand: None,
            order: None,
            outside_ride_limit: None,
        }]),

        ..create_job(id)
    }
}

pub fn create_delivery_job_with_index(id: &str, index: usize) -> Job {
    Job {
        deliveries: Some(vec![JobTask {
            places: vec![JobPlace {
                times: None,
                location: Location::Reference { index },
                duration: 1.,
                tag: None,
                requested_time: None,
                curb_side: None,
                stop_duration: None,
            }],
            demand: Some(vec![1]),
            named_demand: None,
            order: None,
            outside_ride_limit: None,
        }]),
        ..create_job(id)
    }
}

pub fn create_multi_job(
    id: &str,
    pickups: Vec<((f64, f64), Duration, Vec<i32>)>,
    deliveries: Vec<((f64, f64), Duration, Vec<i32>)>,
) -> Job {
    let create_tasks = |tasks: Vec<((f64, f64), Duration, Vec<i32>)>, prefix: &str| {
        let tasks = tasks
            .into_iter()
            .enumerate()
            .map(|(i, (location, duration, demand))| JobTask {
                places: vec![JobPlace {
                    duration,
                    ..create_job_place((location.0, location.1), Some(format!("{}{}", prefix, i + 1)))
                }],
                demand: Some(demand),
                named_demand: None,
                order: None,
                outside_ride_limit: None,
            })
            .collect::<Vec<_>>();

        if tasks.is_empty() { None } else { Some(tasks) }
    };

    Job { pickups: create_tasks(pickups, "p"), deliveries: create_tasks(deliveries, "d"), ..create_job(id) }
}

pub fn create_default_reload() -> VehicleReload {
    VehicleReload { times: None, location: (0., 0.).to_loc(), duration: 2.0, tag: None, resource_id: None }
}

pub fn create_default_vehicle_shift() -> VehicleShift {
    create_default_vehicle_shift_with_locations((0., 0.), (0., 0.))
}

pub fn create_default_open_vehicle_shift() -> VehicleShift {
    VehicleShift {
        start: ShiftStart { earliest: format_time(0.), latest: None, location: (0., 0.).to_loc() },
        end: None,
        breaks: None,
        reloads: None,
        recharges: None,
        required_stops: None,
        via: None,
    }
}

pub fn create_default_vehicle_shift_with_locations(start: (f64, f64), end: (f64, f64)) -> VehicleShift {
    VehicleShift {
        start: ShiftStart { earliest: format_time(0.), latest: None, location: (start.0, start.1).to_loc() },
        end: Some(ShiftEnd { earliest: None, latest: format_time(1000.), location: (end.0, end.1).to_loc() }),
        breaks: None,
        reloads: None,
        recharges: None,
        required_stops: None,
        via: None,
    }
}

pub fn create_default_vehicle_costs() -> VehicleCosts {
    VehicleCosts { fixed: Some(10.), distance: 1., time: 1., per_run: None, per_passenger: None, free_duration: None }
}

pub fn create_default_vehicle_profile() -> VehicleProfile {
    VehicleProfile { matrix: "car".to_string(), scale: None }
}

pub fn create_vehicle_profile_with_name(name: &str) -> VehicleProfile {
    VehicleProfile { matrix: name.to_string(), scale: None }
}

pub fn create_default_vehicle_type() -> VehicleType {
    create_default_vehicle("my_vehicle")
}

pub fn create_default_vehicle(id: &str) -> VehicleType {
    create_vehicle_with_capacity(id, vec![10])
}

pub fn create_vehicle_with_capacity(id: &str, capacity: Vec<i32>) -> VehicleType {
    VehicleType {
        type_id: id.to_string(),
        vehicle_ids: vec![format!("{id}_1")],
        profile: create_default_vehicle_profile(),
        costs: create_default_vehicle_costs(),
        shifts: vec![create_default_vehicle_shift()],
        capacity: Some(capacity),
        capacity_configurations: None,
        skills: None,
        limits: None,
        lifo_tags: None,
        sharing: None,
    }
}

pub fn create_default_fleet() -> Fleet {
    Fleet {
        vehicles: vec![create_default_vehicle_type()],
        profiles: create_default_matrix_profiles(),
        resources: None,
        capacity_dimensions: None,
    }
}

pub fn create_default_matrix_profiles() -> Vec<MatrixProfile> {
    vec![MatrixProfile { name: "car".to_string(), speed: None }]
}

pub fn create_min_jobs_cost_objective() -> Option<Vec<Objective>> {
    Some(vec![MinimizeUnassigned { breaks: None }, MinimizeCost])
}

pub fn create_empty_plan() -> Plan {
    Plan { jobs: vec![], relations: None, clustering: None }
}

pub fn create_empty_problem() -> Problem {
    Problem {
        plan: create_empty_plan(),
        fleet: Fleet { vehicles: vec![], profiles: vec![], resources: None, capacity_dimensions: None },
        objectives: None,
        ferry_crossings: None,
    }
}

pub fn create_ferry_crossing(id: &str, quay_a: (f64, f64), quay_b: (f64, f64)) -> FerryCrossing {
    FerryCrossing {
        id: id.to_string(),
        quay_a: Location2D { lat: quay_a.0, lng: quay_a.1 },
        quay_b: Location2D { lat: quay_b.0, lng: quay_b.1 },
        crossing_sec: 300.,
        boarding_buffer_sec: 600.,
        sailings: FerrySailings {
            a_to_b: vec![FerrySailing { dep: 0., arr: 900. }],
            b_to_a: vec![FerrySailing { dep: 1800., arr: 2700. }],
        },
    }
}

pub fn create_matrix(data: Vec<i64>) -> Matrix {
    let size = (data.len() as Float).sqrt() as i32;

    assert_eq!((size * size) as usize, data.len());

    Matrix {
        profile: Some("car".to_owned()),
        timestamp: None,
        travel_times: data.clone(),
        distances: data,
        error_codes: None,
        opposite_side_arrivals: None,
        duration_offsets: None,
    }
}

pub fn create_matrix_from_problem(problem: &Problem) -> Matrix {
    let unique = CoordIndex::new(problem).unique();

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

    create_matrix(data)
}

pub fn to_strings(data: Vec<&str>) -> Vec<String> {
    data.iter().map(|item| item.to_string()).collect()
}

pub fn all_of_skills(skills: Vec<String>) -> JobSkills {
    JobSkills { all_of: Some(skills), one_of: None, none_of: None }
}

fn convert_times(times: &[(i32, i32)]) -> Option<Vec<Vec<String>>> {
    if times.is_empty() {
        None
    } else {
        Some(times.iter().map(|tw| vec![format_time(tw.0 as Float), format_time(tw.1 as Float)]).collect())
    }
}

pub fn clock(hours: Float, minutes: Float) -> Float {
    hours * 3600. + minutes * 60.
}

pub fn create_duration_offset_profile(points: &[(Float, Float)]) -> DurationOffsetProfile {
    DurationOffsetProfile {
        points: points.iter().map(|&(time, offset)| DurationOffsetPoint { time: format_time(time), offset }).collect(),
    }
}

pub fn create_rush_hour_offset_profile() -> DurationOffsetProfile {
    create_duration_offset_profile(&[
        (clock(6., 52.), 0.),
        (clock(7., 0.), 480.),
        (clock(9., 0.), 480.),
        (clock(9., 8.), 0.),
    ])
}

pub fn set_duration_offsets(
    mut matrix: Matrix,
    profiles: Vec<DurationOffsetProfile>,
    cells: &[(usize, usize, u16)],
) -> Matrix {
    let size = (matrix.travel_times.len() as Float).sqrt() as usize;
    let mut table = vec![0_u16; size * size];
    cells.iter().for_each(|&(from, to, k)| table[from * size + to] = k);
    matrix.duration_offsets = Some(MatrixDurationOffsets { profiles, cells: table });
    matrix
}
