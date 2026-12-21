# Job

A job is used to model customer demand, additionally, with different constraints, such as time, skills, etc. A job schema
consists of the following properties:

- **id** (required): an unique job id
- **pickups** (optional): a list of pickup tasks
- **deliveries** (optional): a list of delivery tasks
- **replacements** (optional): a list of replacement tasks
- **services** (optional): a list of service tasks
- **skills** (optional): job skills defined by `allOf`, `oneOf` or `noneOf` conditions:
    ```json
    {{#include ../../../../../examples/data/pragmatic/basics/skills.basic.problem.json:22:29}}
    ```
    These conditions are tested against vehicle's skills. `oneOf` is a list of groups, and the vehicle needs at least
    one skill from every group: `"oneOf": [["driver:a", "driver:b"], ["ramp", "lift"]]` requires one of the two
    drivers and a ramp or a lift. A flat list of skills, the form used before groups, is read as one group:
    `"oneOf": ["ramp", "lift"]` is the same as `"oneOf": [["ramp", "lift"]]`. `"oneOf": []`, like leaving `oneOf` out,
    means no `oneOf` condition. An empty group (`[[]]`) is rejected (E9103).
- **preferredSkills** (optional): skills the job prefers its vehicle to have, defined by `oneOf` groups read like
    `skills.oneOf`: `"preferredSkills": { "oneOf": [["vehicle:a", "vehicle:b"]] }`. Unlike `skills`, an unmet
    preference never leaves a job unassigned: every group the serving vehicle does not meet counts one unit in the
    `minimize-unmet-preferred-skills` objective, which is added to the default objectives before the cost objective.
    Combine it with `skills` to require one of a set of vehicles and prefer one of them.
- **value** (optional): a value associated with the job. With `maximize-value` objective, it is used to prioritize assignment
  of specific jobs. The difference between value and order (see in `Tasks` below) is that order related logic tries to assign
  jobs with lower order in the beginning of the tour. In contrast, value related logic tries to maximize total solution value
  by prioritizing assignment value scored jobs in any position of a tour.
  See [job priorities](../../../examples/pragmatic/basics/job-priorities.md) example.
- **group** (optional): a group name. Jobs with the same groups are scheduled in the same tour or left unassigned.
- **compatibility** (optional): compatibility class. Jobs with different compatibility classes cannot be assigned in
  the same tour. This is useful to avoid mixing cargo, such as hazardous goods and food.
  Jobs in a [relation](./relations.md) go before this rule: when a tour has such jobs with different classes, they stay
  there, no other job with a class is added to that tour, and the solution checker reports it.
- **soloRiding** (optional): when `true`, ensures this pickup-delivery job rides alone in vehicle:
  no other pickup-delivery job can be onboard between its pickup and delivery.
- **rideStopLimits** (optional): limits how many stops the vehicle makes while this pickup-delivery job is on board,
  e.g. a passenger who must board last, or a direct ride with no stops on the way. All members are optional
  non-negative integers, but at least one has to be set, and the job needs both pickups and deliveries:
  `"rideStopLimits": { "pickups": 0, "deliveries": 1, "stops": 2 }`
    - `pickups`: max number of stops where other jobs are picked up during the ride
    - `deliveries`: max number of stops where other jobs are delivered during the ride
    - `stops`: max number of stops where other jobs are picked up or delivered during the ride

  How stops are counted:
    - stops are counted from the job activities on the tour: consecutive pickup and delivery activities at the same
      location form one stop
    - pickup-only and delivery-only jobs count as stops
    - jobs with no demand at all do not form stops
    - a replacement stop counts as both a pickup stop and a delivery stop
    - a vicinity cluster counts as one stop
    - breaks and reloads never count
    - the stops where the job itself is picked up and delivered are excluded, even when other jobs are picked up or
      delivered there as well

  A limited job whose own tasks carry no demand has no stops of its own, so it is not constrained.

  A job which cannot be assigned without exceeding a limit is reported as unassigned with the
  `RIDE_STOP_LIMITS_CONSTRAINT` reason code.
- **sharing** (optional): labels the job carries and the labels it must not share a run or a tour with, e.g. riders
  of several passenger services on one vehicle, where riders of some services must not be on board together and some
  services must not use the same vehicle shift at all. The conditions use the vocabulary of `skills`:
  ```json
  "sharing": {
    "labels": ["a"],
    "run": { "noneOf": ["b"] },
    "tour": { "noneOf": ["c"] }
  }
  ```
    - `labels` (optional): non-empty labels the job carries; a job may carry several labels or none
    - `run.noneOf` (optional): the job shares a run with no job with several tasks carrying any of these labels
    - `tour.noneOf` (optional): the job shares a tour with no job carrying any of these labels

  How it is applied:
    - two jobs conflict when either one lists a label the other carries, so one side stating it is enough
    - a job may list a label it carries itself: then no two jobs with that label and that list share a run or a tour
    - a *run* is a stretch of the tour while at least one job with several tasks, such as a pickup-delivery job, is on
      board: from that job's first activity to its last, where overlapping rides form one run. Delivering one rider and
      then picking up the next, even at the same stop, makes two runs
    - `run` applies to jobs with several tasks only; `tour` applies to every job
    - on a vehicle with `sharing.tourRuleScope` set to `run` (see [vehicle types](vehicles.md)), `tour` applies per
      run instead: the job's `tour.noneOf` labels are checked together with its `run.noneOf` labels, so jobs with
      conflicting tour labels may share that vehicle's tour but not a run, and only jobs with several tasks are bound
    - a job without `sharing` can still join two runs into one, so it is not inserted where that would put
      conflicting labels into one run
    - jobs with `sharing` are not clustered by vicinity clustering

  A job which cannot be assigned without a conflict is reported as unassigned with the `SHARING_CONSTRAINT` reason
  code. As only the most frequent failure is reported, a run conflict may instead be reported with the reason which
  rules out the positions outside that run, e.g. a time window.
- **site** (optional): a site key, e.g. the place a rider travels to or from. Used by the
  `minimize-site-mixing` and `minimize-site-visits` objectives; it has no effect otherwise. When a
  pickup-delivery job has no `site`, these objectives infer one (see objectives).
- **passengers** (optional): the number of passengers the job carries, e.g. a rider travelling with two companions,
  a positive integer, default is `1`. A vehicle with a `perPassenger` cost (see [vehicle types](vehicles.md)) charges
  it once per job for this number. It does not change the job's demand, so the capacity a job takes is set by its
  task `demand` as usual:
  ```json
  {
    "id": "rider",
    "passengers": 3,
    "pickups": [ { "places": [ { "location": { "index": 0 }, "duration": 60 } ], "demand": [3] } ],
    "deliveries": [ { "places": [ { "location": { "index": 1 }, "duration": 60 } ], "demand": [3] } ]
  }
  ```

A job should have at least one task property specified.

## Tasks

A delivery, pickup, replacement and service lists specify multiple job `tasks` and at least one of such tasks has to be
defined. Each task has the following properties:

- **places** (required): list of possible places from which only one has to be visited
- **demand** (optional/required): a task demand. It is required for all job types, except service
- **order** (optional): a job task assignment order which makes preferable to serve some jobs before others in the tour.
  The order property is represented as integer greater than 1, where the lower value means higher priority. By default
  its value is set to maximum.

## Places

Each `place` consists of the following properties:

- **location** (required): a place location
- **duration** (required): service (operational) time to serve task here (in seconds)
- **times** (optional): time windows
- **tag** (optional): a job place tag which will be returned within job's activity in result solution.
- **curbSide** (optional): `prefer` to arrive with the place on the vehicle's curb side, the side of the road it drives
  on, so a rider does not cross the road. It tells whoever builds the routing matrix to route arrivals at the place's
  location on the curb side and to mark the cells which cannot be; the `minimize-opposite-side-arrivals` objective counts
  the marked cells. The solver itself does not read it.
- **stopDuration** (optional): time to stop at the place's location (pull in, park, open doors), in seconds, charged
  once per arrival at the location from another location, on top of each activity's `duration`. See
  [stop duration](#stop-duration) below.

Multiple places on single task can help model variable job location, e.g. visit customer at different location
depending on time of the day.


## Stop duration

Jobs served one after another at one location share one stop, so a fixed time to pull in, park and open doors is
better modelled once per stop than in each job's `duration`. A place's `stopDuration` is charged when the vehicle
arrives at the place's location from a different location:

- jobs served one after another at one location pay it once; a later visit, after the vehicle was elsewhere, pays it
  again
- places at one location share the largest `stopDuration`
- the vehicle's start, end, via points, required stops, breaks, reloads and recharge stations have none of their own.
  When one of them has the same location as a job place with a `stopDuration`, it is the same location to the solver:
  a tour returning to an end location which is also a job place's location pays that place's `stopDuration`
- waiting for a time window overlaps it: service starts at the later of arrival plus `stopDuration` and the window
  start. Time windows, `requestedTime` and `maxRideDuration` apply to the service start
- the vehicle profile's `scale` does not apply to it, and distances do not change

In the solution, a stop's arrival is when the vehicle pulled in, and the stop's `parking` holds its stop duration.
`stopDuration` cannot be combined with vicinity clustering or required breaks (E9105) and is not allowed on vehicle
shift places (E9307).


## Pickup job

Pickup job is a job with `job.pickups` property specified,   without `job.deliveries`:

```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:33:57}}
```

The vehicle picks some `good` at pickup locations, which leads to capacity consumption growth according to `job.pickups.demand`
value, and brings it till the end of the tour (or next reload). Each pickup task has its own properties such as `demand` and `places`.


## Delivery job

Delivery job is a job with `job.deliveries` property specified, without `job.pickups`:

```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:4:32}}
```

The vehicle picks some `goods` at the start stop, which leads to initial capacity consumption growth, and brings it to
job's locations, where capacity consumption is decreased based on `job.deliveries.demand` values. Each delivery task has
its own properties such as `demand` and `places`.


## Pickup and delivery job

Pickup and delivery job is a job with both `job.pickups` and `job.deliveries` properties specified:

```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:58:94}}
```

The vehicle picks some `goods` at one or multiple `job.pickups.location`, which leads to capacity growth, and brings
them to one or many `job.deliveries.location`. The job has the following rules:

- all pickup/delivery tasks should be done or none of them.
- assignment order is not defined except all pickups should be assigned before any of deliveries.
- sum of pickup demand should be equal to sum of delivery demand

A good example of such job is a job with more than two places with variable demand:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-job.basic.problem.json:4:55}}
```

This job contains two pickups and one delivery. Interpretation of such job can be "bring two parcels from two different
places to one single customer".

Another example is one pickup and two deliveries:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-job.basic.problem.json:56:109}}
```


## Replacement job

A replacement job is a job with `job.replacement` property specified:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-job.mixed.problem.json:4:28}}
```

It models an use case when something big has to be replaced at the customer's location. This task requires a new `good`
to be loaded at the beginning of the journey and old replaced one brought to journey's end.


## Service job

A service job is a job with `job.service` property specified:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-job.mixed.problem.json:29:54}}
```

This job models some work without demand (e.g. handyman visit).


## Mixing job tasks

You can specify multiple tasks properties to get some mixed job:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-job.mixed.problem.json:55:122}}
```

Similar pickup and delivery job, all these tasks has to be executed or none of them. The order is not specified except
pickups must be scheduled before any delivery, replacement or service.


Hint

Use `tag` property on each job place if you want to use initial solution or checker features.

## Related errors

* [E1100 duplicated job ids](../errors/index.md#e1100)
* [E1101 invalid job task demand](../errors/index.md#e1101)
* [E1102 invalid pickup and delivery demand](../errors/index.md#e1102)
* [E1103 invalid time windows in jobs](../errors/index.md#e1103)
* [E1104 reserved job id is used](../errors/index.md#e1104)
* [E1105 empty job](../errors/index.md#e1105)
* [E1106 job has negative duration](../errors/index.md#e1106)
* [E1107 job has negative demand](../errors/index.md#e1107)
* [E9108 invalid passengers](../errors/index.md#e9108)


## Examples

Please refer to [basic job usage examples](../../../examples/pragmatic/basics/job-types.md) to see how to specify problem with
different job types.

### Passenger schedules before dispatch

Two optional CLI flags refine the result of a solve. Use them before publishing the plan.

* `--optimize-passenger-runs` can change which vehicle carries a job. It swaps the remaining runs of
  two empty vehicles at fixed passenger service times, looking for lower charges or less empty travel.
  A vehicle may depart later to avoid waiting before its first pickup. Use this only when changing
  drivers is acceptable and all vehicle requirements are encoded. It skips mixed single and multi-job
  problems, locks, clustering, reserved times and travel duration offsets.
* `--optimize-boarding` keeps assignments and order. Where the next activity has a wait, it moves
  an early pickup towards its `requestedTime`, within its window, without delaying subsequent service.
  A vehicle may wait at the pickup. Give passengers the activity start time, which can be later than
  the vehicle's arrival. It skips pickups marked `outsideRideLimit`.

When using both flags the run exchanges happen first. These steps add work after the search budget.
Importing a solution into a later solve can schedule the original job windows again. Check the final
export with `--check` and use distinct place tags for multi-activity jobs.

### Stops outside the ride limit

A job's `maxRideDuration` is measured from the earliest pickup's departure to the latest delivery's service start. A
pickup or delivery task with `outsideRideLimit: true` is left out of that measure, so the ride runs between the job's
other pickups and deliveries. Use it when a job carries a second person with stops of their own, such as a companion
who boards before the rider and is set down after: the limit then covers the rider's ride only.

```json
{
  "id": "rider-with-companion",
  "maxRideDuration": 2700,
  "fixedOrder": true,
  "pickups": [
    { "places": [{ "location": { "lat": 59.90, "lng": 10.70 }, "duration": 15, "tag": "companion" }], "demand": [1], "outsideRideLimit": true },
    { "places": [{ "location": { "lat": 59.91, "lng": 10.75 }, "duration": 15, "tag": "rider" }], "demand": [1] }
  ],
  "deliveries": [
    { "places": [{ "location": { "lat": 59.95, "lng": 10.80 }, "duration": 5, "tag": "both" }], "demand": [2] }
  ]
}
```

Nothing else about the job changes: capacity, `fixedOrder` and the `fast-service` objective still see every task. The
solution checker tells a task outside the limit from the job's other tasks by its place `tag`, so give such a task's
places a tag.
