"""Frozen coverage gate. Every material result is checked before scoring.

The original and new methods receive identical jobs in both runtimes. Never
compare yield when either answer is partial. This is not a timing benchmark.
"""
import argparse
from collections import Counter, defaultdict
from decimal import Decimal
from itertools import product
import json
from pathlib import Path
from random import Random
import subprocess

from inspect_layout import ROOT, inspect, ticks
from trials import make

MODES = ("linear", "panel", "laser", "plasma", "waterjet")
BRIDGE = """
const fs = require("node:fs");
const engine = require("./web/bridge.js").loadCutstock(fs.readFileSync("web/cutstock.wasm"));
for(const line of fs.readFileSync(0,"utf8").trim().split("\\n")){
  const job=JSON.parse(line);
  console.log(job.review_version?engine.reviewText(line):engine.planText(line));
}
"""


def trials(seed, rounds):
    rng = Random(seed)
    return [make(rng, mode, i) for i in range(rounds) for mode in MODES]


def batch(command, jobs):
    data = "".join(json.dumps(j, separators=(",", ":"), allow_nan=False)+"\n" for j in jobs)
    output = subprocess.check_output(command, input=data.encode(), cwd=ROOT, timeout=600)
    answers = [json.loads(s) for s in output.splitlines()]
    assert len(answers) == len(jobs)
    return answers


def exact_bar(job):
    """Enumerate omissions. Track preferred yield separately from minimum gross."""
    lens = [ticks(p["length"]) for p in job["parts"] for _ in range(p["qty"])]
    stocks = [ticks(s["length"]) for s in job["stock"]]
    kerf, edge = ticks(job["policy"]["kerf"]), ticks(job["policy"]["edge"])
    best = (len(lens), sum(lens), 0, 0, 0)
    least_full_gross = None
    for assignment in product(range(-1, len(stocks)), repeat=len(lens)):
        missed = assignment.count(-1)
        if missed > best[0]:
            continue
        need = [0]*len(stocks)
        short = 0
        for length, stock in zip(lens, assignment, strict=True):
            if stock < 0:
                short += length
            else:
                need[stock] += length+kerf
        gross = fresh = count = 0
        for size, used, row in zip(stocks, need, job["stock"], strict=True):
            if not used:
                continue
            if row["state"] != "available":
                break
            count += 1
            fresh += int(job["policy"]["prefer_remnants"] and row["kind"]=="full")
            gross += size
            excess = size-2*edge-used
            if excess < 0 and excess != -kerf:
                break
        else:
            best = min(best, (missed, short, fresh, gross, count))
            if not missed and (least_full_gross is None or gross < least_full_gross):
                least_full_gross = gross
    return best, least_full_gross


def check_report(job, result):
    report, plan = result["report"], result["plan"]
    assert result["plan_only"] is True and result["review_version"] == 1
    assert len(result["plan_id"]) == 64
    assert report["measure_unit"] == plan["summary"]["measure_unit"]
    parts = {p["id"]: p for p in job["parts"]}
    quantities = Counter()
    per_order = defaultdict(lambda: [0, Decimal(0)])
    net = Decimal(0)
    for board, stock in zip(plan["layouts"], report["stock"], strict=True):
        assert board["stock_id"] == stock["stock_id"]
        board_net = Decimal(0)
        for p in board["placements"]:
            line = parts[p["line"]]
            if "outline" in p:
                def area(ring):
                    return abs(sum(ticks(a)*ticks(d)-ticks(b)*ticks(c)
                                   for (a,b),(c,d) in zip(ring,ring[1:]+ring[:1])))

                twice = area(line["outline"])-sum(area(h) for h in line.get("holes", []))
                measure = Decimal(twice)/2000000
            else:
                measure = Decimal(str(line["length"]))*Decimal(str(line.get("width", 1)))
            board_net += measure
            quantities[p["line"]] += 1
            item = per_order[p["order"], board["stock_id"]]
            item[0] += 1
            item[1] += measure
        assert Decimal(stock["net"]) == board_net
        assert Decimal(stock["gross"]) == Decimal(stock["unused"]) + board_net
        net += board_net
    lines = set()
    assert net == sum(Decimal(o["net"]) for o in report["orders"])
    for order in report["orders"]:
        assert order["placed"] + order["missing"] == order["requested"]
        assert order["placed"] == sum(l["placed"] for l in order["lines"])
        assert order["requested"] == sum(l["requested"] for l in order["lines"])
        assert Decimal(order["net"]) == sum(Decimal(l["net"]) for l in order["lines"])
        assert Decimal(order["net"]) == sum(Decimal(s["net"]) for s in order["stock"])
        for entry in order["lines"]:
            key = entry["line"]
            assert key not in lines
            lines.add(key)
            assert entry["placed"] == quantities[key]
            assert entry["requested"] == entry["missing"]+entry["placed"] == parts[key]["qty"]
            assert parts[key]["order"] == order["order"]
            for attr in ("part", "revision"):
                assert entry[attr] == parts[key][attr]
        for stock in order["stock"]:
            assert per_order.pop((order["order"], stock["stock_id"])) == [stock["placed"], Decimal(stock["net"])]
    assert lines == set(parts) and not per_order


def qualify(native, seed, rounds):
    jobs = trials(seed, rounds)
    inputs = [dict(review_version=1, request=job) for job in jobs]
    multi = batch([native, "--lines"], jobs)
    proposed = batch([native, "--review-lines"], inputs)
    wasm = batch(["node", "-e", BRIDGE], jobs+inputs)
    rows = []
    for i, (job, ref, result) in enumerate(zip(jobs, multi, proposed, strict=True)):
        mode = job["process"]
        try:
            assert ref == wasm[i], "v1 runtime difference"
            assert result == wasm[i+len(jobs)], "review runtime difference"
            plan = result["plan"]
            inspect(job, ref)
            inspect(job, plan)
            check_report(job, result)
            a,b = ref["summary"],plan["summary"]
            if mode == "linear":
                optimum, least_gross = exact_bar(job)
                fresh = b["full_used"] if job["policy"]["prefer_remnants"] else 0
                total = sum(p["qty"]*ticks(p["length"]) for p in job["parts"])
                assert (b["unplaced"], total-ticks(b["net"]), fresh,
                        ticks(b["gross"]), b["stock_used"]) == optimum
                assert result["gross_optimum_proven"] == (optimum[0]==0 and optimum[3]==least_gross)
            rows.append(dict(seed=seed, mode=mode, index=i//len(MODES), method=result["method"],
                             requested=a["requested"], multi_placed=a["placed"], placed=b["placed"],
                             multi_gross=a["gross"], gross=b["gross"], multi_net=a["net"], net=b["net"],
                             limited=plan["search"]["budget_reached"], proven=result["gross_optimum_proven"]))
        except Exception:
            print("Reproduce with", json.dumps(job), flush=True)
            raise
    for mode in MODES:
        group = [r for r in rows if r["mode"] == mode]
        full = [r for r in group if r["placed"] == r["requested"] == r["multi_placed"]]
        delta = sum(r["placed"]-r["multi_placed"] for r in group)
        print(seed, mode, "copies gained", delta, "coverage regressions",
              [r["index"] for r in group if r["placed"] < r["multi_placed"]],
              "both complete", len(full), "lower gross", sum(r["gross"]<r["multi_gross"] for r in full),
              "higher gross", [r["index"] for r in full if r["gross"]>r["multi_gross"]],
              "gross proofs", sum(r["proven"] for r in group), flush=True)
    return rows


def run():
    parser=argparse.ArgumentParser()
    parser.add_argument("--native", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=60)
    parser.add_argument("--seed", type=int, action="append")
    parser.add_argument("--output", type=Path)
    args=parser.parse_args()
    if not __debug__ or args.rounds<1:
        parser.error("Use enabled assertions and a positive number of rounds.")
    rows=[]
    for seed in args.seed or [1701,28013]:
        rows.extend(qualify(str(args.native.resolve()),seed,args.rounds))
    if args.output:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(rows,sort_keys=True,separators=(",",":"))+"\n",encoding="utf8")
    assert all(r["placed"]>=r["multi_placed"] for r in rows), "per-job coverage regression"
    print("Verified",len(rows),"jobs, exact order accounting, native/Wasm parity and every per-job coverage floor.")


if __name__=="__main__":
    run()
