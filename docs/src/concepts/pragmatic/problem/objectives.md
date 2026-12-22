# Objectives

A classical objective function (or simply objective) for VRP is minimization of total cost. However, real life scenarios
require different objective function or even more than one considered simultaneously. That's why the solver has a concept
of multi objective.


## Understanding multi objective structure

A multi objective is defined by `objectives` property which has array of objectives and defines lexicographical ordered
objective function. Here, priority of objectives decreases from first to the last element of the array. For the same
priority (or in other words, competitive) objectives, a special `multi-objective` type can be used.


## Available objectives

The solver already provides multiple built-in objectives distinguished by their `type`. All these objectives can be
split into the following groups.

### Cost objectives

These objectives specify how "total" cost of job insertion is calculated:

* `minimize-cost`: minimizes total transport cost calculated for all routes. Here, total transport cost is seen as linear
  combination of total time and distance, plus vehicle `fixed`, `perRun` and `perPassenger` costs. A vehicle with
  `freeDuration` is charged for the time of a tour above it only
* `minimize-distance`: minimizes total distance of all routes
* `minimize-duration`: minimizes total duration of all routes

One of these objectives has to be set and only one.

### Scalar objectives

Besides cost objectives, there are other objectives which are targeting for some scalar characteristic of solution:

* `minimize-unassigned`: minimizes amount of unassigned jobs. Although, solver tries to minimize amount of
unassigned jobs all the time, it is possible that solution, discovered during refinement, has more unassigned jobs than
previously accepted. The reason of that can be conflicting objective (e.g. minimize tours) and restrictive
constraints such as time windows. The objective has the following optional parameter:
    * `breaks`: a multiplicative coefficient to make breaks more preferable for assignment. Default value is 1. Setting
     this parameter to a value bigger than 1 is useful when it is highly desirable to have break assigned but its
     assignment leads to more jobs unassigned.
* `minimize-tours`: minimizes total amount of tours present in solution
* `minimize-unmet-preferred-skills`: minimizes the number of job `preferredSkills` groups which the vehicle serving the
  job does not meet. Unassigned jobs are not counted, so keep it after `minimize-unassigned`
* `maximize-tours`: maximizes total amount of tours present in solution
* `minimize-arrival-time`: prefers solutions where work is finished earlier
* `fast-service` favors early service during insertion. A delivery counts time from the start of its tour or last
  reload until departure. A pickup counts time from departure to the end of the tour or next reload. A job with
  several activities counts seconds from the first departure to the last arrival in the completed solution.
* `minimize-job-duration` sums seconds from the first departure to the last arrival of each multi-activity job.
  When inserting a stop, the solver also estimates how it changes this interval for jobs already on the route.
  Single-activity jobs contribute zero themselves. Waiting at the final stop and its service are excluded.
  All tasks, including companions marked `outsideRideLimit`, determine the endpoints. Each job counts once,
  regardless of passenger count. The separate `maxRideDuration` constraint still applies.

  For a pickup and delivery, leaving the pickup at 08:10 and reaching the delivery at 08:30 costs 1,200 seconds,
  even if delivery service starts at 08:35. To charge five units per minute, use weight `0.08333333333333333`
  in a weighted sum. Choose one of `fast-service` and `minimize-job-duration` to avoid counting the same interval
  twice. Keep `minimize-unassigned` at higher priority.
* `minimize-delivery-margin-shortfall` adds one unit per second that a rider's delivery service starts inside the
  target margin before its selected window closes. Set `targetMargin` in seconds, for example `300` for five minutes.
  Each pickup-delivery job's own delivery contributes once. Companion activities marked `outsideRideLimit` are skipped.
  Service at or before the target earns zero penalty. To charge five units per missing minute in a weighted objective
  layer, use weight `0.08333333333333333`. The objective takes effect when included in the objective list.
* `match-requested-time`: minimizes early/late deviation between activity
  service start and a place's optional `requestedTime`. Optional `earlyPenalty`
  and `latePenalty` values are expressed per minute and default to `1`. This is
  a schedule-adherence objective; it does not minimize pickup-to-delivery ride
  duration.
* `hierarchical-areas`: an experimental objective to play with clusters of jobs. Internally uses distance minimization as
  a base penalty. It has the following mandatory parameter:
    * `levels`: number of hierarchy levels

### Job distribution objectives

These objectives provide some extra control on job assignment:

* `maximize-value`: maximizes total value of served jobs. It has the following optional parameter:
    * `breaks`: a value penalty for skipping a break. Default value is 100.
* `tour-order`: controls desired activity order in tours
* `compact-tour`: controls how tour is shaped by limiting amount of shared jobs, assigned in different routes,
    for a given job' neighbourhood. It has the following mandatory parameter:
    * `jobRadius`: a radius of neighbourhood, minimum is 1

  This objective is supposed to be on the same level within cost ones.
* `minimize-site-mixing`: minimizes mixing of job `site` keys within a run, i.e. a stretch of a tour with at least
    one pickup-delivery job on board. Every distinct site beyond the first one in a run counts as one unit, so a run
    serving one school costs nothing. Jobs without a site keep the vehicle loaded, but add no site.

* `minimize-site-visits`: minimizes site visits, i.e. distinct job `site` keys summed over runs. Every run serving a
    site counts as one unit, which pushes riders of the same site into the same run.

  Jobs without a `site` get one inferred from their locations: a site is a place which pickup-delivery jobs connect
    with many different places (ends within 150 m count as one place), such as a school which morning trips arrive at
    and afternoon trips leave from, each from another home. A job's site is its end connected with the most different
    places, at least 2; jobs where both ends are connected with as many places get no site. Counting places rather than
    jobs keeps a dense housing area from outweighing a small school. Matrix-index locations only match the same
    index. An explicit `site` always wins.

  To trade mixing or visits against cost, combine it with a cost objective in a `multi-objective` with the `weighted-sum`
    strategy: the weight is the cost of one extra site in a run.

* `minimize-opposite-side-arrivals`: minimizes arrivals on the vehicle's opposite side of the road. Every leg along a
    cell listed in the matrix's `oppositeSideArrivals` counts as one unit: one per arrival, however many jobs are served
    there. The solver does not route: whoever builds the matrix routes arrivals at locations with a `curbSide` place on
    the curb side, unless that costs much more, and lists the cells which still arrive on the opposite side. A leg which
    crosses on a ferry is judged by its road cell, so it is never counted between locations with no road between them.
    Combine it with a cost objective in a `weighted-sum` multi-objective: the weight is the cost of one opposite-side
    arrival.


### Work balance objectives

There are four work balance objectives available:

* `balance-max-load`: balances max load in tour
* `balance-activities`: balances amount of activities performed in tour
* `balance-distance`: balances travelled distance per tour
* `balance-duration`: balances tour durations

Typically, you need to use these objective with one from the cost group combined under single `multi-objective`.

An usage example:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-objective.balance-load.problem.json:148:161}}
```

## Default behaviour

By default, decision maker minimizes the number of unassigned jobs, routes and then total cost. This is equal to the
following definition:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-objective.default.problem.json:141:151}}
```

Here, cost minimization is a secondary objective that corresponds to a classical hierarchical objective used, for example,
by `Solomon` benchmark.

If at least one job has non-zero value associated, then the following objective is used:

```json
{{#include ../../../../../examples/data/pragmatic/basics/multi-objective.maximize-value.problem.json:143:156}}
```

If order on job task is specified, then it is also added to the list of objectives after `minimize-tours` objective.

If at least one job has `preferredSkills`, then `minimize-unmet-preferred-skills` is added right before the cost
objective: a preference never costs an unassigned job or an extra tour, but it outweighs any difference in cost.


## Hints

* pay attention to the order of objectives
* if you're using balancing objective and getting high cost or non-realistic, but balanced routes, try to use multi-objective:

```json
"objectives": [
  {
    "type": "minimize-unassigned"
  },
  {
    "type": "minimize-tours"
  },
  {
    "type": "multi-objective",
    "strategy": {
      "name": "sum"
    },
    "objectives": [
      {
        "type": "minimize-cost"
      },
      {
        "type": "balance-max-load"
      }
    ]
  }
]
```

## Related errors

* [E1600 an empty objective specified](../errors/index.md#e1600)
* [E1601 duplicate objective specified](../errors/index.md#e1601)
* [E1602 missing one of cost objectives](../errors/index.md#e1602)
* [E1603 redundant value objective](../errors/index.md#e1603)
* [E1604 redundant tour order objective](../errors/index.md#e1604)
* [E1605 value or order of a job should be greater than zero](../errors/index.md#e1605)
* [E1606 multiple cost objectives specified](../errors/index.md#e1606)
* [E1607 missing value objective](../errors/index.md#e1607)
* [E9601 missing preferred skills objective](../errors/index.md#e9601)


## Examples

Please refer to [examples section](../../../examples/pragmatic/objectives/index.md) to see more examples.
