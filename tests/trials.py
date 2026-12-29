"""Deterministic generated jobs, independent geometry checks and a small bar oracle.

Run with Python, Node and Shapely 2. Use --native PATH for cross-runtime comparisons.
The oracle enumerates every assignment of up to six distinct cuts into three bars.
It checks the lowest opened-bar count when all copies can be placed on full stock.
"""
import argparse
from itertools import product
from pathlib import Path
from random import Random
import json
import subprocess

from inspect_layout import ROOT, inspect, ticks

BRIDGE = r"""
const fs = require("node:fs");
const engine = require("./web/bridge.js").loadCutstock(fs.readFileSync("web/cutstock.wasm"));
const jobs = JSON.parse(fs.readFileSync(0,"utf8"));
process.stdout.write(JSON.stringify(jobs.map(j=>engine.plan(j))));
"""


def make(rng, process, number):
    bar = process == "linear"
    panel = process == "panel"
    job = dict(version=1, job_id=f"GENERATED-{number}", demand_revision="D1", stock_revision="S1",
               process=process, unit="mm", stock=[], parts=[],
               policy=dict(kerf=rng.choice([1, 2, 3, 3.125]), edge=rng.choice([0, 1, 2.5]),
                           web=0 if bar or panel else rng.choice([0, 1.25, 2]),
                           prefer_remnants=True, search="multi"))
    for n in range(3):
        stock = dict(id=f"S{n}", material="M1", kind="full", state="available",
                     length=rng.randint(60, 110))
        if bar:
            stock.update(section="EX-10")
        else:
            stock.update(width=rng.randint(40, 85), thickness=3)
            if n == 1:
                stock["kind"] = "remnant"
            if n == 2:
                stock["state"] = rng.choice(["available", "held"])
        job["stock"].append(stock)
    for n in range(rng.randint(2, 6)):
        a, b = rng.randint(12, 75), rng.randint(12, 55)
        part = dict(id=f"L{n}", material="M1", order=f"WO-{n%2}", part=f"P{n}", revision="B",
                    qty=1 if bar else rng.randint(1, 2))
        if bar:
            part.update(length=a, section="EX-10")
        elif panel:
            part.update(length=a, width=b, thickness=3, angles=rng.choice([[0], [90], [0, 90]]))
        else:
            # Triangles, trapezoids, inside corners, and rectangles with or without openings.
            shapes = [
                [[0, 0], [a, 0], [0, b]],
                [[0, 0], [a, 0], [a - 4, b], [4, b]],
                [[0, 0], [a, 0], [a, 5], [5, 5], [5, b], [0, b]],
                [[0, 0], [a, 0], [a, b], [0, b]],
            ]
            shape = rng.choice(shapes)
            part.update(thickness=3, angles=rng.choice([[0], [90], [0, 180], [0, 90, 180, 270]]),
                        outline=shape)
            if shape == shapes[-1] and rng.choice([True, False]):
                part["holes"] = [[[2, 2], [6, 2], [6, 6], [2, 6]]]
            if rng.choice([True, False]):
                shape.reverse()
        job["parts"].append(part)
    return job


def minimum_bars(job):
    parts = [ticks(p["length"]) for p in job["parts"]]
    available = [ticks(s["length"]) - 2 * ticks(job["policy"]["edge"]) for s in job["stock"]]
    kerf = ticks(job["policy"]["kerf"])
    best = None
    for slots in product(range(len(available)), repeat=len(parts)):
        used = set(slots)
        if best is not None and len(used) >= best:
            continue
        for bar in used:
            lens = [x for x, slot in zip(parts, slots) if slot == bar]
            tail = available[bar] - sum(lens) - kerf * (len(lens) - 1)
            if tail < 0 or 0 < tail < kerf:
                break
        else:
            best = len(used)
    return best


def run():
    parser = argparse.ArgumentParser()
    parser.add_argument("--seed", type=int, default=1701)
    parser.add_argument("--rounds", type=int, default=20)
    parser.add_argument("--native", type=Path)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    rng = Random(args.seed)
    jobs = [make(rng, mode, i) for i in range(args.rounds)
            for mode in ("linear", "panel", "laser", "plasma", "waterjet")]
    answers = json.loads(subprocess.check_output(["node", "-e", BRIDGE], cwd=ROOT,
                                                input=json.dumps(jobs).encode(), timeout=300))
    feasible = 0
    for req, answer in zip(jobs, answers, strict=True):
        try:
            if args.native:
                native = json.loads(subprocess.check_output([str(args.native.resolve()), "-"],
                                    input=json.dumps(req).encode(), timeout=30))
                assert native == answer
            inspect(req, answer)
            if req["process"] == "linear":
                best = minimum_bars(req)
                assert (best is None) == (answer["status"] != "complete")
                if best is not None:
                    feasible += 1
                    assert answer["summary"]["stock_used"] == best
        except Exception:
            print("Reproduce with", json.dumps(req))
            raise
    print(f"Checked {len(jobs)} jobs with seed {args.seed}, including {args.rounds} exhaustive bar comparisons.")
    print(f"{feasible} complete generated bar jobs matched the minimum stock count.")
    if args.native:
        print("All native and WebAssembly responses matched.")


if __name__ == "__main__":
    run()
