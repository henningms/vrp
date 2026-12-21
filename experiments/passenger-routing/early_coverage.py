"""Replay one earlier shift with unassigned school trips before its current first pickup.

For tagged pickup/delivery plans with one place per task, one indexed matrix and
individual vehicles. This is an offline staffing experiment. It never alters its inputs.
"""

import argparse
import json
import math
import subprocess
from copy import deepcopy
from datetime import datetime, timedelta, timezone
from pathlib import Path
from tempfile import TemporaryDirectory


def instant(value):
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def services(plan):
    result = {}
    for tour in plan["tours"]:
        for stop in tour["stops"]:
            for activity in stop["activities"]:
                kind = activity["type"]
                if kind in ("departure", "arrival"):
                    continue
                if kind not in ("pickup", "delivery") or "jobTag" not in activity:
                    raise ValueError("Expected only tagged pickup and delivery activities")
                key = (activity["jobId"], activity["jobTag"])
                if key in result:
                    raise ValueError("Each task within a job must have a distinct tag")
                time = activity.get("time", {})
                start = time.get("start", stop["time"]["arrival"])
                end = time.get("end", stop["time"]["departure"])
                result[key] = (tour["vehicleId"], tour.get("shiftIndex", 0), start, end)
    return result


def tasks(job):
    for kind, field in (("pickup", "pickups"), ("delivery", "deliveries")):
        for task in job[field]:
            place, = task["places"]
            yield kind, place


def seed_stops(missing):
    # The initial solution reader matches jobs by place, time window and tag.
    # The solver recomputes the schedule, distances and loads from the supplied order.
    for job in missing:
        for kind, place in tasks(job):
            start = place["times"][0][0]
            yield {
                "location": place["location"],
                "time": {"arrival": start, "departure": start},
                "load": [], "distance": 0,
                "activities": [{"jobId": job["id"], "type": kind, "jobTag": place["tag"]}],
            }


def candidates(problem, plan, matrix, last, earliest):
    tours = {tour["vehicleId"]: i for i, tour in enumerate(plan["tours"])}
    size = math.isqrt(len(matrix["distances"]))
    for vi, vehicle in enumerate(problem["fleet"]["vehicles"]):
        if len(vehicle["vehicleIds"]) != 1 or len(vehicle["shifts"]) != 1:
            continue
        ti = tours.get(vehicle["vehicleIds"][0])
        if ti is None or vehicle["costs"].get("perPassenger", 0):
            continue
        shift = vehicle["shifts"][0]
        if instant(shift["start"]["earliest"]) != earliest:
            continue
        first = plan["tours"][ti]["stops"][1]
        distance = matrix["distances"][last * size + first["location"]["index"]]
        if distance >= 0:
            yield distance, vi, ti


def replay(args, directory):
    problem = json.loads(args.problem.read_text())
    plan = json.loads(args.plan.read_text())
    matrix = json.loads(args.matrix.read_text())
    jobs = {job["id"]: job for job in problem["plan"]["jobs"]}
    missing = [jobs[item["jobId"]] for item in plan.get("unassigned", [])]
    if not missing or any(len(job["pickups"]) != 1 or len(job["deliveries"]) != 1 for job in missing):
        raise ValueError("Expected at least one unassigned trip, each with one pickup and one delivery")
    missing.sort(key=lambda job: instant(job["deliveries"][0]["places"][0]["times"][0][1]))
    last = missing[-1]["deliveries"][0]["places"][0]["location"]["index"]
    vehicles = problem["fleet"]["vehicles"]
    earliest = min(instant(shift["start"]["earliest"]) for v in vehicles for shift in v["shifts"])
    early = (earliest - timedelta(minutes=args.earlier_minutes)).astimezone(timezone.utc).isoformat()
    fixed = services(plan)
    scenario, work, seed, output = [directory / f"{name}.json" for name in ("scenario", "work", "seed", "output")]

    def check(source, solution):
        return subprocess.run([args.solver, "check", "pragmatic", "-p", source, "-m", args.matrix,
                               "-s", solution], capture_output=True).returncode == 0

    if not check(args.problem, args.plan):
        raise ValueError("Input plan failed the pragmatic checker")
    best = None
    options = sorted(candidates(problem, plan, matrix, last, earliest))
    for _, vi, ti in options[:args.candidates]:
        trial, initial = deepcopy(problem), deepcopy(plan)
        start = trial["fleet"]["vehicles"][vi]["shifts"][0]["start"]
        start["earliest"] = early
        scenario.write_text(json.dumps(trial))
        # Keep every previously issued service time. Force the trial departure only
        # in the working copy, then check against the full original job windows.
        start["latest"] = early
        for job in trial["plan"]["jobs"]:
            for _, place in tasks(job):
                entry = fixed.get((job["id"], place["tag"]))
                if entry:
                    place["times"] = [[entry[2], entry[2]]]
        work.write_text(json.dumps(trial))
        initial["unassigned"] = []
        stops = initial["tours"][ti]["stops"]
        stops[0]["time"] = {"arrival": early, "departure": early}
        stops[1:1] = seed_stops(missing)
        seed.write_text(json.dumps(initial))
        command = [args.solver, "solve", "pragmatic", work, "-m", args.matrix, "--init-solution",
                   seed, "--fixed-work", "0", "--seed", "17", "--check", "-o", output]
        if subprocess.run(command, capture_output=True).returncode or not check(scenario, output):
            continue
        result = json.loads(output.read_text())
        actual = services(result)
        if result.get("unassigned") or any(actual.get(key) != value for key, value in fixed.items()):
            continue
        margins = []
        for job in missing:
            place = job["deliveries"][0]["places"][0]
            delivered = actual[(job["id"], place["tag"])][2]
            margins.append((instant(place["times"][0][1]) - instant(delivered)).total_seconds())
        if min(margins) < 60 * args.margin_minutes:
            continue
        stats = result["statistic"]
        rank = (stats[args.rank_by], stats["cost"], stats["duration"])
        if best is None or rank < best[0]:
            best = rank, scenario.read_bytes(), output.read_bytes(), margins

    if best is None:
        raise SystemExit(f"No checked full-coverage plan in {min(len(options), args.candidates)} trials")
    (_, cost, duration), instance, solution, margins = best
    print(f"Added {len(missing)} trips, minimum margin {min(margins):.0f} s, "
          f"vehicle minutes {(duration - plan['statistic']['duration']) / 60:+.1f}, "
          f"cost change {cost - plan['statistic']['cost']:+.2f}")
    if args.output:
        args.output.mkdir(mode=0o700, parents=True, exist_ok=False)
        (args.output / "scenario.problem.json").write_bytes(instance)
        (args.output / "scenario.solution.json").write_bytes(solution)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("problem", "matrix", "plan"):
        parser.add_argument(field, type=Path)
    parser.add_argument("--solver", default="target/release/vrp-cli")
    parser.add_argument("--earlier-minutes", type=int, required=True)
    parser.add_argument("--margin-minutes", type=int, default=5)
    parser.add_argument("--candidates", type=int, default=12)
    parser.add_argument("--rank-by", choices=["cost", "duration"], default="cost")
    parser.add_argument("--output", type=Path, help="New private directory for the best checked scenario")
    args = parser.parse_args()
    if args.earlier_minutes <= 0 or args.candidates <= 0 or args.margin_minutes < 0:
        parser.error("Choose positive lead time and candidate count, and a nonnegative margin")
    with TemporaryDirectory() as tmp:
        replay(args, Path(tmp))
