# Change Log

All notable changes to this project will be documented in this file.

Please note, while the major version has reached 1, breaking changes can be still introduced within any minor version.
I would prefer to downgrade the major version back to 0 to be more consistent with semantic versioning, but the crates
are already published. So, I stick to it for now.

## [Unreleased]

## [1.51.0] 2026-12-22

### Added

* vehicle `costs.freeDuration` (seconds): the `time` cost applies only to the part of a tour's duration above it, e.g.
  for a contract which pays a minimum number of hours and an hourly rate beyond them. With `fixed`, a tour costs the
  fixed amount plus `time` for its duration beyond `freeDuration`. The duration runs from the tour's departure to its
  end, waiting and breaks included, less the waiting which a later departure removes, and each shift's tour counts on
  its own. It is part of `minimize-cost` and of the reported tour and solution `statistic.cost`. An insertion is
  estimated from the tour's duration before and after it, so a job which keeps the tour within the free duration
  costs no time, and one which takes it past pays for the part beyond. Absent or `0` keeps costs and results
  unchanged; a negative or non-finite value is rejected (E9309). In core, the value is the vehicle dimension
  `VehicleFreeDuration` and `get_paid_duration` in `construction::enablers` gives the charged part of a duration.

### Fixed

* `limits.maxDuration`: a job which fits the limit only when the tour leaves later is accepted, and the tour's
  departure moves later. Before, the waiting until the job counted against the limit, so a vehicle whose shift opens
  long before its jobs took none of them, unless no other vehicle could. A vehicle whose travel times depend on the
  departure time, with timestamped matrices, duration offsets or ferry crossings, or which has required breaks keeps
  the old behaviour: a later departure changes its travel times or breaks, so the waiting it removes is not known
  without re-timing the tour. In core, `TransportCost::has_time_dependent_durations` tells such travel times apart.
* departure rescheduling of a vehicle with required breaks: the departure moves later only when the tour, re-timed
  from it, is on time and shorter. When leaving as late as the waiting allows would drive through a break and make a
  job late, a departure between the current one and that one which is on time is searched for by halving the interval,
  to about a second. Before, the departure moved as far as the waiting allowed, which could make the tour late, e.g. a
  break which fell into the waiting before a job moved into the drive to it.
* departure rescheduling with travel times which depend on the departure: the check that the tour, re-timed from the
  later departure, is on time now covers timestamped matrices as well as duration offsets and ferry crossings, and when
  leaving as late as the waiting allows would make a job late, an on time departure between the current one and that
  one is searched for in the same way. A tour which is late already may leave later as long as no job is reached
  later than before. Before, a timestamped matrix moved the departure unchecked, which could make a job late, and a
  rejected departure kept the tour at its earliest start.
* a required break which falls into the drive from the start, and which the solution therefore takes at the start
  before leaving, is written on the first stop and charged in `statistic.cost` also when the departure after it is
  past the break's time. Before, such a break was left out of the solution and its cost, which the objective charged.
  In core, `Tour::reserved_before_departure` keeps the reserved time moved before the departure.

## [1.50.1] 2026-12-21

### Fixed

* The first built-in Blinks constructor retries a failed insertion without random skips when a blink
  may have missed the only feasible position and search budget remains.

### Performance

* Sampled initial Blinks avoids rescanning short route suffixes already searched exhaustively
  for fixed-order jobs. It keeps the random draws used by subsequent jobs.
* Fixed-order jobs use their declared activity sequence directly, avoiding repeated allocations
  for permutation indices.

## [1.50.0] 2026-12-21

### Added

* Two optional steps after solving passenger problems. `--optimize-passenger-runs` exchanges complete
  runs at empty vehicle boundaries to reduce driving or passenger charges, preserving service times.
  `--optimize-boarding` moves early pickups closer to their requested times using downstream waits.
  Apply these before assigning drivers or publishing pickup times.
* The optional pragmatic objective `minimize-job-duration` scores seconds from first departure to last arrival
  for each multi-activity job. Its insertion estimate includes time gained or lost by jobs already on the route.
  Rust callers matching every `Objective` variant should handle `MinimizeJobDuration`.

### Fixed

* The pragmatic checker verifies hard vehicle skills on exported and imported assignments.
* Ride limit checks use the configured activity cost for projected departures.
* Multi-activity insertion compares pickup positions after evaluating subsequent activities. A locally cheaper
  pickup could previously hide a feasible or cheaper pickup and delivery pair.
* Regret insertion compares distinct vehicle alternatives for each job. The CLI option `--construction-job-cap`
  also applies to regret construction.
* `match-requested-time` scores service start and projects downstream departures with the configured activity
  costs. Both it and `fast-service` previously counted service time twice when estimating departure.

### Performance

* Cache ride endpoints per route and reuse their indices across insertion estimates. Avoid copying
  shared route state before a full refresh and growing the activity vector immediately after a copy.
* Build the multi-job index for `fast-service` in one tour scan. Skip the final temporary route update when
  evaluating a multi-activity insertion.

## [1.49.4] 2026-12-19

### Fixed

* job `compatibility`: the rule now holds in a tour from an initial solution. Before, the solver did not know the
  compatibility of such a tour until it changed, so it could insert a job with another value beside those already
  there, and the feasibility check accepted such a job too. A tour which loses its last job with a value during the
  search accepts other values again.
* an initial solution with different `compatibility` values in one tour is no longer returned as it is. One value stays:
  the one of jobs in a relation, otherwise the one most jobs have, and the first in alphabetical order when there are
  several. The other jobs start as unassigned. Jobs in a relation always stay; when they have different values, the tour
  accepts no other job with a value. In core, a feature can override `FeatureState::accept_initial_solution` for this.
* the feasibility check gives the same answer every time for a saved tour with different `compatibility` values: the tour
  keeps all its jobs and accepts no other job with a value. In core, `InsertionContext::new_from_fixed_solution` creates
  such a context.
* the solution checker reports tours with different `compatibility` values. Solutions with such a tour which passed the
  check before, e.g. because relations lock the jobs to it, do not pass it anymore.
* `limits.maxDuration`: the search no longer stretches a tour from an initial solution past its maximum duration when
  it moves the departure to an earlier time.
* hard rules hold when features are combined, i.e. with shared reload resources (`resourceId`) or with a
  `multi-objective` listed after the cost objective. Before, a combined feature cleared what other features had stored
  for a tour, so a pickup-delivery job or a job moved between tours could make a later stop miss its time window, or
  stretch a tour past `maxDistance` or `maxDuration`.

## [1.49.3] 2026-11-26

### Added

* `minimize-delivery-margin-shortfall` objective with `targetMargin` (seconds): one unit per second that a rider's
  delivery service starts inside the target margin before its window closes. Opt-in; companion tasks marked
  `outsideRideLimit` are skipped.
* `vrp-cli solve --seed <n>` seeds the solve's worker streams, and `--fixed-work <attempts>` runs a single-worker
  reference search with a fixed number of removal-and-repair attempts, so two variants can be compared on
  identical work. With a seed, unordered collections are enumerated in a stable order.

### Changed

* Unassignment reasons are written in code order, and ties between equally frequent reasons resolve to the lower code.

## [1.49.2] 2026-11-25

### Added

* `outsideRideLimit` on a pickup or delivery task: the task is left out of the job's `maxRideDuration`, which is then
  measured between the job's other pickups and deliveries. For a job that carries a second person with stops of
  their own, such as a companion who boards before the rider.

## [1.49.1] 2026-11-23

### Fixed

* `fast-service`: in a solution's fitness, a job with several activities (e.g. a pickup and a delivery) is now charged
  the time from its first activity's departure to its last activity's arrival, as it already was when estimating an
  insertion. Before, such a job was charged the whole duration of its tour (or of its interval between reloads), so
  the objective pushed towards short tours instead of short times between a job's own activities. Jobs with a single
  activity are charged as before.

## [1.49.0] 2026-11-20

### Added

* vehicle `costs.perPassenger` and job `passengers` (a positive integer, default 1): a cost charged once for every
  job a tour serves, for each of its passengers, e.g. for a contract which pays a fee per passenger carried, so two
  passengers sharing a vehicle cost twice the amount, unlike `perRun`. A multi job is charged once whatever the
  number of its activities, an unassigned job is not charged, and `passengers` does not change a job's demand. It
  is part of `minimize-cost` and of the reported tour and solution `statistic.cost`, so the solver prefers a vehicle
  with a lower amount for jobs with more passengers. Absent or `0` keeps costs and results unchanged; a passenger
  count below one is rejected (E9108), a negative or non-finite amount too (E9308). In core, the amount is the
  vehicle dimension `VehiclePerPassengerCost`, the count the job dimension `JobPassengers`, and
  `count_tour_passengers` in `construction::enablers` counts a tour's passengers. Vicinity clustering adds up the
  passengers of clustered jobs. Rust code constructing the pragmatic `Job` or `VehicleCosts` by struct literal must
  set the new `passengers` and `per_passenger` fields.

## [1.48.0] 2026-11-18

### Added

* vehicle type `sharing.tourRuleScope`: `tour` (default) or `run`. On a vehicle with `run`, e.g. capacity hired run by
  run where each run may be driven by a different car, a job's `tour.noneOf` labels apply per run instead of per tour:
  they are checked together with its `run.noneOf` labels, so jobs with conflicting tour labels may share the tour but
  not a run. As at the run level, this binds pickup-delivery jobs only. Vehicles without it behave as before. The
  solution checker applies the scope of each tour's vehicle. In core, `TourRuleScope` (`VehicleTourRuleScopeDimension`).

## [1.47.0] 2026-11-14

### Added

* job `sharing` with optional `labels` and optional `run.noneOf` and `tour.noneOf` label lists: a hard constraint
  which keeps jobs with conflicting labels out of one run (a stretch of the tour while a pickup-delivery job is on
  board) or out of one tour, e.g. riders of passenger services which must not travel together or must not use the same
  vehicle shift. Two jobs conflict when either one lists a label the other carries. A job which cannot be assigned is
  reported as `SHARING_CONSTRAINT`; an empty label is rejected with E9107. The solution checker enforces both levels on
  solution tours. A problem without `sharing` builds the same goal as before. In core, `JobSharing`
  (`JobSharingDimension`) and `create_job_sharing_feature`.

## [1.46.0] 2026-11-05

### Changed

* increase the shared load-dimension limit from 8 to 16 for `MultiDimLoad` and `ConfigurableLoad`, allowing combined
  mobility-aid, seat-claim and other independent capacity constraints in one solve. Loads retain their fixed-array,
  `Copy` representation; inputs above sixteen dimensions remain rejected. Fixed backing-array storage doubles for
  multi-dimensional loads and each configurable layout; single-dimensional loads are unchanged. Rust code using
  the public `load` arrays must accommodate their new length.

## [1.45.0] 2026-11-04

### Added

* job `rideStopLimits` with optional `pickups`, `deliveries` and `stops`: a hard limit on how many stops the vehicle
  makes while a pickup-delivery job is on board, e.g. a passenger who must board last or a direct ride. Stops are
  counted from the job activities on the tour, excluding the stops where the job itself is picked up and delivered;
  breaks, reloads and activities without demand never count. A job which cannot be assigned within its limits is
  reported as `RIDE_STOP_LIMITS_CONSTRAINT`. Empty limits and limits on a job which is not a pickup-delivery job are
  rejected with E9106. A vicinity cluster counts as one stop, a replacement as both a pickup and a delivery stop. The
  solution checker enforces the same rule on solution tours. In core, `RideStopLimits`, `JobRideStopLimits`
  (`JobRideStopLimitsDimension`) and `create_ride_stop_limits_feature`.

## [1.44.0] 2026-11-02

### Added

* job `preferredSkills` with `oneOf` groups, read like `skills.oneOf`, and the `minimize-unmet-preferred-skills`
  objective: every group the vehicle serving an assigned job does not meet counts one unit. A soft counterpart of
  `skills`, e.g. a preferred vehicle or driver. When any job has `preferredSkills`, the default objectives add it right
  before the cost objective, so a preference never costs an unassigned job or an extra tour. User defined objectives
  without it are rejected with E9601. In core, `JobPreferredSkills` (`JobPreferredSkillsDimension`) and
  `create_preferred_skills_feature`.

### Removed

* **Breaking:** job `preferences` (`preferred`, `acceptable`, `avoid`, `weight`) and, in core, `JobPreferences`,
  `PreferencePenalty`, `VehicleAttributesDimension` and `create_preferences_feature`. The feature was never part of the
  goal of optimization: the pragmatic reader added it as a feature but no objective layer used it, so preferences had
  no effect on which vehicle served a job. Unknown job properties are ignored, so a `preferences` property is now
  ignored as well; use `preferredSkills` with the `minimize-unmet-preferred-skills` objective instead.

### Fixed

* the `companion-trip-fixed-order` example sets its tags on the places instead of the tasks, so the solution checker
  can match its activities

## [1.43.0] 2026-10-22

### Added

* matrix `durationOffsets`: delays which depend on the departure time, on chosen cells of a routing matrix, for example
  a queue on a bridge in the morning rush. `profiles` holds piecewise-linear offsets over absolute time (`points` of an
  RFC3339 `time` and an `offset` in seconds, held before the first and after the last point), and `cells` gives each
  cell of `travelTimes` at most one profile (`0` for none, `k` for `profiles[k - 1]`) as an unsigned 16-bit integer,
  so offsets cost two bytes per cell for any number of points or dates. A leg takes the base duration times the
  vehicle profile `scale` plus the offset at its departure; the offset is not scaled, and distances and the
  time-independent estimates keep the base. An arrival-keyed lookup returns the duration of the latest departure which
  arrives in time, exactly, so the solver does not accept insertions which arrive late after a delay eases. Offsets
  must be non-negative and fall at most one second per second, so leaving later never arrives earlier. With ferry
  crossings, the drive to the quay takes the offset at its own departure and the drive after the sailing at
  disembarkation, and departure optimisation never moves a tour's start past the latest one which keeps every stop on
  time. A matrix without `durationOffsets`, or with every cell `0`, solves as before. In core, `OffsetProfile`,
  `DurationOffsets` and `DurationOffsetTransportCost` in `models::problem` add the offsets to travel durations,
  `DurationOffsetsExtraProperty` (`get_duration_offsets` / `set_duration_offsets`) keeps the table in the problem's
  extras, and `TransportCost::has_duration_offsets` (default `false`) tells the ferry-aware transport and departure
  optimisation that durations depend on the departure
* validate matrix duration offsets: cells which do not match the matrix (E9501), an invalid profile (E9502), a profile
  which falls faster than one second per second (E9503), offsets on a matrix with a `timestamp` (E9504) and offsets
  together with required breaks (E9505)
* the solution checker adds the duration offset at each leg's departure. The solution carries whole seconds, so with
  offsets a leg is accepted when its arrival lies between the arrivals from the written departure and from one second
  later
* `breaking`: `Matrix` has a new public field, so Rust code building it with a struct literal adds
  `duration_offsets: None`; `best_departure` and `best_arrival` in `models::problem` take `road`, an optional road
  duration at a travel time read for each road part at its own time, and `road_floor`, a road duration without one:
  a lower bound for the prunes when `road` is given, and the duration of every road part when it is `None`

## [1.42.0] 2026-10-22

### Added

* job place `stopDuration`: the time a vehicle needs to stop at the place's location (pull in, park, open doors),
  charged once per arrival at that location from a different location, on top of each activity's `duration`, so many
  jobs served at one stop pay it once. Places at one location share the largest value; waiting for a time window
  overlaps it, and time windows, `requestedTime` and `maxRideDuration` apply to the service start. The profile
  `scale` does not apply to it and distances do not change. In the solution, a stop's arrival is when the vehicle
  pulled in, its `parking` interval and `statistic.times.parking` report the stop duration, and `driving` excludes it.
  Absent or `0` leaves solutions unchanged. In core, `StopDurations` and `StopDurationTransportCost` in
  `models::problem` add it to travel durations, and `StopDurationsExtraProperty` (`get_stop_durations` /
  `set_stop_durations`) keeps the table in the problem's extras. `JobPlace` has a new public field: Rust code building
  it with a struct literal adds `stop_duration: None`
* validate job place stop durations: a negative or non-finite `stopDuration` (E9104), a positive one together with
  vicinity clustering or required breaks (E9105), and one on a vehicle shift's `requiredStops`, `via` or recharge
  station place (E9307)
* the solution checker checks stop durations: every stop's `parking` matches the stop duration it pays, its
  activities start after it, and a tour's `statistic.times.parking` sums them. Skipped with vicinity clustering. Its
  break and shift time rules end a tour when the stop duration at its end location ends
* `FeasibilityContext::new_with_candidates`: builds a feasibility context which knows the candidate jobs, so their
  locations are registered (as with `job_locations`) and their stop durations apply. `check_job` and `accept_job`
  return an error for a candidate with an invalid stop duration or one the context was not built with, and
  `check_insertion_feasibility` uses the new constructor
* `breaking`: the solution reports the capacity layout of tours of vehicle types with `capacityConfigurations`. Every
  stop has a `layout` (`index` in `capacityConfigurations` and `name`) for when the vehicle leaves it, and the tour has
  `capacityLayouts`, the spans of consecutive stops in the same layout. When several layouts fit, the fewest layout
  changes with passengers aboard win, then the fewest changes, and ties go to the layout listed first. The json format
  only gains optional fields. In Rust, `Tour`, `PointStop` and `TransitStop` have new public fields, so code which
  builds them with struct literals needs `capacity_layouts: None` and `layout: None`
* the solution checker checks the capacity layouts of tours which have them: both fields or neither, a vehicle type
  with `capacityConfigurations`, every stop's layout exists with the same name and fits the stop's load, and the spans
  match the stops. Tours without the fields are not checked

## [1.41.0] 2026-10-21

### Added

* add the `minimize-opposite-side-arrivals` objective with an optional place `curbSide` (`prefer`) and an optional
  matrix `oppositeSideArrivals`: the indices of cells whose route arrives with its destination on the vehicle's
  opposite side. Every leg along such a cell counts as one unit, once per arrival. `curbSide` tells whoever builds the
  matrix which locations to route on the curb side; the solver only counts the marked cells. Combine it with a cost
  objective in a `weighted-sum` multi-objective to price an opposite-side arrival
* validate that opposite-side arrivals mark cells inside their matrix (E1506) and are not set on a matrix with a
  `timestamp` (E1507)

## [1.40.0] 2026-10-21

### Added

* vehicle `costs.perRun`: a cost charged for every run of a tour, i.e. every stretch while at least one
  pickup-delivery job is on board. Runs are counted on stops, so a drop-off and a pickup at the same stop is two runs
  whatever the order of the activities there; site mixing still counts runs on activities. It is part of
  `minimize-cost` and of the reported tour and solution `statistic.cost`, so a vehicle paid per trip (e.g. a taxi)
  gets cheaper by carrying riders together instead of one after another. Absent or `0` keeps costs unchanged, a
  negative or non-finite value is rejected (E9306). In core, the amount is the vehicle dimension `VehiclePerRunCost`,
  and `count_tour_runs` in `construction::enablers` counts runs

## [1.39.2] 2026-10-15

### Fixed

* a vehicle type with plain `capacity` keeps its capacity when another vehicle type in the fleet uses
  `capacityConfigurations`: it is read as a single configuration. Before, it got no capacity at all and could not serve
  any job with demand

## [1.39.1] 2026-10-12

### Fixed

* job skills `oneOf` accepts a flat list of skills again and reads it as one group, so json problems written for
  upstream or for versions before 1.39.0 parse unchanged. `[]`, like leaving `oneOf` out, still means no `oneOf`
  condition. A list of groups still works, a list that mixes skills and groups is rejected, and serialization always
  writes groups. The Rust type is unchanged from 1.39.0: Rust callers coming from an earlier version still change
  `one_of: Some(skills)` to `one_of: Some(vec![skills])`

## [1.39.0] 2026-10-09

### Changed

* `breaking`: job skills `oneOf` is a list of groups, and a vehicle needs at least one skill from every group, e.g.
  `"oneOf": [["driver:a", "driver:b"], ["ramp", "lift"]]`. A flat list no longer parses: wrap a non-empty list as one
  group, and send an empty one as `[]` or leave it out, since `[[]]` is an empty group and is rejected (E9103). In
  Rust, `JobSkills::one_of` is `Option<Vec<Vec<String>>>` in the pragmatic format and `Option<Vec<HashSet<String>>>`
  in core, core's `JobSkills::new` takes `one_of` as groups, and core's `JobSkills::is_satisfied_by` is the single
  check used by the skills constraint and the skill-scarcity job selector

### Added

* validate that a job has no empty `oneOf` skill group (E9103)

### Fixed

* merging jobs for clustering accepted a candidate whose `oneOf` skills were a subset of the source's, so the merged
  job could reach a vehicle that cannot serve the candidate. Each candidate group must now be implied by the source's
  `allOf` or by one of its groups

## [1.38.0] 2026-10-08

### Added

* infer the `site` of pickup-delivery jobs without one when `minimize-site-mixing` or `minimize-site-visits` is
  used: the job's end connected with the most different places (at least 2), merging ends within 150 m. An explicit
  `site` still wins

## [1.37.0] 2026-10-08

### Added

* add `minimize-site-mixing` and `minimize-site-visits` objectives with an optional job `site` key: a run (a stretch
  of a tour with pickup-delivery load on board) costs one unit per site beyond the first (mixing) or per site (visits).
  Combine them with a cost objective in a `weighted-sum` multi-objective to price mixing, e.g. riders of different
  schools sharing a vehicle
* validate that a vehicle type has at most 8 capacity configurations (E9305) instead of panicking

### Fixed

* check pickup-delivery capacity per run: a pickup is checked at its own position and the job's last activity checks
  the peak of the run it ends up in, instead of adding the load to the rest of the tour. This accepts riders before a
  later full run, catches overloads between a pickup and its delivery, and lets capacity configurations differ
  between runs while one configuration holds within a run. Tours with reload intervals keep the previous check
* treat an empty `ConfigurableLoad` (no dimensions) as empty, like `MultiDimLoad`

## [1.34.1] 2026-08-14

### Fixed

* include waiting before delivery service when enforcing `maxRideDuration`,
  keeping construction and final-solution validation consistent

## [1.34.0] 2026-08-13

### Added

* add opt-in sampled Blink/SISR initial constructors which prioritize jobs by
  skill scarcity or route-level hard-constraint scarcity; `blinks-tw-start`
  and the default dynamic portfolio are unchanged
* validate `maxRideDuration` and LIFO constraints in pragmatic solutions
* add end-to-end scheduled-line and incremental-insertion regression coverage

### Fixed

* enforce `maxRideDuration` after changes to any activity in an existing route,
  including pickup-delivery jobs using configurable capacity
* recognize configurable-capacity pickup and delivery demand in LIFO constraints
* score `match-requested-time` against service start after waiting and include
  insertion delays to downstream requested-time activities

### Changed

* migrate to rust 2024 edition
* improved remedian algorithm
* separate calculations for distance/duration from cost minimization
* change GSOM distance function
* improve SISR implementation
* improve dynamic selective heuristic
* generate the typed models used by language bindings from the rust types, see `vrp-cli/bindings`
* implement all language bindings as thin adapters over one shared contract, so they expose the same
  operations with the same semantics
* **breaking**: report errors as a json array from all language bindings, instead of a mix of json and
  plain text. Each entry has a `code`, `cause` and `action`
* **breaking**: accept and return javascript objects in the WebAssembly binding, instead of json
  strings. Json strings are still accepted as input
* **breaking**: rename `violations` fields in solution to `vehicleId` and `shiftIndex`, matching the
  documented format and the rest of the solution
* commit `Cargo.lock` to make builds reproducible

### Added

* add an experimental objective
* add naive implementation of LKH local search
* add json schemas for the problem, matrix, config, solution and error documents
* ship generated `pydantic` models within the python wheel as `vrp_cli.models`
* publish a linux `aarch64` wheel, so `pip install` works on 64-bit arm
* emit typescript declarations for the WebAssembly binding, so problems and solutions are typed
* add `validate_pragmatic` to the python binding
* add a javascript/node example
* add `E0005`, `E1305` and `E1309` errors

### Fixed

* panic instead of a validation error when a fleet ends up with no vehicles
* `compact-tour` objective expected `job_radius` while documentation described `jobRadius`; both are
  accepted now
* swapped descriptions of `travelTimes` and `distances` in the routing matrix
* objectives documentation listed several parameters which do not exist


## [1.25.0] 2024-11-10

This release focuses on improving heuristic and some performance optimizations.

### Changed

* update rust version
* apply some minor code refactorings
* apply some performance optimizations
* refactor dbscan clustering api
* improve heuristic a bit

### Removed

* replace `compare_floats` with built-in `total_cmp`
* gene pool in rosomaxa


## [1.24.0] 2024-07-13

This release focuses on refactorings to simplify API, code usage, extendability and overall maintainability. It contains
a lot of internal changes and has overall significant improvements. 

### Added

* examples how to extend the library (`vrp-core/examples`)

### Removed

* GitHub sponsors functionality
* experimental `async-evolution` feature
* NSGA-II implementation and its usage
* dependency on `hashbrown` crate
* state keys

### Fixed

* Fix issue in `fast-service` objective (#144)

### Changed

* fix clippy warnings
* minor refactorings
* increase limits for ruin methods
* tweak rosomaxa algorithm
* tweak job index
* tweak infeasible search heuristic
* refactor route intervals and multi trip enablers
* refactor feature objective trait
* refactor dimensions/extras approach to avoid using strings as keys
* how the goal of optimization is defined
* flatten objectives in the pragmatic format


## [v1.23.0]- 2023-12-22

This release combines many changes, but essentials are:
- internal route state api simplification
- increased performance
- several experimental features
- bug fixes

### Added

* original job place index in activity place to simplify activity-job place matching
* `experimental`: a new type of location in pragmatic format to model zero distance/duration from it to any other location.
  This could be useful to model optional vehicle start location.
* allow user to pass alternative objectives in goal context to guide the search
* `experimental`: a new `fast-service` objective function to serve jobs as soon as possible

### Removed

* experimental `dispatch` feature

### Changed

* apply code style refactoring
* improve selection sampling search
* update dependencies
* improve a bit documentation
* refactor route state
* do not use hashmaps to store activity states

### Fixed

* double reload assignment when initial solution is used (#126)
* unexpected total_order behavior in dynamic heuristic (#128)
* improve validation rule for break with time offset  (#129)
* fix issue with skills (#133)
* do not cluster jobs if they are defined in relations (#141)


## [v1.22.1]- 2023-08-26

### Added

* `experimental` recharge stations feature to support basic electric VRP use case

### Changed

* apply refactorings to some core api
* update dependencies

### Fixed

* reload is removed from the solution passed as initial (#126)


## [v1.22.0]- 2023-08-08

This release focuses on algorithmic and some feature changes

### Changed

* `breaking` replace MDP with multi-armed bandit RL algorithm
* change `stops.activity.time.start` not to include waiting time
* improve required break functionality
* improve managing packages with cargo's workspace
* update dependencies
* `breaking`: refactor internal models to simplify cost/telemetry handling
* `breaking` change required break definition to support time range
* change duration in csv import command from minutes to seconds
* `breaking` use `GenericError` instead of `String` within `Result`

### Added

* more experimental plots in `heuristic-research` playground
* geojson output if the library is used from interop api


## [v1.21.1]- 2023-06-09

This release brings experimental `async-evolution` with other improvements.

### Changed

* update dependencies
* fix documentation issues
* refactor `HeuristicContext` trait to avoid using `HeuristicPopulation` directly from it
* improve non-determinism based selectors logic

### Added

* add experimental feature `async-evolution`


## [v1.21.0]- 2023-04-27

This release brings hierarchical approach for local objective estimation. Additionally, it focuses on refactoring,
mostly to avoid usafe code. In memory of..

### Changed

* use hierarchical approach for local objective estimation
* avoid unsafe code project-wise:
  * apply `#![forbid(unsafe_code)]` directive for rosomaxa/vrp-core/vrp-pragmatic/vrp-scientific
  * apply `#![deny(unsafe_code)]` directive for vrp-cli (due to FFI which is only one exception)
  * allow unsafe code only when necessary in research crates which are not used anyhow in production code
* make pyo3 an optional dependency and wrap python bindings under `py_bindings` feature
* refactor `Deref` trait usage
* implement `Debug` for essential core types
* refactor job index to lower memory footprint for a large scale VRP (tested on 30k CVRP instance)
* use proper objective for tsplib format problems (CVRP)
* error handling types
* fix sort stability issue in elitism's improvement detection method
* switch rosomaxa learning rate to cosine annealing
* rename `shiftTime` limit to `maxDuration`

### Added

* experimental `compact-tour` objective which tries to shape routes based on job neighbourhood.
* heuristic filtering extension
* simple tabu list implementation used by some ruin methods
* gene pool in rosomaxa to reintroduce some genes while search progresses


## [v1.20.0]- 2023-04-01

This release is focused on removing unsafe code from the solver core.

### Changed

* refactor RouteContext to avoid using Arc and unsafe code
* refactor Network to avoid using Arc/RwLock and, as result, unsafe code in consumers
* adapt core api to required safety changes


## [v1.19.2] - 2023-03-22

This release introduces improvements in rosomaxa-heuristic.

### Added

* python binding with pyo3
* example how to use library with maturin

### Changed

* cleaned area leftovers
* update dependencies
* update rust version on dev environment to 1.68
* fix clippy warnings
* bug fix in capacity feature
* change gsom compaction logic and adapt rosomaxa


## [v1.19.1] - 2022-12-14

### Changed

* `breaking`: replace `LegSelector` with `LegSelectionMode`
* use different approach for leg selection: selection sampling search
* introduce initial weights in dynamic heuristic
* update dependencies
* update rust version on dev environment to the latest (1.65.0)


## [v1.19.0] - 2022-10-16

This release is focused on internal design improvements with some performance implications.

### Changed

* `breaking`: combine objectives and constraint modules into feature concept
* improve ruin limits logic
* change insertion position evaluation logic to speedup analysis
* update dependencies 
* update rust version used for development (1.64)

### Removed

* `breaking`: remove area constraint as it needs rework


## [v1.18.4] - 2022-08-21

### Changed

* `breaking`: simplify unassigned job reason model
* fix capacity violation issue related to reload feature


## [v1.18.3] - 2022-08-10

### Added

* add shared resource constraint for vehicle reload. Essentially, it is a limit for amount of deliveries picked from
  specific reload places.

### Changed

* improve obsolete reload removal logic
* improve groups constraint
* refactor heuristic research crate


## [v1.18.2] - 2022-07-12

### Added

* `RedistributeSearch` heuristic
* `diversify` method to hyper-heuristics to increase population diversity when search stagnates

### Changed

* use experimental mode to print dynamic heuristic statistics
* random trait internals
* refactor multi trip functionality
* use faster hash builders inside `RouteState` and `Dimensions`
* update dependencies


## [v1.18.1] - 2022-05-13

### Added

* expose more than one reason of job unassignment. This should give more information why job was not assigned to existing tours.

### Changed

* adapt weights in heuristics


## [v1.18.0] - 2022-05-07

This release focuses on performance improvements.

### Changed

* adapt `RosomaxaWeighted` interface for weight caching
* modify MDP reward of heuristic based on its execution time
* `breaking`: use `SmallRng` as faster alternative to `StdRng` and avoid initialization on each usage
* improve slow search detection logic
* update dependencies

### Fixed

* fix issue: telemetry metrics are not included in solution file
* fix issue: capacity violation in rare cases when multi-jobs are used

### Added

* `WorstRouteRemoval`: removes routes with the smallest amount of jobs

### Removed

* remove `MultiSelective` and use `DynamicSelective` by default


## [v1.17.0] - 2022-04-25

This release focuses on internal algorithm improvements in direction of predictability.

### Changed

* upgrade to 1.60 rust
* fix tour order issue related to break/reload activities
* fix limit violation issue in specific use cases
* improve rosomaxa and customized GSOM implementation
* use a new `Arc::new_cyclic` method to bind multi-single jobs
* fix regression in runtime performance related to greediness of SWAP* heuristic implementation

### Added

* heuristic research playground with algorithm visualizations capabilities


## [v1.16.1] - 2022-03-10

### Added

* stopping by terminal signal
* `minimize-arrival-time` objective to prefer solutions where work is finished earlier.


## [v1.16.0] - 2022-03-03

### Changed

* `breaking`: add required break functionality (experimental)
* update dependencies


## [v1.15.0] - 2022-02-15

### Changed

* `breaking`: rework area constraint


## [v1.14.0] - 2022-01-23

### Changed

* `breaking`: extract rosomaxa crate with generalized heuristic implementation
* update dependencies


## [v1.13.0] - 2021-12-05

### Added

* add `compatibility` property to the job definition
* add new local search operator based on SWAP* algorithm

### Changed

* migrate to 2021 edition
* update dependencies
* remove dependency on `chrono` in favor of `time`
* use variable strategy for leg insertion analysis
* adjust route removal ruin methods to limit a bit amount of removed jobs
* order of initial heuristics


## [v1.12.0] - 2021-11-16

### Added

* a new local search operator: exchange sequence
* a vicinity job clustering: group close jobs in the same stop and visit them differently

### Changed

* update dependencies
* bug fixes


## [v1.11.5] - 2021-09-27

### Added

* a limited support for TSPLIB95 format
* more validation rules for objective usage

### Changed

* change defaults for initial solution building logic
* improve rosomaxa algorithm
* improve tour order objective logic
* update dependencies


## [v1.11.4] - 2021-09-10

### Changed

* fix a memory leak
* update dependencies


## [v1.11.3] - 2021-09-07

### Added

* `analyze clusters` command to cli
* break policy property
* a penalty property for skipping break in `maximize-value` objective

### Changed

* improve clustering removal heuristic
* enhance rules for slow search detection and reduce search radius in case of it
* improve unassigned jobs handling logic
* update dependencies


## [v1.11.2] - 2021-08-22

### Added

* `group` constraint on job in pragmatic format


## [v1.11.1] - 2021-08-17

### Added

* slice recreate method

### Changed

* `breaking`: move tag from task to place level in pragmatic format
* `breaking`: adjust break definition to be consistent with job
* update dependencies


## [v1.11.0] - 2021-08-08

### Added

* a metaheuristic which searches in infeasible solution space
* logic to swap objective with some small probability in rosomaxa algorithm

### Changed

* refactor logging configuration
* change metaheuristic coefficients


## [v1.10.8] - 2021-07-21

### Changed

* validation rule for any relation


## [v1.10.7] - 2021-07-12

### Added

* export validation function


## [v1.10.6] - 2021-06-27

### Added

* logging prefix in config

### Changed

* minor changes in core logic


## [v1.10.5] - 2021-06-20

### Changed

* finalize tour order implementation and make it work on job place level
* minor improvements in pragmatic format logic
* update dependencies

### Removed

* undocumented `hre` format


## [v1.10.4] - 2021-05-15

### Added

* pre/post processing steps for problem and solution
* optimization which moves backward departure time
* coefficient of variation termination criteria is extended to support time period

### Changed

* do not always try to move forward departure time


## [v1.10.3] - 2021-05-03

### Added

* new recreate method: `RecreateWithSkipRandom`

### Changed

* `min-cv` can be used in exploration search phase
* improve rosomaxa algorithm


## [v1.10.2] - 2021-04-28

### Changed

* introduce `min-cv` parameter instead of `cost-variation`
* improved stability of some tests
* bug fixes

### Removed

* `cost-variation` parameter


## [v1.10.1] - 2021-04-20

### Changed

* `breaking`: rename job's `priority` property to `order`
* change default objective behaviour when `value` property is used


## [v1.10.0] - 2021-04-02

This release has breaking changes in pragmatic format and internal apis.

### Added

- new objectives: `minimize-distance` and `minimize-duration`
- new CLI option: `init-size` to control amount of initial solutions to be built built
- travelling duration scale on vehicle profile: it can be used to adjust durations for specific vehicle type

### Changed

- optimize cluster ruin method
- improve unassigned code reason handling
- `breaking`: convert profile property on vehicle type to an object

### Removed

- `type` property from matrix profile


## [v1.9.1] - 2021-03-24

### Added

- maximize value objective

### Changed

- build multiple initial solutions


## [v1.9.0] - 2021-03-19

### Changed

- use dynamic hyper-heuristic by default
- flatten objective functions definition
- rebalance coefficients of recreate methods
- reduce default population selection size


## [v1.8.1] - 2021-02-26

### Added

- a new ruin method which destroys closest routes
- more solution checker rules

### Changed

- rebalance ruin methods

### Fixed

- fix an issue with huge amount of possible permutations in multi job


## [v1.8.0] - 2021-02-07

### Added

- a new mutation operator: decompose search which is used for bigger problem instances
- a new population type: greedy
- `breaking`: introduced hyper-heuristic model
- an experimental dynamic selective hyper-heuristic (WIP)

### Changed

- speedup processing of unassigned jobs


## [v1.7.4] - 2021-01-23

### Changed

- introduced parallelism control options (experimental).


## [v1.7.3] - 2021-01-08

### Changed

- update `hre` format support to v2 version
- update dependencies


## [v1.7.2] - 2020-12-05

### Changed

- update dependencies
- apply minor algorithm changes


## [v1.7.1] - 2020-11-29

This release focuses on improving performance and bug fixing.

### Changed

- use `stale` flag internally to avoid route state updates on non-changed routes

### Removed

- remove unstable push tour departure LS method


## [v1.7.0] - 2020-11-23

This release features a new solution space exploration algorithm called ROSOMAXA: Routing Optimizations
with Self Organizing MAps and eXtrAs (pronounced as "rosomaha", from russian "росомаха" - "wolverine").

### Added

- add and use by default rosomaxa algorithm
- add a new LS method to push tour departure in the future
- add a Local Search mutation
- add farthest insertion heuristic

### Changed

- move Local Search out of Ruin Recreate mutation
- `breaking`: use string as unassigned job reason code


## [v1.6.4] - 2020-10-27

### Added

- tour size constraint which limits amount of job activities per tour


## [v1.6.3] - 2020-10-21

### Added

- introduce dispatch feature to support vehicle dispatching functionality (depot replacement)

## Removed

- `breaking`: removed depot feature

## Changed

- `ExchangeIntraRouteRandom` now removes and reinserts with noise a single random job


## [v1.6.2] - 2020-10-18

### Changed

- `breaking`: job skills are now defined by `allOf`, `oneOf` and `noneOf` conditions
- use `hashbrown` library in `pragmatic` crate
- fixed minor bugs

### Removed

- `config` property from `pragmatic` format


## [v1.6.1] - 2020-10-15

### Added

- `breaks` property in `minimize-unassigned` objective
- dependencies audit by `github actions`

### Changed

- break assignment is made less strict by default. User has certain control on its assignment by the objective
- replaced `uniform_real(0., 1.)` usage with `is_hit` method in `Random` trait
- default parameters of local search operators

### Fixed

- minor tech debt


## [v1.6.0] - 2020-10-14

### Added

- cargo features to build `cli` library without certain dependencies
- proper `k-regret` recreate method
- `recreate-with-perturbation` recreate method
- add `local search` operators to ruin recreate mutation:
    - inter route best
    - inter route random
    - intra route random

### Changed

- renamed regret to `skip-best` method

### Fixed

- some issues in init readers


## [v1.5.0] - 2020-09-07

### Added

- accept location indices for routing matrix

### Changed

- do not generate initial solutions when initial solution supplied

### Fixed

- ruin bug with zero-cost jobs
- population size performance issue
- incorrect checker expectations regarding `vehicleId` template


## v1.0.0 - 2020-04-09

- Initial public release


## v0.0.1 - 2019-08-26

- Initial commit

[Unreleased]: https://github.com/reinterpretcat/vrp/compare/v1.25.0...HEAD
[v1.25.0]: https://github.com/reinterpretcat/vrp/compare/v1.24.0...v1.25.0
[v1.24.0]: https://github.com/reinterpretcat/vrp/compare/v1.23.0...v1.24.0
[v1.23.0]: https://github.com/reinterpretcat/vrp/compare/v1.22.1...v1.23.0
[v1.22.1]: https://github.com/reinterpretcat/vrp/compare/v1.22.0...v1.22.1
[v1.22.0]: https://github.com/reinterpretcat/vrp/compare/v1.21.1...v1.22.0
[v1.21.1]: https://github.com/reinterpretcat/vrp/compare/v1.21.0...v1.21.1
[v1.21.0]: https://github.com/reinterpretcat/vrp/compare/v1.20.0...v1.21.0
[v1.20.0]: https://github.com/reinterpretcat/vrp/compare/v1.19.2...v1.20.0
[v1.19.2]: https://github.com/reinterpretcat/vrp/compare/v1.19.1...v1.90.2
[v1.19.1]: https://github.com/reinterpretcat/vrp/compare/v1.19.0...v1.90.1
[v1.19.0]: https://github.com/reinterpretcat/vrp/compare/v1.18.4...v1.90.0
[v1.18.4]: https://github.com/reinterpretcat/vrp/compare/v1.18.3...v1.18.4
[v1.18.3]: https://github.com/reinterpretcat/vrp/compare/v1.18.2...v1.18.3
[v1.18.2]: https://github.com/reinterpretcat/vrp/compare/v1.18.1..v1.18.2
[v1.18.1]: https://github.com/reinterpretcat/vrp/compare/v1.18.0..v1.18.1
[v1.18.0]: https://github.com/reinterpretcat/vrp/compare/v1.17.0..v1.18.0
[v1.17.0]: https://github.com/reinterpretcat/vrp/compare/v1.16.1..v1.17.0
[v1.16.1]: https://github.com/reinterpretcat/vrp/compare/v1.16.0...v1.16.1
[v1.16.0]: https://github.com/reinterpretcat/vrp/compare/v1.15.0...v1.16.0
[v1.15.0]: https://github.com/reinterpretcat/vrp/compare/v1.14.0...v1.15.0
[v1.14.0]: https://github.com/reinterpretcat/vrp/compare/v1.13.0...v1.14.0
[v1.13.0]: https://github.com/reinterpretcat/vrp/compare/v1.12.0...v1.13.0
[v1.12.0]: https://github.com/reinterpretcat/vrp/compare/v1.11.5...v1.12.0
[v1.11.5]: https://github.com/reinterpretcat/vrp/compare/v1.11.4...v1.11.5
[v1.11.4]: https://github.com/reinterpretcat/vrp/compare/v1.11.3...v1.11.4
[v1.11.3]: https://github.com/reinterpretcat/vrp/compare/v1.11.2...v1.11.3
[v1.11.2]: https://github.com/reinterpretcat/vrp/compare/v1.11.1...v1.11.2
[v1.11.1]: https://github.com/reinterpretcat/vrp/compare/v1.11.0...v1.11.1
[v1.11.0]: https://github.com/reinterpretcat/vrp/compare/v1.10.8...v1.11.0
[v1.10.8]: https://github.com/reinterpretcat/vrp/compare/v1.10.7...v1.10.8
[v1.10.7]: https://github.com/reinterpretcat/vrp/compare/v1.10.6...v1.10.7
[v1.10.6]: https://github.com/reinterpretcat/vrp/compare/v1.10.5...v1.10.6
[v1.10.5]: https://github.com/reinterpretcat/vrp/compare/v1.10.4...v1.10.5
[v1.10.4]: https://github.com/reinterpretcat/vrp/compare/v1.10.3...v1.10.4
[v1.10.3]: https://github.com/reinterpretcat/vrp/compare/v1.10.2...v1.10.3
[v1.10.2]: https://github.com/reinterpretcat/vrp/compare/v1.10.1...v1.10.2
[v1.10.1]: https://github.com/reinterpretcat/vrp/compare/v1.10.0...v1.10.1
[v1.10.0]: https://github.com/reinterpretcat/vrp/compare/v1.9.1...v1.10.0
[v1.9.1]: https://github.com/reinterpretcat/vrp/compare/v1.9.0...v1.9.1
[v1.9.0]: https://github.com/reinterpretcat/vrp/compare/v1.8.1...v1.9.0
[v1.8.1]: https://github.com/reinterpretcat/vrp/compare/v1.8.0...v1.8.1
[v1.8.0]: https://github.com/reinterpretcat/vrp/compare/v1.7.4...v1.8.0
[v1.7.4]: https://github.com/reinterpretcat/vrp/compare/v1.7.3...v1.7.4
[v1.7.3]: https://github.com/reinterpretcat/vrp/compare/v1.7.2...v1.7.3
[v1.7.2]: https://github.com/reinterpretcat/vrp/compare/v1.7.1...v1.7.2
[v1.7.1]: https://github.com/reinterpretcat/vrp/compare/1.7.0...v1.7.1
[v1.7.0]: https://github.com/reinterpretcat/vrp/compare/v1.6.4...1.7.0
[v1.6.4]: https://github.com/reinterpretcat/vrp/compare/v1.6.3...v1.6.4
[v1.6.3]: https://github.com/reinterpretcat/vrp/compare/v1.6.2...v1.6.3
[v1.6.2]: https://github.com/reinterpretcat/vrp/compare/v1.6.1...v1.6.2
[v1.6.1]: https://github.com/reinterpretcat/vrp/compare/v1.6.0...v1.6.1
[v1.6.0]: https://github.com/reinterpretcat/vrp/compare/v1.5.0...v1.6.0
[v1.5.0]: https://github.com/reinterpretcat/vrp/compare/v1.0.0...v1.5.0
