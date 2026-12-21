"""Generate a deterministic synthetic accessible transport problem and matching matrix."""

import argparse
import json
import math
import random
from datetime import datetime, timedelta, timezone
from pathlib import Path


def timestamp(seconds):
    start = datetime(2026, 1, 5, 7, tzinfo=timezone.utc)
    return (start + timedelta(seconds=seconds)).isoformat().replace("+00:00", "Z")


def task(index, duration, earliest, latest, demand):
    place = {
        "location": {"index": index},
        "tag": f"at{index}",
        "duration": duration,
        "times": [[timestamp(earliest), timestamp(latest)]],
    }
    return {"places": [place], "demand": demand}


def trip(i, requested, times, size):
    lift = i % 4 == 0
    passengers = 2 if i % 9 == 0 else 1
    demand = [passengers, int(lift)]
    pickup, delivery = i + 5, i % 4 + 1
    if i % 3 == 2:
        pickup, delivery = delivery, pickup

    direct = times[pickup * size + delivery]
    boarding = 240 if lift else 60
    arrival = requested + boarding + direct
    collect = task(pickup, boarding, requested - 300, requested + 900, demand)
    collect["places"][0]["requestedTime"] = timestamp(requested)
    job = {
        "id": f"trip{i}",
        "pickups": [collect],
        "deliveries": [task(delivery, 180 if lift else 45, arrival - 180, arrival + 1800, demand)],
        "maxRideDuration": direct + 900,
        "passengers": passengers,
    }
    if lift:
        job.update(skills={"allOf": ["lift"]}, lifoTag="chair")
    if i % 13 == 0:
        job["rideStopLimits"] = {"pickups": 0}
    if i % 19 == 0:
        job["soloRiding"] = True
    return job


def vehicles(label, count, lift, fare):
    layouts = [[5, 0], [4, 1], [3, 2]] if lift else [[4, 0]]
    shift = {
        "start": {"earliest": timestamp(0), "location": {"index": 0}},
        "end": {"latest": timestamp(16000), "location": {"index": 0}},
    }
    return {
        "typeId": label,
        "vehicleIds": [f"{label}_{i}" for i in range(count)],
        "profile": {"matrix": "car"},
        "shifts": [shift],
        "capacityConfigurations": [{"capacities": layout} for layout in layouts],
        "costs": {"fixed": 25, "time": 0.005, "distance": 0.001, "perPassenger": fare},
        "skills": ["lift"] if lift else [],
        "lifoTags": ["chair"] if lift else [],
    }


def generate():
    rng = random.Random(31415)
    # One depot, four shared destinations, 120 individual addresses.
    places = [(50, 50), (30, 35), (70, 30), (68, 70), (32, 66)]
    places.extend((rng.randrange(100), rng.randrange(100)) for _ in range(120))
    distances = [round(math.dist(a, b) * 110) for a in places for b in places]
    times = [round(distance / 8) for distance in distances]
    jobs = [
        trip(i, 1000 + (i // 20) * 1800 + rng.randrange(25) * 60, times, len(places))
        for i in range(120)
    ]
    fleet = [vehicles("car", 5, False, 0), vehicles("van", 4, True, 0), vehicles("taxi", 30, True, 500)]
    problem = {
        "plan": {"jobs": jobs},
        "fleet": {"vehicles": fleet, "profiles": [{"name": "car"}]},
        "objectives": [
            {"type": "minimize-unassigned"},
            {
                "type": "multi-objective",
                "strategy": {"name": "weighted-sum", "weights": [1, 5 / 60, 3]},
                "objectives": [
                    {"type": "minimize-cost"},
                    {"type": "minimize-job-duration"},
                    {"type": "match-requested-time", "earlyPenalty": 0.5, "latePenalty": 1},
                ],
            },
        ],
    }
    return problem, {"profile": "car", "travelTimes": times, "distances": distances}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="Directory for tt.problem.json and tt.matrix.json")
    output = parser.parse_args().output
    output.mkdir(parents=True, exist_ok=True)
    problem, matrix = generate()
    (output / "tt.problem.json").write_text(json.dumps(problem))
    (output / "tt.matrix.json").write_text(json.dumps(matrix))
