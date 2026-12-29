"""A read-only ERP boundary example. Pass explicitly released demand and measured stock.

No database, network or inventory commands. Call review_against with freshly read inputs
before showing a preview as current. This is an in-process example for a trusted solver.
"""
import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent


class PlanningError(ValueError):
    pass


class StalePreview(PlanningError):
    pass


def _encode(value):
    return json.dumps(value, ensure_ascii=False, allow_nan=False, sort_keys=True, separators=(",", ":"))


@dataclass(frozen=True)
class Preview:
    """Immutable copies of the exact inputs and the engine response. No live ERP handles."""

    request_json: str
    response_json: str


def _validate(request, response):
    if not isinstance(response, dict) or response.get("plan_only") is not True:
        raise PlanningError("Expected a preview response.")
    if response.get("status") == "invalid":
        raise PlanningError(response.get("error", "Invalid request."))
    if response.get("version") != 1 or not response.get("engine"):
        raise PlanningError("Unsupported response.")
    for key in ("job_id", "unit", "version", "process", "demand_revision", "stock_revision"):
        if response.get(key) != request[key]:
            raise PlanningError(f"Solver returned a different {key}.")
    lines = {r["id"]: r for r in request["parts"]}
    stock = {s["id"]: s for s in request["stock"]}
    pending = {(r["id"], i) for r in lines.values() for i in range(1, r["qty"] + 1)}
    used = set()
    count = 0

    def consume(item):
        pair = item["line"], item["copy"]
        if pair not in pending:
            raise PlanningError("Unknown or duplicate demand copy.")
        pending.remove(pair)
        line = lines[pair[0]]
        if any(line[k] != item[k] for k in ("part", "revision", "order")):
            raise PlanningError("Placement references another part, work order or revision.")
        return line

    for layout in response["layouts"]:
        key = layout["stock_id"]
        if key in used or key not in stock or stock[key]["state"] != "available":
            raise PlanningError("Unknown, repeated or held stock.")
        used.add(key)
        source = stock[key]
        for name in ("kind", "material", "section", "length", "width", "thickness"):
            if source.get(name) != layout.get(name):
                raise PlanningError("Stock metadata changed.")
        if not layout["placements"]:
            raise PlanningError("Opened stock must contain at least one placement.")
        for item in layout["placements"]:
            line = consume(item)
            if any(line.get(k) != source.get(k) for k in ("material", "section", "thickness")):
                raise PlanningError("Stock and demand disagree.")
            count += 1
    for item in response["unplaced"]:
        consume(item)
        if not item.get("reason"):
            raise PlanningError("Missing shortfall reason.")
    missing = len(response["unplaced"])
    expected = "complete" if missing == 0 else "partial" if count else "unplaced"
    if pending or response.get("status") != expected:
        raise PlanningError("Incomplete copy accounting.")
    for name, value in (("requested", count + missing), ("stock_used", len(used)),
                        ("placed", count), ("unplaced", missing)):
        if response["summary"].get(name) != value:
            raise PlanningError(f"Inconsistent {name} total.")


def preview(request: dict, *, native: Path | None = None, timeout: float = 30) -> Preview:
    """Invoke a trusted local build. Carry snapshot references through to the response."""
    payload = _encode(request)
    data = payload.encode("utf-8")
    if len(data) > 1_048_576:
        raise PlanningError("Job exceeds 1 MiB.")
    command = [str(Path(native).resolve()), "-"] if native else ["node", str(ROOT / "cli.cjs"), "-"]
    try:
        run = subprocess.run(command, input=data, capture_output=True, check=True, timeout=timeout)
        result = json.loads(run.stdout.decode("utf-8"))
        _validate(json.loads(payload), result)
    except (OSError, subprocess.SubprocessError, UnicodeError, json.JSONDecodeError, KeyError, TypeError) as exc:
        raise PlanningError(f"Unable to produce a validated preview. {exc}") from exc
    return Preview(payload, _encode(result))


def review_against(saved: Preview, current: dict, *, native: Path | None = None,
                   timeout: float = 30) -> dict:
    """Reconstruct the layout from a separately read, current snapshot.

    A saved string may have been edited after preview(). Matching counts
    and metadata alone cannot validate geometry, the objective or saw steps.
    """
    payload = _encode(current)
    if payload != saved.request_json:
        raise StalePreview("Inputs changed. Withdraw this preview and plan again.")
    trusted = preview(json.loads(payload), native=native, timeout=timeout)
    if trusted.response_json != saved.response_json:
        raise PlanningError("Saved answer differs from checked replay. Withdraw and plan again.")
    return json.loads(trusted.response_json)


def demo():
    args = argparse.ArgumentParser(description="Run a local, read-only preview and stale-input check.")
    args.add_argument("job", nargs="?", type=Path, default=ROOT / "examples/02-tube-bundle/input.json")
    args.add_argument("--native", type=Path, help="Path to the locally built nest-plan executable")
    opts = args.parse_args()
    path = opts.job / "input.json" if opts.job.is_dir() else opts.job
    snapshot = json.loads(path.read_text(encoding="utf-8-sig"))
    saved = preview(snapshot, native=opts.native)
    current = json.loads(saved.request_json)
    result = review_against(saved, current, native=opts.native)
    summary = result["summary"]
    print(f"{result['job_id']} / {result['status']} / {summary['placed']} of {summary['requested']} placed"
          f" / {summary['stock_used']} stock pieces / {summary['unplaced']} unplaced")
    current["stock_revision"] += "-CHANGED"
    try:
        review_against(saved, current)
    except StalePreview as exc:
        print("Simulated stock change detected.", exc)
    else:
        raise AssertionError("A stale preview escaped.")
    print("Preview only. No inventory modified.")


if __name__ == "__main__":
    demo()
