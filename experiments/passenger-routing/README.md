# Passenger routing experiments

Run these examples from the repository root. The scripts use the Python standard library.
Build the CLI with `cargo build --release --locked -p vrp-cli --bin vrp-cli`.

## Compare two schedules

Generate a synthetic 120-trip problem with flexible wheelchair layouts, lift requirements,
companions included in seat demand, solo trips and limits on intermediate pickups.

```sh
python3 experiments/passenger-routing/tt.py target/tt
target/release/vrp-cli solve pragmatic target/tt/tt.problem.json -m target/tt/tt.matrix.json \
  --fixed-work 1024 --initial-max-size 1 --construction-job-cap 8 --seed 17 \
  --check -o target/tt/plan.json
target/release/vrp-cli solve pragmatic target/tt/tt.problem.json -m target/tt/tt.matrix.json \
  --init-solution target/tt/plan.json --fixed-work 0 --seed 17 \
  --check -o target/tt/control.json
target/release/vrp-cli solve pragmatic target/tt/tt.problem.json -m target/tt/tt.matrix.json \
  --init-solution target/tt/plan.json --fixed-work 0 --seed 17 \
  --optimize-passenger-runs --optimize-boarding --check -o target/tt/candidate.json
```

Compare the two replays because importing a plan can reschedule its original windows.
Check coverage first. Compare vehicle assignments, pickup service times, time on board,
delivery margins, driving, waiting and total cost. The checker can accept a feasible
plan that still has unassigned trips.

Run exchanges can change vehicles. Use boarding alone when assignments must stay fixed.
Both options are intended for planning before communicating pickup times. See the
[passenger scheduling guide](../../docs/src/concepts/pragmatic/problem/jobs.md#passenger-schedules-before-dispatch).

Rust callers can enable run exchanges with `Solver::with_passenger_run_optimization()`
before `solve()`. To shift boarding, call
`vrp_pragmatic::core::solver::processing::optimize_boarding(&problem, &mut solution)`
on the core problem and solution before writing the pragmatic output.

## Test an earlier vehicle start

For a separate school plan with unassigned trips, try adding them in delivery deadline
order before one vehicle's first pickup. This assumes one indexed matrix, unique task
tags within each job, one place per task and one pickup and delivery per unassigned trip.
The script considers active vehicles with a single ID per type, one shift at the earliest
fleet start and no per-passenger fee. It ranks candidates by distance from the last
added delivery to the first existing stop before testing the requested number of vehicles.

```sh
python3 experiments/passenger-routing/early_coverage.py problem.json matrix.json plan.json \
  --earlier-minutes 30 --margin-minutes 5 --candidates 12 --rank-by duration
```

The script checks the original plan and trials in temporary files. It accepts only full
coverage with the requested delivery margin for new trips and unchanged vehicles and
service times for existing trips. It rechecks the result with the original job windows
and the earlier vehicle availability. Use `--rank-by cost` to prefer lower modeled cost.
Use `--output` with a new private directory to retain the selected scenario and plan.

An unsuccessful search does not establish infeasibility. Before adopting a scenario,
verify shift availability, travel to the first pickup and the cost of extra working time.
