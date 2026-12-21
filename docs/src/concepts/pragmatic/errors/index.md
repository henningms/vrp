# Error Index

This page lists errors produced by the solver.


## E0xxx Error

Errors from E0xxx range are generic.


### E0000

`cannot deserialize problem` is returned when problem definition cannot be deserialized from the input stream.


### E0001

`cannot deserialize matrix` is returned when routing matrix definition cannot be deserialized from the input stream.


### E0002

`cannot create transport costs` is returned when problem cannot be matched within routing matrix data passed.

There are two options to consider, when specifying routing matrix data:

- *time dependent VRP* requires all matrices to have `profile` and `timestamp` properties to be se
- *time agnostic VRP* requires `timestamp` property to be omitted, `profile` property either set or skipped for all matrices


### E0003

`cannot find any solution` is returned when no solution is found. In this case, please submit a bug and share original
problem and routing matrix.


### E0004

`cannot read config` is returned when algorithm configuration cannot be created. To fix it, make sure that config has
a valid json schema and valid parameters.

### E0005

`cannot serialize <document>` is returned when a result cannot be written out, for example a solution or the list of
routing locations. This should not happen: please submit a bug and share the original problem and routing matrix.

### E0006

`language binding panicked`, `cannot read <argument> argument` or `cannot serialize <argument> argument as json` is
returned when a C, Python or WebAssembly adapter cannot safely pass a value to the shared solver contract. Check that
the supplied value has the type documented by the binding. A panic or a failure to return an already serialized result
is an internal error: please submit a bug and share the original input.


## Error reporting in the language bindings

The C, Python and WebAssembly bindings all report failures as a json array of these errors, so they can be inspected
programmatically instead of being matched as text. Each entry has a `code`, a `cause` and a suggested `action`, plus
optional `details`. `vrp-cli/bindings/generate.sh` can generate a machine-readable schema at
`vrp-cli/bindings/schemas/error.schema.json`.

Python raises `OSError`:

```python
import json, vrp_cli
try:
    vrp_cli.solve_pragmatic(problem=problem, matrices=[], config=config)
except OSError as err:
    codes = [error["code"] for error in json.loads(str(err))]
```

Javascript throws an `Error`:

```js
try {
  vrp.solve_pragmatic(problem, [], config);
} catch (err) {
  const codes = JSON.parse(err.message).map((error) => error.code);
}
```

Note that `solve_pragmatic` validates its input before solving, so a logically inconsistent definition is reported as an
`E1xxx` validation error rather than being solved into a meaningless solution.


## E1xxx: Validation errors

Errors from E1xxx range are used by validation engine which checks logical correctness of the rich VRP definition.


### E11xx: Jobs

These errors are related to `plan.jobs` property definition.


#### E1100

`duplicated job ids` error is returned when `plan.jobs` has jobs with the same ids:

```json
{
  "plan": {
    "jobs": [
      {
        "id": "job1",
        /** omitted **/
      },
      {
        /** Error: this id is already used by another job **/
        "id": "job1",
        /** omitted **/
      }
      /** omitted **/
    ]
  }
}
```

Duplicated job ids are not allowed, so you need to remove all duplicates in order to fix the error.


#### E1101

`invalid job task demand` error is returned when job has invalid demand: `pickup`, `delivery`, `replacement` job types should
have demand specified on each job task, `service` type should have no demand specified:

```json
{
  "id": "job1",
  "deliveries": [
    {
      /** omitted **/
      /** Error: delivery task should have demand set**/
      "demand": null
    }
 ],
 "services": [
   {
     /** omitted **/
     /** Error: service task should have no demand specified**/
     "demand": [1]
   }
 ]
}
```

To fix the error, make sure that each job task has proper demand.


#### E1102

`invalid pickup and delivery demand` error code is returned when job has both pickups and deliveries, but the sum of
pickups demand does not match to the sum of deliveries demand:

```json
{
  "id": "job",
  "pickups": [
    {
      "places": [/** omitted **/],
      "demand": [1],
    },
    {
      "places": [/** omitted **/],
      "demand": [1]
    }
  ],
  "deliveries": [
    {
      "places": [/** omitted **/],
      /** Error: should be 2 as the sum of pickups is 2 **/
      "demand": [1]
    }
  ]
}
```


#### E1103

`invalid time windows in jobs` error is returned when there is a job which has invalid time windows, e.g.:

```json
{
  /** Error: end time is one hour earlier than start time**/
  "times": [
    [
      "2020-07-04T12:00:00Z",
      "2020-07-04T11:00:00Z"
    ]
  ]
}
```

Each time window must satisfy the following criteria:

* array of two strings each of these specifies date in RFC3339 format. The first is considered as start,
the second - as end
* start date is earlier than end date
* if multiple time windows are specified, they must not intersect, e.g.:

```json
{
  /** Error: second time window intersects with first one: [13:00, 14:00] **/
  "times": [
    [
      "2020-07-04T10:00:00Z",
      "2020-07-04T14:00:00Z"
    ],
    [
      "2020-07-04T13:00:00Z",
      "2020-07-04T17:00:00Z"
    ]
  ]
}
```


#### E1104

`reserved job id is used` error is returned when there is a job which has reserved job id:

```json
{
  /** Error: 'departure' is reserved job id **/
  "id": "departure"
}
```

To avoid confusion, the following ids are reserved: `departure`, `arrival`, `break`, and `reload`. These
ids are not allowed to be used within `job.id` property.


#### E1105

`empty job` error is returned when there is a job which has no or empty job tasks:

```json
{
  /** Error: at least one job task has to be defined **/
  "id": "job1",
  "pickups": null,
  "deliveries": []
}
```

To fix the error, remove job from the plan or add at least one job task to it.


#### E1106

`job has negative duration` error is returned when there is a job place with negative duration:

```json
{
  "id": "job",
  "pickups": [
    {
      "places": [{
        /** Error: negative duration does not make sense **/
        "duration": -10,
        "location": {/* omitted */}
       }]
       /* omitted */
    }
  ]
}
```

To fix the error, make sure that all durations are non negative.


#### E1107

`job has negative demand` error is returned when there is a job with negative demand in any of dimensions:

```json
{
  "id": "job",
  "pickups": [
    {
      "places": [/* omitted */],
      /** Error: negative demand is not allowed **/
      "demand": [10, -1]
    }
  ]
}
```

To fix the error, make sure that all demand values are non negative.


### E12xx: Relations

These errors are related to `plan.relations` property definition.


#### E1200

`relation has job id which does not present in the plan` error is returned when `plan.relations` has relations with
job ids, not present in `plan.jobs`.


#### E1201

`relation has vehicle id which does not present in the fleet` error is returned when `plan.relations` has relations with
vehicle ids, not present in `plan.fleet`.


#### E1202

`relation has empty job id list` error is returned when `plan.relations` has relations with empty `jobs` list or it has
only reserved ids such as `departure`, `arrival`, `break`, `reload`.


#### E1203

`strict or sequence relation has job with multiple places or time windows` error is returned when `plan.relations` has
strict or sequence relation which refers one or many jobs with multiple places and/or time windows.

This is currently not allowed due to matching problem.


#### E1204

`job is assigned to different vehicles in relations` error is returned when `plan.relations` has a job assigned to several
relations with different vehicle ids:

```json
{
  "plan": {
    "relations": [
      {
        "vehicleId": "vehicle_1",
        "jobs": ["job1"],
        /** omitted **/
      },
      {
        /** Error: this job id is already assigned to another vehicle **/
        "vehicleId": "vehicle_2",
        "jobs": ["job1"],
        /** omitted **/
      }
    ]
  }
}
```

To fix this, remove job id from one of relations.


#### E1205

`relation has invalid shift index` error is returned when `plan.relations` has `shiftIndex` value and no corresponding
`shift` is present in list of shifts.


#### E1206

`relation has special job id which is not defined on vehicle shift` error is returned when `plan.relations` has reserved
job id and corresponding property on `fleet.vehicles.shifts` is not defined. Reserved ids are `break`, `reload` and `arrival`.


#### E1207

`some relations have incomplete job definitions` error is returned when `plan.relations` has relation with incomplete
job definitions: e.g. job has two pickups, but in relation its job id is specified only once. To fix the issue, either
remove job ids completely or add missing ones.


### E13xx: Vehicles

These errors are related to `fleet.vehicles` property definition.


#### E1300

`duplicated vehicle type ids` error is returned when `fleet.vehicles` has vehicle types with the same `typeId`:

```json
{
  "fleet": {
    "vehicles": [
      {
        "typeId": "vehicle_1",
        /** omitted **/
      },
      {
        /** Error: this id is already used by another vehicle type **/
        "typeId": "vehicle_1",
        /** omitted **/
      }
      /** omitted **/
    ]
  }
}
```


#### E1301

`duplicated vehicle ids` error is returned when `fleet.vehicles` has vehicle types with the same `vehicleIds`:

```json
{
  "fleet": {
    "vehicles": [
      {
        "typeId": "vehicle_1",
        "vehicleIds": [
          "vehicle_1_a",
          "vehicle_1_b",
          /** Error: vehicle_1_b is used second time **/
          "vehicle_1_b"
        ],
        /** omitted **/
      },
      {
        "typeId": "vehicle_2",
        "vehicleIds": [
          /** Error: vehicle_1_a is used second time **/
          "vehicle_1_a",
          "vehicle_2_b"
        ],
        /** omitted **/
      }
      /** omitted **/
    ]
  }
}
```

Please note that vehicle id should be unique across all vehicle types.


#### E1302

`invalid start or end times in vehicle shift` error is returned when vehicle has start/end shift times violating one of
time windows rules defined for jobs in E1103.


#### E1303

`invalid break time windows in vehicle shift` error is returned when vehicle has invalid time window of a break. List of
break should follow time window rules defined for jobs in E1103. Additionally, break time should be inside vehicle shift
it is specified:

```json
{
  "start": {
    "time": "2019-07-04T08:00:00Z",
    /** omitted **/
  },
  "end": {
    "time": "2019-07-04T15:00:00Z",
    /** omitted **/
  },
  "breaks": [
    {
      /** Error: break is outside of vehicle shift times **/
      "times": [
        [
          "2019-07-04T17:00:00Z",
          "2019-07-04T18:00:00Z"
        ]
      ],
      "duration": 3600.0
    }
  ]
}
```


#### E1304

`invalid reload time windows in vehicle shift` error is returned when vehicle has invalid time window of a reload. Reload
list should follow time window rules defined for jobs in E1003 except multiple reloads can have time window intersections.
Additionally, reload time should be inside vehicle shift it is specified:

```json
{
  "start": {
    "time": "2019-07-04T08:00:00Z",
    /** omitted **/
  },
  "end": {
    "time": "2019-07-04T15:00:00Z",
    /** omitted **/
  },
  "reloads": [
    {
      /** Error: reload is outside of vehicle shift times **/
      "times": [
        [
          "2019-07-04T17:00:00Z",
          "2019-07-04T18:00:00Z"
        ]
      ],
      "location": { /** omitted **/ },
      "duration": 3600.0
    }
  ]
}
```

#### E1305

`vehicle type has no vehicle ids` is returned when a vehicle type declares an empty `vehicleIds` list:

```json
{
  "typeId": "vehicle",
  /** Error: no concrete vehicles of this type exist **/
  "vehicleIds": [],
  /** omitted **/
}
```

Such a type contributes no vehicles, so it is either a mistake or dead weight in the definition. To fix the issue, add at
least one vehicle id or remove the vehicle type. When it is the only type, the fleet ends up empty and the problem cannot
be solved at all: that case is also reported while reading the problem, even when validation is skipped.


#### E1306

`time and duration costs are zeros` is returned when both time and duration costs are zeros in vehicle type definition:

```json
{
  "typeId": "vehicle",
  "vehicleIds": [
    "vehicle_1"
  ],
  "profile": {
    "matrix": "car"
  },
  "costs": {
    "fixed": 20.0,
    /** Error: distance and time are zero **/
    "distance": 0,
    "time": 0
  },
  /** omitted **/
}
```

You can fix the error by defining a small value (e.g. 0.0000001) for duration or time costs.

#### E1307

`time offset interval for break is used with departure rescheduling` is returned when time offset interval is specified for break,
but `start.latest` is not set equal to `start.earliest` in the shift.

```json
  {
    "start": {
      "earliest": "2019-07-04T09:00:00Z",
      /** Error: need to set latest to  "2019-07-04T09:00:00Z" explicitely **/
      "location": { "lat": 52.5316, "lng": 13.3884 }
    },
    "breaks": [{
        /** Note: offset time is used here **/
        "time": [3600, 4000],
        "places": [{ "duration": 1800 } ]
     }]
  }
```

Alternatively, you can switch to time window definition and keep `start.latest` property as you wish.

#### E1308

`invalid vehicle reload resource` is returned when:

- `fleet.resources` has vehicle reloads with the same `id`
- required vehicle reload is used with resource id, which is not specified in `fleet.resources`


#### E1309

`fleet has no vehicle types` is returned when `fleet.vehicles` is empty, and `fleet has no vehicles` when the types it
contains produce no vehicles at all, for example because every one of them has no `vehicleIds` or no `shifts`. Either way
there is nothing to route with. To fix the issue, define a vehicle type with at least one vehicle id and one shift.


### E15xx: Routing profiles

These errors are related to routing locations and `fleet.profiles` property definitions.


#### E1500

`duplicate profile names` error is returned when `fleet.profiles` has more than one profile with the same name:

```json
{
  "profiles": [
    {
      "name": "vehicle_profile",
      "type": "car"
    },
    {
      "name": "vehicle_profile",
      "type": "truck"
    }
  ]
}
```

To fix the issue, remove all duplicates.


#### E1501

`empty profile collection` error is returned when `fleet.profiles` is empty:

```json
{
  "profiles": []
}
```

#### E1502

`mixing different location types` error is returned when problem contains locations in different formats. In order to
fix the issue, change the problem definition to use one specific location type: index reference or geocoordinate.


#### E1503

`location indices requires routing matrix to be specified` is returned when location indices are used, but no
routing matrix provided.


#### E1504

`amount of locations does not match matrix dimension` is returned when:

* location indices are used and max index is greater than matrix size
* amount of total locations is higher than matrix size

Check locations in problem definition and matrix size.


#### E1505

`unknown matrix profile name in vehicle or vicinity clustering profile` is returned when vehicle has in `fleet.vehicles.profile.matrix`
or `plan.clustering.profile` value which is not specified in `fleet.profiles` collection. To fix issue, either change
value to one specified or add a corresponding profile in profiles collection.


#### E1506

`opposite-side arrival outside the matrix` is returned when a matrix's `oppositeSideArrivals` holds a cell index that
is not less than the size of its flattened matrix. Each index is `from * locations + to`.


#### E1507

`opposite-side arrivals on a time-dependent matrix` is returned when a matrix with a `timestamp` has
`oppositeSideArrivals`. Opposite-side arrivals are read once per profile, so set them on matrices without a timestamp.


### E16xx: Objectives

These errors are related to `objectives` property definition.


#### E1600

`an empty objective specified` error is returned when objective property is present in the problem, but no single
objective is set, e.g.:

```json
{
  "objectives": []
}
```

`objectives` property is optional, just remove it to fix the problem and use default objectives.


#### E1601

`duplicate objective specified` error is returned when objective of specific type specified more than once:

```json
{
  "objectives": [
    {
      "type": "minimize-unassigned"
    },
    {
      "type": "minimize-unassigned"
    },
    {
      "type": "minimize-cost"
    }
  ]
}
```

To fix this issue, just remove one, e.g. `minimize-unassigned`.


#### E1602

`missing one of cost objectives` error is returned when no cost objective specified:

```json
{
  "objectives": [
    {
      "type": "minimize-unassigned"
    }
  ]
}
```

To solve it, specify one of the cost objectives: `minimize-cost`, `minimize-distance` or `minimize-duration`.


#### E1603

`redundant value objective` error is returned when objectives definition is overridden with `maximize-value`, but
there is no jobs with non-zero value specified. To fix the issue, specify at least one non-zero valued job or simply
delete 'maximize-value' objective.


#### E1604

`redundant tour order objective` error is returned when objectives definition is overridden with `tour-order`, but
there is no jobs with non-zero order specified. To fix the issue, specify at least one job with non-zero order or simply
delete 'tour-order' objective.


#### E1605

`value or order of a job should be greater than zero` error is returned when job's order or value is less than 1. To
fix the issue, make sure that value or order of all jobs are greater than zero.


#### E1606

`multiple cost objectives specified` error is returned when more than one cost objective is specified. To fix the issue,
keep only one cost objective in the list of objectives.


#### E1607

`missing value objective` error is returned when plan has jobs with value set, but user defined objective doesn't
include the `maximize-value` objective.


## E9xxx: Fork-specific errors

Errors from the E9xxx range are reserved for features which exist only in this fork. Upstream uses the E0xxx and E1xxx
ranges, so keeping fork errors here avoids code collisions when upstream adds new errors. The second digit follows the
upstream categories: E90xx general, E91xx jobs, E93xx vehicles, E95xx routing, E96xx objectives.

### E9001

`cannot resolve ferry crossing quay` is returned when a `quayA` or `quayB` coordinate of a `ferryCrossings` entry
cannot be found in the problem's coordinate index. This means the coordinate set and the index disagree, which would
otherwise silently permute travel times; check that the quay coordinate is well-formed.

### E9101

`demand and namedDemand are mutually exclusive` is returned when a job task specifies both `demand` and `namedDemand`.
To fix it, remove one of them.

### E9102

`namedDemand used without capacityDimensions` is returned when a job uses `namedDemand`, but `fleet.capacityDimensions`
is not defined, and `namedDemand contains unknown dimension names` when it uses a name which is not listed in
`fleet.capacityDimensions`.

### E9103

`job has an empty oneOf skill group` is returned when a group in a job's `skills.oneOf` has no skills. No vehicle can
satisfy an empty group, so the job could never be assigned. To fix it, remove the empty group.

### E9104

`invalid stop duration` is returned when a job place's `stopDuration` is negative or not a finite number. To fix it,
use a non-negative number, or `0` or no `stopDuration` for a place without one.

### E9105

`stop duration with an unsupported feature` is returned when a job place has a positive `stopDuration` and the problem
uses vicinity clustering (`plan.clustering`) or a vehicle shift has a required break. Vicinity clustering has its own
parking time per stop, and required breaks are not supported together with stop durations yet. To fix it, remove one
of them.

### E9106

`empty ride stop limits` or `ride stop limits on a job which is not a pickup-delivery job` error is returned when a job
has `rideStopLimits` with none of `pickups`, `deliveries` and `stops` set, or when such a job has no pickups or no
deliveries:

```json
{
  "id": "job",
  /** Error: at least one limit has to be set **/
  "rideStopLimits": {},
  "pickups": [/* omitted */],
  "deliveries": [/* omitted */]
}
```

To fix the error, set at least one limit and make sure the job has both pickups and deliveries, or remove
`rideStopLimits`.

### E9107

`empty sharing label` error is returned when a job's `sharing` has an empty label in `labels`, `run.noneOf` or
`tour.noneOf`:

```json
{
  "id": "job",
  /** Error: labels have to be non-empty **/
  "sharing": { "labels": [""], "run": { "noneOf": ["b"] } },
  "pickups": [/* omitted */],
  "deliveries": [/* omitted */]
}
```

To fix the error, use non-empty labels.

### E9108

`invalid passengers` is returned when a job's `passengers` is `0` or negative. To fix it, use a positive number, or
omit `passengers` for a job with one passenger.

### E9301

`capacity and capacityConfigurations are mutually exclusive` is returned when a vehicle type specifies both. To fix it,
remove one of them.

### E9302

`inconsistent capacity configuration dimensions` is returned when capacity configurations of a vehicle type have
different number of dimensions.

### E9303

`capacity dimensions count mismatch` is returned when the number of vehicle capacity dimensions does not match
`fleet.capacityDimensions`.

### E9304

`vehicle has no capacity defined` is returned when a vehicle type specifies neither `capacity` nor
`capacityConfigurations`.

### E9305

`too many capacity configurations` is returned when a vehicle type specifies more than 8 capacity configurations. To
fix it, remove configurations which another configuration covers (no smaller in any dimension), or merge them.

### E9306

`invalid per-run cost` is returned when a vehicle type's `costs.perRun` is negative or not a finite number. To fix it,
use a non-negative number, or `0` or no `perRun` at all for a vehicle without a per-run cost.

### E9307

`stop duration on a vehicle shift place` is returned when a place in a vehicle shift's `requiredStops`, `via` or
`recharges.stations` has a `stopDuration` other than `0`. These places have no stop duration of their own. To fix it,
remove `stopDuration` from them.

### E9308

`invalid per-passenger cost` is returned when a vehicle type's `costs.perPassenger` is negative or not a finite
number. To fix it, use a non-negative number, or `0` or no `perPassenger` at all for a vehicle without a
per-passenger cost.

### E9309

`invalid free duration` is returned when a vehicle type's `costs.freeDuration` is negative or not a finite number. To
fix it, use a non-negative number of seconds, or `0` or no `freeDuration` at all for a vehicle which pays for the whole
tour duration.

### E9501

`duration offset cells do not match the matrix` is returned when a matrix's `durationOffsets.cells` has a different
length from its `travelTimes`, or an entry names a profile past the end of `durationOffsets.profiles`. Entry `k` names
`profiles[k - 1]` and `0` names none.

### E9502

`invalid duration offset profile` is returned when a profile in `durationOffsets.profiles` has no points, a `time`
which is not RFC3339, times which do not strictly increase, or an `offset` which is negative or not a finite number.

### E9503

`duration offset profile falls faster than time` is returned when an offset drops by more than the time between two
neighbouring points, so that leaving later would arrive earlier. The message names the profile, counting from 1 as
`cells` does, and the two points. To fix it, ease the offset out over at least as many seconds as it drops.

The check is exact, without a tolerance, so a fractional offset which falls exactly one second per second on paper can
still be refused: `65.18` falling to `5.18` over 60 s drops `60.00000000000001` s in floating point. Offsets and times
in whole seconds are always exact.

### E9504

`duration offsets on a time-dependent matrix` is returned when a matrix with a `timestamp` has `durationOffsets` with
a non-zero cell. Use duration offsets on a matrix without a timestamp instead of several timestamped matrices.

### E9505

`duration offsets with required breaks` is returned when a matrix has `durationOffsets` with a non-zero cell and a
vehicle shift has a required break. Required breaks are not supported together with duration offsets yet. To fix it,
remove one of them.

### E9601

`missing preferred skills objective` is returned when some jobs have `preferredSkills`, but the user defined objectives
don't include `minimize-unmet-preferred-skills`. Without the objective, preferred skills would have no effect on the
solution. To fix it, add the objective, remove the objectives property to use the defaults, or remove
`preferredSkills` from the jobs.
