"""Challenge the scorer without loading an optional competitor binary."""
from copy import deepcopy
import json
import unittest

from admission import Rejected, admit, local_boards
from analyze import case_result, summarize
from bounds import independently_minimal
from cases import ROOT, standard
from strip import boards as strip_boards, instance


class Evidence(unittest.TestCase):
    def test_incomplete_demand_cannot_improve_yield_or_speed(self):
        rows = self.match()
        for r in rows["optimized"]:
            r["score"]["placed"] = 5
        record = self.compare(rows)
        self.assertEqual(record["yield_result"], "coverage_loss")
        summary = summarize([record])
        self.assertIsNone(summary["relative_reduction"])
        self.assertIsNone(summary["speedup"])
        self.assertFalse(any(summary["thresholds_on_matched_cases"].values()))

    def match(self):
        job = standard("02")
        path, = (ROOT/"expected").glob("02-*.json")
        baseline = json.loads(path.read_bytes())
        base = admit(job,local_boards(job,dict(plan=baseline,plan_only=True)))
        def samples(wall):
            return [dict(score=deepcopy(base), wall_ns=wall, calls=1, cpu_ns=0,
                         rejected=None, proven=True) for i in range(5)]
        groups = dict(optimized=samples(5), alternative=samples(14))
        for name, data in groups.items():
            for r in data:
                r["solver"] = name
        return groups

    def compare(self, rows):
        return case_result("02",standard("02"),{},rows,True,False)

    def test_zero_cpu_observations_and_material_ties_do_not_count_as_savings(self):
        record = self.compare(self.match())
        result = summarize([record])
        self.assertEqual(record["yield_result"],"optimal_tie")
        self.assertEqual(result["relative_reduction"],0)
        self.assertEqual(record["speed"],"faster")
        self.assertIsNone(result["cpu_efficiency"])
        self.assertFalse(result["thresholds_on_matched_cases"]["cpu"])
        self.assertFalse(result["thresholds_on_matched_cases"]["material"])

    def test_minimum_limits_material_savings_without_waiving_the_gate(self):
        cases=[self.compare(self.match())]
        report=summarize(cases)
        self.assertEqual(cases[0]["gross_lower_bound_ticks"],12_000_000)
        self.assertEqual(report["reduction_ceiling"],0)
        self.assertEqual(report["rival_at_minimum"],1)
        self.assertTrue(report["material_target_impossible_on_matched"])
        self.assertFalse(report["thresholds_on_matched_cases"]["material"])
        empty=summarize([])
        self.assertIsNone(empty["reduction_ceiling"])
        self.assertFalse(empty["material_target_impossible_on_matched"])

    def test_smaller_possible_set_keeps_an_unproved_tie_open(self):
        job=standard("02")
        job["policy"].update(kerf=1,edge=0)
        job["stock"]=[dict(job["stock"][0],id=str(i),length=size) for i,size in enumerate((99,100,200))]
        job["parts"]=[dict(job["parts"][0],qty=1,length=100)]
        groups=self.match()
        board=dict(stock=2,parts=[(0,0,0,0)],cuts=[("x",100000,(0,0,200000,1))])
        for entries in groups.values():
            for row in entries:
                row["score"]=admit(job,[board])
        record=case_result("smaller",job,{},groups,True,False)
        self.assertEqual(record["yield_result"],"unproven_tie")
        self.assertEqual(record["gross_lower_bound_ticks"],100000)
        summary=summarize([record])
        self.assertEqual(summary["reduction_ceiling"],1)
        self.assertFalse(summary["material_target_impossible_on_matched"])
        self.assertFalse(summary["thresholds_on_matched_cases"]["material"])

        # No relative saving exists on an exact zero-waste baseline.
        for row in groups["alternative"]:
            row["score"]=admit(job,[dict(stock=1,parts=[(0,0,0,0)],cuts=[])])
        zero=summarize([case_result("zero",job,{},groups,True,False)])
        self.assertIsNone(zero["reduction_ceiling"])
        self.assertEqual(zero["rival_at_minimum"],1)
        self.assertEqual(zero["zero_rival_waste"],1)
        self.assertTrue(zero["material_target_impossible_on_matched"])

    def test_fastest_and_most_efficient_may_be_different_entrants(self):
        groups = self.match()
        groups["other"] = deepcopy(groups["alternative"])
        for r in groups["alternative"]:
            r["cpu_ns"] = 120_000_000
        for r in groups["other"]:
            r.update(wall_ns=6,solver="other",cpu_ns=130_000_000)
        groups["other"][0]["wall_ns"] = 4
        item = self.compare(groups)
        self.assertEqual(item["speed"], "overlap")
        self.assertEqual(item["fastest_name"], "other")
        self.assertEqual(item["efficient_name"], "alternative")

    def test_failed_trial_is_not_a_stable_timing_result(self):
        rows = self.match()
        rows["alternative"][1].update(rejected="timeout",score=None)
        self.assertEqual(self.compare(rows)["speed"],"unmatched")
        rows["alternative"] = rows["alternative"][1:2]*5
        self.assertEqual(self.compare(rows)["yield_result"],"unmatched")

    def test_single_round_cannot_establish_a_speed_win(self):
        rows = {k:v[:1] for k,v in self.match().items()}
        self.assertEqual(self.compare(rows)["speed"],"insufficient_rounds")

    def test_strip_turn_reflection_and_original_size(self):
        job = standard("04")
        raw = instance(job)
        self.assertEqual(raw["strip_height"],82000)
        self.assertEqual(instance(job,2)["strip_height"],82004)
        self.assertEqual(raw["items"][0]["orientation"]["rotation"]["angles"], [0])
        inputs = [{"item_id":id,"transformation":{"rotation":0,"translation":[x,y]}}
                  for id,x,y in [(0,99,55),(1,34099,26055)]]
        candidate = dict(layout=dict(placed_items=inputs))
        self.assertEqual(admit(job,strip_boards(job,candidate))["placed"],2)
        for key,value in (("rotation",False),("translation",[False,True])):
            bad=deepcopy(candidate)
            bad["layout"]["placed_items"][0]["transformation"][key] = value
            with self.subTest(key=key), self.assertRaises(Rejected):
                strip_boards(job,bad)
        inputs[0]["transformation"]["reflected"] = True
        with self.assertRaises(Rejected):
            strip_boards(job,candidate)
        inputs[0]["transformation"].update(reflected=False,rotation=90)
        with self.assertRaises(Rejected):
            strip_boards(job,candidate)
        inputs[0]["transformation"].update(rotation=0)
        inputs[1]["transformation"]["translation"][0] -= 1
        with self.assertRaises(Rejected):
            admit(job,strip_boards(job,candidate))

    def baseline(self,index):
        job = standard(index)
        path, = (ROOT/"expected").glob(index+"-*.json")
        return job, dict(plan=json.loads(path.read_bytes()),plan_only=True)

    def test_json_round_trip_of_saw_evidence(self):
        for index in ("02","03"):
            job, result = self.baseline(index)
            boards = local_boards(job,result)
            self.assertEqual(admit(job,boards),admit(job,json.loads(json.dumps(boards))))

    def test_non_tick_evidence_is_rejected(self):
        job,result = self.baseline("02")
        def alternate(kind):
            boards = local_boards(job,result)
            board = boards[0]
            if kind=="cut":
                axis,at,before = board["cuts"][0]
                board["cuts"][0] = (axis,at+0.5,before)
            if kind=="origin":
                line,angle,x,y = board["parts"][0]
                board["parts"][0] = (line,angle,float(x),y)
            if kind=="stock":
                board["stock"] = False
            return boards
        for kind in ("cut","origin","stock"):
            with self.subTest(kind=kind), self.assertRaises(Rejected):
                admit(job,alternate(kind))

    def test_reported_stock_and_geometry_match_transform(self):
        job,result = self.baseline("04")
        for key in ("outline","bounds","length","material","holes"):
            changed = deepcopy(result)
            board = changed["plan"]["layouts"][0]
            first = board["placements"][0]
            if key=="bounds":
                first[key]["length"] = 99999
            elif key in ("length","material"):
                board[key] = 99999
            else:
                first[key] = [[0,0]]*3 if key=="outline" else [[[0,0]]*3]
            with self.subTest(key=key), self.assertRaises(Rejected):
                local_boards(job,changed)

    def test_euclidean_gap_just_below_one_tick(self):
        j = standard("04")
        j["policy"].update(edge=0,kerf=.001,web=0)
        j["stock"][0].update(length=200,width=2)
        shapes = [[[0,0],[100,0],[100,.001]],[[0,0],[100,.001],[0,.001]]]
        j["parts"] = [dict(j["parts"][0],id=str(i),qty=1,outline=ring,holes=[]) for i,ring in enumerate(shapes)]
        board = dict(stock=0,cuts=[],parts=[(0,0,0,0),(1,0,0,1)])
        with self.assertRaises(Rejected):
            admit(j,[board])
        board["parts"][1] = (1,0,0,2)
        self.assertEqual(admit(j,[board])["placed"],2)

    def test_different_gross_with_indistinguishable_float_is_a_loss(self):
        j = standard("04")
        j["parts"] = [dict(j["parts"][0],qty=1)]
        j["stock"] = [dict(j["stock"][0],id=str(i),length=w,width=h) for i,(w,h) in enumerate(
            [(99999.995,99999.995),(99999.994,99999.996)])]
        groups = self.match()
        for i,rows in enumerate(groups.values()):
            score = admit(j,[dict(stock=i,cuts=[],parts=[(0,0,5000,5000)])])
            for row in rows:
                row["score"] = score
        item = case_result("tick",j,{},groups,True,False)
        self.assertEqual(item["yield_result"],"material_loss")
        self.assertFalse(item["independent_minimum"])

    def test_one_intermittent_entrant_cannot_vanish_from_time_gate(self):
        groups = self.match()
        groups["other"] = deepcopy(groups["alternative"])
        for r in groups["other"]:
            r.update(wall_ns=1,solver="other")
        groups["other"][1].update(rejected="timeout",score=None)
        item = self.compare(groups)
        self.assertIn("other",item["inconclusive_timing"])
        self.assertFalse(summarize([item])["thresholds_on_matched_cases"]["speed"])

    def test_a_stable_faster_rival_survives_an_unrelated_timeout(self):
        groups = self.match()
        groups["other"] = deepcopy(groups["alternative"])
        for r in groups["other"]:
            r.update(wall_ns=1,solver="other")
        groups["alternative"][1].update(rejected="timeout",score=None)
        item = self.compare(groups)
        self.assertEqual(item["speed"],"slower")
        self.assertIn("alternative",item["inconclusive_timing"])
        self.assertEqual(summarize([item])["speed_losses"],["02"])

    def test_numeric_thickness_spelling_keeps_a_single_grade(self):
        rows=[]
        for thickness,demand,local,rival in ((3,99,100,200),(3.0,5000,10000,10000)):
            job=standard("03")
            job["policy"].update(edge=0,kerf=1,prefer_remnants=False)
            job["parts"]=[dict(job["parts"][0],thickness=thickness,length=demand,width=1,qty=1,angles=[0])]
            job["stock"]=[dict(job["stock"][0],id=str(i),length=length,thickness=thickness,width=1)
                          for i,length in enumerate([local,rival])]
            groups=self.match()
            for i,samples in enumerate(groups.values()):
                board=dict(stock=i,parts=[(0,0,0,0)],cuts=[("x",demand*1000,(0,0,(local,rival)[i]*1000,1000))])
                for sample in samples:
                    sample["score"]=admit(job,[board])
            rows.append(case_result(str(demand),job,{},groups,True,False))
        summary=summarize(rows)
        self.assertEqual(len(summary["by_grade"]),1)
        self.assertAlmostEqual(summary["relative_reduction"],100/5101)
        self.assertTrue(summary["material_target_impossible_on_matched"])
        self.assertFalse(summary["thresholds_on_matched_cases"]["material"])

    def test_panel_proof_outside_oracle_limits_stays_open(self):
        j=standard("03")
        j["stock"]=[dict(j["stock"][0],id=str(i),length=100+i,width=200) for i in range(5)]
        self.assertFalse(independently_minimal(j,{},20800*1000000))
        j["stock"]=j["stock"][:2]
        j["parts"][0]["qty"]=13
        self.assertFalse(independently_minimal(j,{},20200*1000000))

    def test_homogeneous_waste_uses_raw_quantity(self):
        rows = []
        for demand,local,rival in ((99,100,200),(5000,10000,10000)):
            j = standard("02")
            j["policy"].update(edge=0,kerf=1,prefer_remnants=False)
            j["parts"] = [dict(j["parts"][0],length=demand,qty=1)]
            j["stock"] = [dict(j["stock"][0],length=v,id=str(i)) for i,v in enumerate((local,rival))]
            groups = self.match()
            for i,data in enumerate(groups.values()):
                board = dict(stock=i,parts=[(0,0,0,0)],cuts=[("x",demand*1000,(0,0,(local,rival)[i]*1000,1))])
                for sample in data:
                    sample["score"] = admit(j,[board])
            rows.append(case_result(str(demand),j,{},groups,True,False))
        summary = summarize(rows)
        self.assertAlmostEqual(summary["relative_reduction"],100/5101)
        self.assertAlmostEqual(summary["reduction_ceiling"],100/5101)
        rows[1]["material"]="another grade"
        mixed=summarize(rows)
        self.assertAlmostEqual(mixed["reduction_ceiling"],summary["fraction_reduction"])
        self.assertGreater(summary["fraction_reduction"],.49)
        self.assertFalse(summary["thresholds_on_matched_cases"]["material"])

    def log_fixture(self,index="02"):
        import hashlib
        job,result = self.baseline(index)
        boards = local_boards(job,result)
        score = admit(job,boards)
        digest = hashlib.sha256(json.dumps([(index,job,{})],sort_keys=True).encode()).hexdigest()
        rows = [dict(type="environment",format=2,pool=["optimized","quick"],rounds=1,cases=1,
                     binary="a"*64,runner="b"*64,
                     source="controls",seed=None,policy="supplied",suite=digest,os="Windows",
                     pinned=True,budget_s=1.0,repeats=2,window_ms=0)]
        for phase in ("warmup","sample"):
            calls = 1 if phase=="warmup" else 2
            for solver in rows[0]["pool"]:
                r = dict(type=phase,case=index,mode=job["process"],solver=solver,calls=calls,wall_ns=calls*40,cpu_ns=10,
                         solve_transfer_ns=calls*30,rejected=None,score=score,proven=False,
                         attempts=[[40,30,0] for _ in range(calls)],layouts=[boards])
                if phase=="sample":
                    r.update(unit=job["unit"],round=0,load_pct=32)
                rows.append(r)
        rows.append(dict(type="end",completed=1))
        return rows

    def read_log(self,rows,*,compact=False):
        from analyze import audit
        from tempfile import TemporaryDirectory
        from pathlib import Path
        with TemporaryDirectory() as tmp:
            name = Path(tmp)/"rows.jsonl"
            name.write_text("".join(json.dumps(row)+"\n" for row in rows),encoding="utf8")
            return audit(name,compact=compact)

    def test_compact_replay_preserves_scores_and_extreme_calls(self):
        from analyze import timing
        data=self.log_fixture()
        for row in data[-3:-1]:
            row.update(attempts=[[32,30,0],[48,30,0]],duration_range=[1,999])
        raw=self.read_log(data)
        compact=self.read_log(data,compact=True)
        for groups in (raw[2]["02"],compact[2]["02"]):
            clocks=timing(groups["optimized"],True,True)
            self.assertEqual((clocks["fast_ns"],clocks["slow_ns"]),(32,48))
        self.assertIn("layouts",raw[2]["02"]["quick"][0])
        for row in compact[2]["02"]["quick"]:
            self.assertNotIn("layouts",row)
            self.assertNotIn("attempts",row)
        def result(log):
            job,settings=log[1]["02"]
            return case_result("02",job,settings,log[2]["02"],True,True)
        self.assertEqual(result(raw),result(compact))
        data[-2].update(rejected="unstable result within timing sample",score=None)
        data[-2]["layouts"].append(data[-2]["layouts"][0][:1])
        data[-2]["attempts"][-1][2]=1
        self.assertEqual(result(self.read_log(data)),result(self.read_log(data,compact=True)))
        recovered=self.read_log(data,compact=True)[2]["02"]["quick"][0]["on_time"]
        self.assertEqual(len(recovered),2)
        self.assertGreater(recovered[0]["score"]["placed"],recovered[1]["score"]["placed"])

    def test_filtered_cases_must_follow_catalog_even_with_matching_digest(self):
        from hashlib import sha256
        def paired(first,second):
            a,b = self.log_fixture(first),self.log_fixture(second)
            suite = [(name,standard(name),{}) for name in (first,second)]
            a[0].update(cases=2,suite=sha256(json.dumps(suite,sort_keys=True).encode()).hexdigest())
            b[-1]["completed"]=2
            # A different process needs a warmup. The second sample schedule
            # is rotated even though the warmup still uses the original pool.
            b[-3],b[-2]=b[-2],b[-3]
            return a[:-1]+b[1:]
        for compact in (False,True):
            self.assertEqual(list(self.read_log(paired("02","03"),compact=compact)[1]),["02","03"])
            with self.assertRaisesRegex(Rejected,"reordered case"):
                self.read_log(paired("03","02"),compact=compact)

    def test_streamed_replay_rejects_missing_extra_and_reordered_observations(self):
        data=self.log_fixture()
        for altered in ([],data[:1],data[:-1],data[:-2]+data[-1:],
                        data+data[-1:],data[:-1]+data[-2:],data[:1]+data[2:3]+data[1:2]+data[3:]):
            with self.subTest(rows=len(altered)), self.assertRaises(Rejected):
                self.read_log(altered,compact=True)
        for key,value in (("cases",True),("cases",0),("cases",2),("suite","a"*64)):
            with self.subTest(key=key,value=value),self.assertRaises(Rejected):
                self.read_log([{**data[0],key:value}]+data[1:],compact=True)
        data[-2]["layouts"]=[[]]
        with self.assertRaises(Rejected):
            self.read_log(data,compact=True)

    def test_only_explicitly_replayed_samples_can_score(self):
        data = self.log_fixture()
        self.read_log(data)
        for key,value in (("rejected",False),("rejected",""),("calls",True),
                          ("wall_ns",float("inf")),("cpu_ns",-1),("cpu_ns",False),
                          ("proven",1),("layouts",[[]]),("attempts",[[40,30,0]]),
                          ("attempts",[[40,30,1],[40,30,0]])):
            with self.subTest(key=key,value=value), self.assertRaises(Rejected):
                altered = deepcopy(data)
                altered[-2][key] = value
                self.read_log(altered)

    def test_recovered_native_trials_still_require_full_offcut_evidence(self):
        for compact in (False,True):
            data=self.log_fixture()
            row=data[-2]
            row.update(rejected="invalid final layout",score=None)
            invalid=deepcopy(row["layouts"][0])
            del invalid[0]["drops"]
            row["layouts"].append(invalid)
            row["attempts"][-1][2]=1
            groups=self.read_log(data,compact=compact)[2]["02"]
            self.assertEqual(len(groups["quick"][0]["on_time"]),1)
            row["layouts"].reverse()
            with self.assertRaisesRegex(Rejected,"earlier attempt failed replay"):
                self.read_log(data,compact=compact)

    def test_no_averaging_away_an_overtime_call_or_relaxing_the_budget(self):
        rows = self.log_fixture()
        r = rows[-2]
        r.update(wall_ns=1000000100,attempts=[[1000000001,30,0],[99,30,0]])
        with self.assertRaises(Rejected):
            self.read_log(rows)
        rows[0]["budget_s"] = 2
        with self.assertRaises(Rejected):
            self.read_log(rows)
        rows = self.log_fixture()
        rows[0]["pool"][1] = "made-up"
        for row in rows[1:-1]:
            if row["solver"]=="quick":
                row["solver"]="made-up"
        with self.assertRaises(Rejected):
            self.read_log(rows)

    def test_unstable_results_keep_both_timed_attempts(self):
        from run import measure
        job,result = self.baseline("02")
        full = local_boards(job,result)
        class Unstable:
            def cpu(self):
                return 0
            def run(self, *_):
                return outputs.pop(0),False
        outputs = [full,full[:1]]
        row = measure("quick",Unstable(),job,{},2,0)
        self.assertEqual(row["rejected"], "unstable result within timing sample")
        self.assertEqual(row["calls"],2)
        self.assertEqual(len(row["layouts"]),2)
        self.assertEqual([a[2] for a in row["attempts"]],[0,1])
        self.assertEqual(sum(a[0] for a in row["attempts"]),row["wall_ns"])
        self.assertIsNone(row["score"])

    def test_success_in_a_later_rejected_batch_still_prevents_a_false_win(self):
        from analyze import audit_sample
        j = standard("02")
        j["parts"] = [dict(j["parts"][0],qty=1,length=90)]
        j["policy"].update(edge=0,kerf=1,prefer_remnants=False)
        j["stock"] = [dict(j["stock"][0],id=str(i),length=size) for i,size in enumerate((100,200,400))]
        layouts = [[dict(stock=i,parts=[(0,0,0,0)],cuts=[("x",90000,(0,0,length*1000,1))])]
                   for i,length in enumerate((100,200,400))]
        for fault in ("time budget exceeded","unstable result within timing sample"):
            groups = self.match()
            for index,group in enumerate(groups.values(),1):
                for r in group:
                    r.update(score=admit(j,layouts[index]),cpu_ns=index*100000000,wall_ns=index*150000000)
            second = 1001000000 if fault.startswith("time") else 25000000
            row = dict(solver="packing-fast",calls=2,wall_ns=25000000+second,cpu_ns=20000000,
                       solve_transfer_ns=40000000,rejected=fault,proven=False,score=None,
                       attempts=[[25000000,20000000,0],[second,20000000,1]],layouts=[layouts[0],layouts[2]])
            audit_sample(row,j,{},2,0)
            groups["packing-fast"] = [row]*5
            item = case_result("repeat",j,{},groups,False,False)
            self.assertEqual(item["yield_result"],"material_loss")
            self.assertEqual(item["rival_gross"],100)
            self.assertIn("packing-fast",item["inconclusive_timing"])
            self.assertFalse(any(summarize([item])["thresholds_on_matched_cases"].values()))

    def test_round_means_cannot_hide_the_fastest_call(self):
        groups = self.match()
        for candidate,first,second in [("optimized",100,100),("alternative",25,575)]:
            for row in groups[candidate]:
                row.update(wall_ns=first+second,calls=2,attempts=[[first,1,0],[second,1,0]])
        item = self.compare(groups)
        self.assertEqual(item["fastest"]["fast_ns"],25)
        self.assertEqual(item["speed"],"overlap")
        self.assertFalse(summarize([item])["thresholds_on_matched_cases"]["speed"])

    def test_local_admission_is_bound_to_version_status_and_input(self):
        j,base = self.baseline("02")
        for field,bad in [("status","unplaced"),("version",2),("plan_only","false")]:
            changed = deepcopy(base)
            changed["plan"][field] = bad
            with self.subTest(field=field),self.assertRaises(Rejected):
                local_boards(j,changed)
        for key in ("requested","unplaced","stock_used","placed","cuts"):
            changed = deepcopy(base)
            changed["plan"]["summary"][key] += 1
            with self.subTest(key=key),self.assertRaises(Rejected):
                local_boards(j,changed)
        with self.assertRaises(Rejected):
            local_boards(j,dict(base,plan_only="false"))
        with self.assertRaises(Rejected):
            local_boards(j,dict(base,input={"request":dict(j,unit="in")}))

    def test_legacy_reported_amounts_and_drop_evidence_are_checked(self):
        job,base = self.baseline("02")
        for name in ("gross","net","unused","saw_loss","offcut_measure","trim","utilization_pct","measure_unit"):
            changed = deepcopy(base)
            changed["plan"]["summary"][name] = -999
            with self.subTest(field=name),self.assertRaises(Rejected):
                local_boards(job,changed)
        altered=deepcopy(base)
        altered["plan"]["layouts"][0]["net"] = 77
        with self.assertRaises(Rejected):
            local_boards(job,altered)
        data = self.log_fixture()
        del data[-2]["layouts"][0][0]["drops"]
        with self.assertRaises(Rejected):
            self.read_log(data)

    def test_warmup_quality_can_veto_a_contradictory_yield_win(self):
        job,three = self.baseline("15")
        rows = self.log_fixture()
        job=standard("02")
        boards=local_boards(job,three)
        rows[-2].update(layouts=[boards],score=admit(job,boards))
        groups=self.read_log(rows)[2]["02"]
        outcome=case_result("02",job,{},groups,True,True)
        self.assertEqual(outcome["rival_gross"],12000)
        self.assertEqual(outcome["yield_result"],"optimal_tie")
        self.assertEqual(outcome["fastest"]["wall_samples"],1)

    def test_actual_review_must_echo_job_and_strategy(self):
        from admission import check_echo, normalized
        from run import request
        job,base = self.baseline("02")
        submitted = request(job,{"clamp_end":0},"optimized")
        valid = dict(base,review_version=1,gross_optimum_proven=False,input=normalized(submitted))
        check_echo(job,valid,submitted)
        with self.assertRaises(Rejected):
            local_boards(job,valid,submitted)
        for path,value in [(("settings","strategy"),"reference"),(("settings","clamp_end"),1),
                           (("request","stock_revision"),"other"),(("request","policy","prefer_remnants"),1),
                           (("request","parts",0,"qty"),True)]:
            bad = deepcopy(valid)
            item = bad["input"]
            for key in path[:-1]:
                item = item[key]
            item[path[-1]] = value
            with self.subTest(path=path),self.assertRaises(Rejected):
                check_echo(job,bad,submitted)
        for name,value in [("review_version",True),("gross_optimum_proven","false")]:
            with self.subTest(name=name),self.assertRaises(Rejected):
                check_echo(job,dict(valid,**{name:value}),submitted)

    def test_current_protocol_requires_adapters_and_batch_clocks(self):
        from protocol import FORMAT, ADAPTERS
        from analyze import provenance_status
        data = self.log_fixture()
        data[0].update(format=FORMAT,adapters={name:"a"*64 for name in ADAPTERS},
                       shapely="2",psutil="7",python="3",packages={})
        with self.assertRaises(Rejected):
            self.read_log(data)
        for row in data[1:-1]:
            row["batch_ns"] = row["wall_ns"] + 1
        info = self.read_log(data)[0]
        self.assertNotEqual(provenance_status(info, ROOT/"Cargo.lock"), "current")
        data[0]["adapters"].pop(ADAPTERS[0])
        with self.assertRaises(Rejected):
            self.read_log(data)

    def test_bad_provenance_and_impossible_cpu_are_rejected(self):
        for name,bad in (("runner","invalid"),("binary",None)):
            data = self.log_fixture()
            data[0][name] = bad
            with self.subTest(name=name),self.assertRaises(Rejected):
                self.read_log(data)
        data = self.log_fixture()
        data[-2].update(cpu_ns=1000000000000,batch_ns=600000000)
        with self.assertRaises(Rejected):
            self.read_log(data)

    def test_only_truly_unused_physical_bins_are_excluded(self):
        from admission import opened_bins
        job,answer = self.baseline("02")
        used = local_boards(job,answer)
        empty = dict(stock=2,parts=[],cuts=[])
        self.assertEqual(opened_bins(job,[*used,empty]),used)
        for bad in [dict(empty,stock=-1),dict(empty,stock=len(job["stock"])),
                    dict(empty,stock=used[0]["stock"]),dict(empty,cuts=[1]),dict(empty,drops=[1])]:
            with self.subTest(bad=bad),self.assertRaises(Rejected):
                opened_bins(job,[*used,bad])

    def test_cold_runs_must_replay_raw_material_and_the_wall_deadline(self):
        from cold import checked_sample
        job,answer=self.baseline("04")
        boards=local_boards(job,answer)
        row=dict(type="sample",case="04",mode=job["process"],unit=job["unit"],solver="optimized",
                 round=1,calls=1,seed=2,guard_ticks=0,internal_budget_s=None,wall_ns=100000,
                 cpu_ns=0,boards=boards,score=admit(job,boards),proven=False,
                 accepted_in_time=True,rejected=None)
        self.assertEqual(checked_sample(row,job,1,0), "accepted")
        for change in (dict(wall_ns=1000000001),dict(score=dict(row["score"],gross=0)),
                       dict(boards=[]),dict(accepted_in_time=1),dict(guard_ticks=2),
                       dict(proven=1),dict(cpu_ns=-1),dict(wall_ns=1,cpu_ns=999999999)):
            with self.subTest(change=change),self.assertRaises(Rejected):
                checked_sample({**row,**change},job,1,0)
        row.update(wall_ns=1000000001,accepted_in_time=False)
        self.assertEqual(checked_sample(row,job,1,0),"late")
        row.update(score=None,boards=None,rejected="CLI timeout")
        self.assertEqual(checked_sample(row,job,1,0),"rejected")

    def test_missing_or_corrupt_strip_response_preserves_the_pair(self):
        from pathlib import Path
        from unittest.mock import patch
        import strip
        stub = ROOT/"benchmarks/test_evidence.py"
        for payload in (None,b"invalid"):
            class Success:
                pid = -1
                returncode = 0

                def __init__(self,*args,**kwargs):
                    if payload:
                        folder = Path(kwargs["cwd"])/"output"
                        folder.mkdir()
                        (folder/"final_control.json").write_bytes(payload)

                def communicate(self,*args,**kwargs):
                    return b"",b""

                def __enter__(self):
                    return self

                def __exit__(self,*args):
                    pass

            with self.subTest(payload=payload), patch.object(strip.subprocess,"Popen",Success), \
                    patch.object(strip,"child_cpu",return_value=0):
                row = strip.measure(standard("04"),1,1,0,binary=stub)
                self.assertTrue(row["rejected"])
                self.assertNotIn(str(ROOT),row["rejected"])
                self.assertIsNone(row["score"])
                self.assertFalse(row["accepted_in_time"])

    def test_sparrow_cannot_split_its_strip_or_claim_free_cpu(self):
        from cold import checked_sample, compare
        job,answer=self.baseline("01")
        book,=local_boards(job,answer)
        labels=dict(type="sample",case="01",mode=job["process"],unit=job["unit"],solver="sparrow",
                    round=1,calls=1,seed=2,guard_ticks=0,internal_budget_s=1,wall_ns=190000000,
                    cpu_ns=125000000,boards=[book],score=admit(job,[book]),proven=False,child_pinned=True,
                    accepted_in_time=True,rejected=None)
        self.assertEqual(checked_sample(labels,job,1,0),"accepted")
        split=[dict(book,parts=book["parts"][:1]),dict(book,stock=1,parts=book["parts"][1:])]
        for alternative in (split,[dict(book,stock=1)]):
            with self.subTest(layout=len(alternative)), self.assertRaises(Rejected):
                checked_sample(dict(labels,boards=alternative,score=admit(job,alternative)),job,1,0)
        local=dict(labels,solver="optimized",wall_ns=12000000,cpu_ns=0,internal_budget_s=None)
        groups=dict(optimized=[("accepted",local)]*5,sparrow=[("accepted",labels)]*5)
        data=compare("01",job,groups,dict(pinned=True,os="Windows",rounds=5))
        self.assertEqual(data["cpu"],"unresolved")
        self.assertNotIn("cpu_ratio_lower_bound",data)

    def test_cold_schedule_pairs_each_seed_and_alternates_first_caller(self):
        from cold import schedule
        rows=list(schedule(["01","04"],[2,3,4]))
        self.assertEqual(len(rows),12)
        self.assertEqual(rows[0],("01",0,2,"optimized"))
        self.assertEqual(rows[2],("01",1,3,"sparrow"))
        self.assertEqual(rows[6],("04",0,2,"sparrow"))
        with self.assertRaises(Rejected):
            list(schedule(["01"],[2,2]))

    def test_cold_stream_is_complete_ordered_and_reproducible(self):
        from cold import audit, schedule
        from strip import BUDGET, fingerprints
        job,answer = self.baseline("04")
        boards = local_boards(job,answer)
        from admission import rotated
        items = []
        for line,a,x,y in boards[0]["parts"]:
            poly = rotated(job["parts"][line],a)[0]
            offset = [x-min(p[0] for p in poly),y-min(p[1] for p in poly)]
            items.append(dict(item_id=line,transformation=dict(rotation=a,translation=offset)))
        seeds = [1,2,3,4,5]
        # Exercise provenance without loading a competitor or needing a build.
        stub = ROOT/"benchmarks/test_evidence.py"
        info = dict(type="environment",cold=True,cold_format=1,seeds=seeds,rounds=5,
                    cases=1,case_names=["04"],seconds=1,guard_ticks=0,budget_s=BUDGET,
                    pinned=True,os="Windows",**fingerprints(stub,stub,[("04",job)]))
        rows = [info]
        for name,r,seed,caller in schedule(["04"],seeds):
            local = caller=="optimized"
            rows.append(dict(type="sample",case=name,mode=job["process"],unit=job["unit"],
                             solver=caller,round=r,calls=1,seed=seed,guard_ticks=0,
                             load_pct=37.5,child_pinned=True,strip_items=None if local else items,
                             internal_budget_s=None if local else 1,
                             wall_ns=100000 if local else 200000,cpu_ns=0,
                             boards=boards,score=admit(job,boards),proven=False,
                             accepted_in_time=True,rejected=None))
        rows.append(dict(type="end",completed=1))

        def replay(stream):
            return audit(map(json.dumps,stream),stub,stub)["results"][0]

        self.assertFalse(audit(map(json.dumps,rows),stub,stub)["primary_schedule"])
        self.assertEqual(replay(rows)["timing"],"faster")
        self.assertEqual(replay([info,dict(rows[1],child_pinned=False),*rows[2:]])["timing"],"unmatched")
        self.assertEqual(replay(rows)["cpu"],"unresolved")
        for changed in [rows[:-1],rows+[rows[1]],rows[:2]+rows[3:],
                        [dict(info,case_names=["01"])] + rows[1:],
                        [dict(info,suite="0"*64)]+rows[1:],
                        [info,rows[2],rows[1],*rows[3:]],
                        [info,dict(rows[1],load_pct=101),*rows[2:]],
                        [info,rows[1],dict(rows[2],strip_items=items[:1]),*rows[3:]],
                        [info,dict(rows[1],seed=True),*rows[2:]]]:
            with self.assertRaises(Rejected):
                replay(changed)
        rows[2].update(wall_ns=1000000001,accepted_in_time=False)
        partial=replay(rows)
        self.assertEqual(partial["timing"],"unmatched")
        self.assertEqual(partial["runs"]["sparrow"]["counts"],{"late":1,"accepted":4})
        rows[2].update(rejected="bad",score=None)
        with self.assertRaises(Rejected):
            replay(rows)

    def test_profile_origin_boxes_require_a_single_convex_blocker(self):
        from profile_proof import possible
        from cases import generate
        jobs={name:job for name,job,_ in generate(1701)}
        # An exact-height L has 2 legal interlocked pieces on one sheet.
        self.assertTrue(possible(standard("04"),[0]))
        self.assertTrue(possible(standard("05"),[0]))
        # If the work limit is exhausted the answer remains possible.
        job=jobs["1701-plasma-04"]
        self.assertTrue(possible(job,[0,1,2],budget=0))

    def test_profile_origin_boxes_cover_decisive_small_integer_grids(self):
        from profile_proof import possible
        from itertools import product
        j=standard("04")
        j["policy"].update(kerf=.001,web=0,edge=0)
        j["stock"]=j["stock"][:1]
        forms=[[(0,0),(4,0),(0,3)],[(0,0),(4,0),(4,1),(1,1),(1,3),(0,3)],
               [(0,0),(4,0),(4,3),(0,3)]]
        seen = excluded = 0
        for shape,other,width,height in product(forms,forms,(4,5,7,9),(3,5,6)):
            j["stock"][0].update(length=width/1000,width=height/1000)
            j["parts"]=[dict(j["parts"][0],id=str(i),holes=[],angles=[0,180],qty=1,
                         outline=[[x/1000,y/1000] for x,y in ring]) for i,ring in enumerate((shape,other))]
            # Identical boxes let us test every relative translation by
            # anchoring the two parts against opposite nonnegative axes.
            for a,b,dx,dy in product((0,180),(0,180),range(4-width,width-3),range(3-height,height-2)):
                parts=[(0,a,max(0,-dx),max(0,-dy)),(1,b,max(0,dx),max(0,dy))]
                try:
                    admit(j,[dict(stock=0,parts=parts,cuts=[])])
                except Rejected:
                    continue
                seen += 1
                self.assertTrue(possible(j,[0]),(shape,other,width,height,parts))
                break
            else:
                excluded += int(not possible(j,[0]))
        self.assertGreater(seen,20)
        self.assertGreater(excluded,20)

    def test_third_profile_can_make_each_pair_deceptive(self):
        from profile_proof import possible
        j=standard("04")
        j["policy"].update(kerf=3.125,web=0,edge=0)
        j["stock"]=j["stock"][:1]
        j["stock"][0].update(length=69,width=82)
        a=dict(j["parts"][0],id="A",qty=2,holes=[],angles=[0],
               outline=[[0,0],[21,0],[21,75],[0,75]])
        b=dict(a,id="B",qty=1,outline=[[0,0],[24,0],[24,5],[5,5],[5,55],[0,55]])
        j["parts"]=[a,b]
        self.assertTrue(possible(dict(j,parts=[a]),[0]))
        self.assertTrue(possible(dict(j,parts=[dict(a,qty=1),b]),[0]))
        self.assertTrue(possible(j,[0],budget=0))
        self.assertFalse(possible(j,[0]))
        # 21 + 21 + 24 + 2 × 3.125 exactly fills the wider blank.
        j["stock"][0]["length"]=72.25
        self.assertTrue(possible(j,[0]))
        admit(j,[dict(stock=0,parts=[(0,0,0,0),(0,0,24125,0),(1,0,48250,0)],cuts=[])])

    def test_distinct_arms_cannot_certify_a_closed_cavity(self):
        from profile_proof import possible
        j=standard("04")
        j["policy"].update(kerf=1,edge=0,web=0)
        j["stock"]=[dict(j["stock"][0],length=10,width=10)]
        # The square collides at all four extreme translations. Those
        # collisions involve different rails, leaving the center usable.
        a=dict(j["parts"][0],id="Rail",angles=[0],qty=1,holes=[],
               outline=[[0,0],[10,0],[10,1],[1,1],[1,9],[10,9],[10,10],[0,10]])
        b=dict(a,id="Inset",outline=[[0,0],[2,0],[2,2],[0,2]])
        j["parts"]=[a,b]
        admit(j,[dict(stock=0,parts=[(0,0,0,0),(1,0,4000,4000)],cuts=[])])
        self.assertTrue(possible(j,[0]))
        # Exactly the requested clearance is legal on either axis.
        j["parts"]=[dict(a,qty=2,outline=[[0,0],[5,0],[5,5],[0,5]])]
        j["stock"][0].update(length=11,width=5)
        self.assertTrue(possible(j,[0]))
        j["stock"][0].update(length=10.999)
        self.assertFalse(possible(j,[0]))

    def test_duplicate_reflex_vertices_must_not_hide_a_concavity(self):
        from profile_proof import possible
        j=standard("04")
        j["policy"].update(kerf=1,edge=0,web=0)
        j["stock"]=[dict(j["stock"][0],id=str(w),length=w,width=10) for w in (10,11)]
        a=dict(j["parts"][0],id="Rail",angles=[0],qty=1,holes=[],
               outline=[[0,0],[10,0],[10,1],[1,1],[1,1],[1,9],[1,9],[10,9],[10,10],[0,10]])
        b=dict(a,id="Inset",outline=[[0,0],[2,0],[2,2],[0,2]])
        j["parts"]=[a,b]
        placement=[dict(stock=0,parts=[(0,0,0,0),(1,0,4000,4000)],cuts=[])]
        for operation in (lambda:admit(j,placement),lambda:possible(j,[0]),
                          lambda:independently_minimal(j,{},110000000)):
            with self.subTest(operation=operation),self.assertRaises(Rejected):
                operation()
        # A single explicit closing coordinate is legal in both runtimes.
        a["outline"]=[[0,0],[10,0],[10,1],[1,1],[1,9],[10,9],[10,10],[0,10],[0,0]]
        self.assertEqual(admit(j,placement)["placed"],2)
        self.assertFalse(independently_minimal(j,{},110000000))
        b["holes"]=[[[.5,.5],[1,.5],[1,1],[1,1],[.5,1]]]
        with self.assertRaises(Rejected):
            admit(j,placement)

    def test_feasible_mixed_sheets_prevent_a_false_gross_tie(self):
        from profile_proof import possible
        from cases import generate
        j=next(job for n,job,_ in generate(1701) if n=="1701-laser-07")
        witness=[dict(stock=0,cuts=[],parts=[(1,0,2500,2500),(2,90,12500,12500),(2,90,25500,2500)]),
                 dict(stock=2,cuts=[],parts=[(0,0,2500,2500),(3,180,30500,7500),(3,0,12500,25500)])]
        self.assertEqual(admit(j,witness)["gross_ticks"],10034*1000000)
        self.assertTrue(possible(j,[0,2]))
        self.assertFalse(independently_minimal(j,{},11224*1000000))

    def test_profile_certificates_require_matching_recorder_sources(self):
        from protocol import ADAPTERS,FORMAT
        from analyze import provenance_status
        self.assertIn("benchmarks/profile_proof.py",ADAPTERS)
        data=self.log_fixture()
        old={name:"a"*64 for name in ADAPTERS if name!="benchmarks/profile_proof.py"}
        data[0].update(format=3,adapters=old,shapely="2",psutil="7",python="3",packages={})
        for row in data[1:-1]:
            row["batch_ns"]=row["wall_ns"]+10
        info=self.read_log(data)[0]
        self.assertEqual(provenance_status(info,ROOT/"Cargo.lock"),"historical protocol")
        data[0]["format"]=FORMAT
        with self.assertRaises(Rejected):
            self.read_log(data)

    def test_only_checked_origin_bounds_may_upgrade_a_profile_tie(self):
        from cases import generate
        jobs={name:job for name,job,_ in generate(1701)}
        for name,gross in [("1701-plasma-04",9922),("1701-laser-15",12764)]:
            with self.subTest(name=name):
                self.assertTrue(independently_minimal(jobs[name],{},gross*1000000))

    def test_equivalent_partial_capacity_assignments_are_bounded(self):
        from bounds import maybe_profile
        j=standard("04")
        j["policy"].update(kerf=1,edge=0,web=0)
        j["stock"]=[dict(j["stock"][0],id=str(i),length=w,width=11) for i,w in enumerate([32,32,32,32,40])]
        j["parts"]=[dict(j["parts"][0],angles=[0],qty=12,holes=[],
                         outline=[[0,0],[11,0],[11,11],[0,11]])]
        # Eleven slots although aggregate inflated area exceeds demand.
        self.assertTrue(maybe_profile(j,list(range(5)),max_states=3))
        self.assertFalse(maybe_profile(j,list(range(5))))
        j["parts"][0]["qty"]=11
        self.assertTrue(maybe_profile(j,list(range(5))))

    def test_literal_smaller_bar_prevents_a_false_proof(self):
        job = standard("02")
        job["parts"] = [dict(job["parts"][0],qty=1,length=100)]
        job["stock"] = [dict(job["stock"][0], id=str(i),length=x,state="available") for i,x in enumerate((160,200))]
        self.assertFalse(independently_minimal(job,{},200000))
        self.assertTrue(independently_minimal(job,{},160000))


if __name__=="__main__":
    unittest.main()
