"""Run with python -B -m unittest discover -s tests from the project root."""
from copy import deepcopy
import json
import unittest

from erp_preview import ROOT, Preview, PlanningError, StalePreview, preview, review_against


def job(key):
    path, = (ROOT / "examples").glob(f"{key}-*/input.json")
    return json.loads(path.read_text(encoding="utf-8"))


class TestBoundary(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.request = job("04")
        cls.saved = preview(cls.request)

    def test_same_snapshot(self):
        now = dict(reversed(list(self.request.items())))
        response = review_against(self.saved, now)
        self.assertEqual(response["status"], "complete")
        self.assertTrue(response["plan_only"])
        response["status"] = "invalid"
        self.assertEqual(review_against(self.saved, now)["status"], "complete")

    def test_stale_preview(self):
        current = deepcopy(self.request)
        current["stock_revision"] = "updated"
        with self.assertRaises(StalePreview):
            review_against(self.saved, current)
        for path, value in [
            (["demand_revision"], "REV-2"), (["parts", 0, "qty"], 2),
            (["stock", 0, "state"], "held"), (["parts", 0, "outline", 0, 0], 1),
            (["policy", "web"], 9), (["parts", 0, "revision"], "NEW"),
        ]:
            current = deepcopy(self.request)
            obj = current
            for key in path[:-1]:
                obj = obj[key]
            obj[path[-1]] = value
            with self.assertRaises(StalePreview):
                review_against(self.saved, current)

    def test_reject_inconsistent_response(self):
        for key, value in (("plan_only", False), ("job_id", "OTHER"), ("layouts", [])):
            result = json.loads(self.saved.response_json)
            result[key] = value
            with self.assertRaises(PlanningError):
                review_against(Preview(self.saved.request_json, json.dumps(result)), self.request)
        result = json.loads(self.saved.response_json)
        result["layouts"][0]["placements"] *= 2
        with self.assertRaises(PlanningError):
            review_against(Preview(self.saved.request_json, json.dumps(result)), self.request)

    def test_shortage_remains_visible(self):
        for key, status in [("06", "partial"), ("14", "unplaced")]:
            req = job(key)
            answer = review_against(preview(req), req)
            self.assertEqual(answer["status"], status)
            self.assertGreater(len(answer["unplaced"]), 0)

    def test_altered_geometry_cut_steps_and_optimization_cannot_be_replayed(self):
        for key, change in (
            ("04", lambda r: r["layouts"][0]["placements"][0]["bounds"].update(x=99)),
            ("04", lambda r: r["layouts"][0]["placements"][0].update(angle=180)),
            ("02", lambda r: r["layouts"][0]["cuts"].reverse()),
            ("02", lambda r: r["summary"].update(unused=0)),
        ):
            with self.subTest(key=key, change=change):
                request = job(key)
                saved = preview(request)
                result = json.loads(saved.response_json)
                change(result)
                altered = json.dumps(result,ensure_ascii=False,sort_keys=True,separators=(",",":"))
                self.assertNotEqual(altered,saved.response_json)
                with self.assertRaises(PlanningError):
                    review_against(Preview(saved.request_json,altered),request)
        request = job("02")
        multi = preview(request)
        quick = deepcopy(request)
        quick["policy"]["search"] = "quick"
        with self.assertRaises(PlanningError):
            review_against(Preview(multi.request_json, preview(quick).response_json), request)

    def test_invalid(self):
        with self.assertRaises(PlanningError):
            preview(job("17"))
