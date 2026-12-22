# Vehicle types

A vehicle types are defined by `fleet.vehicles` property and their schema has the following properties:

- **typeId** (required): a vehicle type id
```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:100}}
```

- **vehicleIds** (required): a list of concrete vehicle ids available for usage.
```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:101:103}}
```

- **profile** (required): a vehicle profile which is defined by two properties:
    - **matrix** (required) : a name of matrix profile
    - **scale** (optional): duration scale applied to all travelling times (default is 1.0). It does not apply to a
      job place's `stopDuration` or to a matrix's `durationOffsets`.
```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:104:106}}
```

- **costs** (required): specifies how expensive is vehicle usage. It has the following properties:
                                     
    - **fixed**: a fixed cost per vehicle tour
    - **time**: a cost per time unit
    - **distance**: a cost per distance unit
    - **perRun** (optional): a cost per run, i.e. per stretch of a tour while at least one pickup-delivery job is on
      board. Each time the vehicle picks up into an empty vehicle and carries jobs until it is empty again counts
      as one run, so jobs riding together share one run. Runs are counted on stops (consecutive activities at the
      same location): dropping one job off and picking another up at the same stop is two runs, whatever the order
      of the activities there, unless a third job stays on board across that stop. Only pickup-delivery jobs open a
      run, and a job picked up and delivered at the same stop opens none. It is a part of the `minimize-cost`
      objective and of the reported cost, and it is charged in addition to `fixed`. It must not be negative
    - **perPassenger** (optional): a cost per passenger, e.g. for a contract which pays a fee for every passenger
      carried. Every job served by the tour is charged once for its `passengers` (see [jobs](jobs.md)), whatever the
      number of its activities, so two passengers sharing the vehicle cost twice the amount, unlike `perRun`. A job
      left unassigned is not charged. It is a part of the `minimize-cost` objective and of the reported cost, and it
      is charged in addition to `fixed` and `perRun`. It must not be negative
```json
"costs": { "fixed": 10, "distance": 0.002, "time": 0.004, "perPassenger": 25 }
```
    - **freeDuration** (optional): a tour duration in seconds for which `time` is not charged, e.g. for a contract which
      pays a minimum number of hours and an hourly rate beyond them. A tour then costs `time` only for the part of its
      duration above `freeDuration`, so adding a job to a tour which stays within it costs no time, and a job which
      takes the tour past it pays for the part beyond. The tour duration runs from the departure to the end of the tour,
      waiting and breaks included, but not the waiting which leaving later removes: a tour is charged as if it left as
      late as its jobs' time windows and `start.latest` allow, as the reported schedule does. Each shift's tour is
      counted on its own. A break taken at the start before leaving counts in the paid duration, though the reported
      tour duration starts at the departure after it. Together with `fixed`, a tour costs the fixed amount plus `time`
      for the duration beyond `freeDuration`; `distance` and the other costs are charged as usual. It is a part of the
      `minimize-cost` objective and of the reported cost. It must not be negative, and `0` or no `freeDuration` charges
      the whole duration. Keep a `distance` cost: within `freeDuration` a longer tour costs no more time, so the
      distance is what makes the solver choose the shorter one
```json
"costs": { "fixed": 400, "distance": 0.0005, "time": 0.025, "freeDuration": 14400 }
```

- **shifts** (required): specify one or more vehicle shift. See detailed description below.

- **capacity** (required): specifies vehicle capacity symmetric to job demand
```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:130:132}}
```

- **skills** (optional): vehicle skills needed by some jobs
```json
{{#include ../../../../../examples/data/pragmatic/basics/skills.basic.problem.json:131:133}}
```

- **limits** (optional): vehicle limits. There are two:
    
    - **maxDuration** (optional): max tour duration. A tour which would exceed it leaves later when that removes
      enough waiting, unless its travel times depend on the departure time, with timestamped matrices, duration offsets
      or ferry crossings, or it has required breaks
    - **maxDistance** (optional): max tour distance
    - **tourSize** (optional): max amount of activities in the tour (without departure/arrival). Please note, that
      clustered activities are counted as one in case of vicinity clustering.

- **sharing** (optional): how the vehicle applies the jobs' [sharing](jobs.md) rules. It has one property:

    - **tourRuleScope** (optional): where a job's `tour.noneOf` labels hold on this vehicle's tours:
        * `tour` (default, also when `sharing` is omitted): no two jobs with conflicting tour labels share a tour
        * `run`: no two jobs with conflicting tour labels share a run, but they may share a tour. A job's
          `tour.noneOf` labels are checked as if they were also listed in its `run.noneOf`. Use it when a tour is not
          one physical vehicle, e.g. capacity hired run by run where each run may be driven by a different car.
          Like `run.noneOf`, this binds jobs with several tasks, such as pickup-delivery jobs, only: a job with one
          task is not constrained by tour labels on such a vehicle. A job's own `run.noneOf` applies as usual.
```json
"sharing": { "tourRuleScope": "run" }
```

An example:

```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:99:133}}
``` 

## Shift

Essentially, shift specifies vehicle constraints such as time, start/end locations, etc.:

```json
{{#include ../../../../../examples/data/pragmatic/simple.basic.problem.json:112:129}}
```

At least one shift has to be specified. More than one vehicle shift with different times means that this vehicle can be
used more than once. This is useful for multi day scenarios. An example can be found [here](../../../examples/pragmatic/basics/multi-day.md).

Each shift can have the following properties:

- **start** (required) specifies vehicle start place defined via location, earliest (required) and latest (optional) departure time
- **end** (optional) specifies vehicle end place defined via location, earliest (reserved) and latest (required) arrival time.
    When omitted, then vehicle ends on last job location
- **breaks** (optional) a list of vehicle breaks. There are two types of breaks:
    * __required__: this break is guaranteed to be assigned at cost of flexibility. It has the following properties:
      - `time` (required): a fixed time or time offset interval when the break should happen specified by `earliest` and `latest` properties.
        The break will be assigned not earlier, and not later than the range specified.
      - `duration` (required): duration of the break
    * __optional__: although such break is not guaranteed for assignment, it has some advantages over required break:
      - arbitrary break location is supported
      - the algorithm has more flexibility for assignment
      It is specified by:
      - `time` (required): time window or time offset interval after which a break should happen (e.g. between 3 or 4 hours after start).
      - `places`: list of alternative places defined by `location` (optional), `duration` (required) and `tag` (optional).
        If location of a break is omitted then break is stick to location of a job served before break.
      - `policy` (optional): a break skip policy. Possible values:
        * `skip-if-no-intersection`: allows to skip break if actual tour schedule doesn't intersect with vehicle time window (default)
        * `skip-if-arrival-before-end`: allows to skip break if vehicle arrives before break's time window end.

  Please note that optional break is a soft constraint and can be unassigned in some cases due to other hard constraints, such
  as time windows. You can control its unassignment weight using specific property on `minimize-unassigned` objective.
  See example [here](../../../examples/pragmatic/basics/break.md)

  Additionally, offset time interval requires departure time optimization to be disabled explicitly (see [E1307](../errors/index.md#e1307)).

- **reloads** (optional) a list of vehicle reloads. A reload is a place where vehicle can load new deliveries and unload
    pickups. It can be used to model multi trip routes.
  Each reload has optional and required fields:
    - location (required): an actual place where reload activity happens
    - duration (required): duration of reload activity
    - times (optional): reload time windows
    - tag (optional): a tag which will be propagated back within the corresponding reload activity in solution
    - resourceId (optional): a shared reload resource id. It is used to limit amount of deliveries loaded at this reload.
  See examples [here](../../../examples/pragmatic/basics/reload.md).
- **recharges** (optional, experimental) specifies recharging stations and max distance limit before recharge should happen.
  See examples [here](../../../examples/pragmatic/basics/recharge.md).

## Related errors

* [E1300 duplicated vehicle type ids](../errors/index.md#e1300)
* [E1301 duplicated vehicle ids](../errors/index.md#e1301)
* [E1302 invalid start or end times in vehicle shift](../errors/index.md#e1302)
* [E1303 invalid break time windows in vehicle shift](../errors/index.md#e1303)
* [E1304 invalid reload time windows in vehicle shift](../errors/index.md#e1304)
* [E1306 time and duration costs are zeros](../errors/index.md#e1306)
* [E1307 time offset interval for break  is used with departure rescheduling](../errors/index.md#e1307)
* [E1308 invalid vehicle reload resource](../errors/index.md#e1308)
* [E9306 invalid per-run cost](../errors/index.md#e9306)
* [E9308 invalid per-passenger cost](../errors/index.md#e9308)
* [E9309 invalid free duration](../errors/index.md#e9309)