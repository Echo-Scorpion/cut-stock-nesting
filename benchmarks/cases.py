"""Frozen inputs for benchmark and independent checks, in stable order."""
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/"tests"))
from qualify import trials


def standard(index):
    source, = (ROOT/"examples").glob(index+"-*/input.json")
    return json.loads(source.read_text(encoding="utf-8"))


def controls():
    for number in ("02","03","04","05","01"):
        yield number, standard(number), {}
    frame = standard("01")
    frame["stock"] = [dict(frame["stock"][0], length=90)]
    yield "01-90", frame, {}
    yield "02-clamp", standard("02"), {"clamp_end":1}
    yield "12", standard("12"), {}


def generate(seed=1701):
    for i,job in enumerate(trials(seed,60)):
        yield f"{seed}-{job['process']}-{i//5:02}",job,{}
