"""Counterexamples for offline staging. No compiler, network or ERP session."""
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
import sys
import unittest
from zipfile import ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT))


class Release(unittest.TestCase):
    def test_record_rejects_changed_compiler_outputs_before_and_after_staging(self):
        from hashlib import sha256
        from tools.release import BIN, archive, require_binaries
        from tools.verify_candidate import check_staged
        with TemporaryDirectory() as tmp:
            native=Path(tmp)/BIN
            wasm=Path(tmp)/"cutstock.wasm"
            native.write_bytes(b"native")
            wasm.write_bytes(b"wasm")
            files={"bin/"+BIN:b"native","web/cutstock.wasm":b"wasm"}
            expected={p.name:sha256(p.read_bytes()).hexdigest() for p in (native,wasm)}
            data=archive(files)
            require_binaries(files,expected)
            check_staged(data,native,wasm,expected,set(files))
            for name,path in (("bin/"+BIN,native),("web/cutstock.wasm",wasm)):
                altered={**files,name:b"unexpected"}
                with self.assertRaises(ValueError):
                    require_binaries(altered,expected)
                with self.assertRaises(ValueError):
                    check_staged(archive(altered),native,wasm,expected,set(files))
                path.write_bytes(b"unexpected")
                with self.assertRaises(ValueError):
                    check_staged(data,native,wasm,expected,set(files))
                path.write_bytes(files[name])

    def test_redact_alternate_forms_of_known_local_roots(self):
        from tools.verify_candidate import Recorder
        from tools.release import scan
        with TemporaryDirectory() as tmp:
            private=r"D:\My Workspace\Example"
            recorder=Recorder(Path(tmp)/"record",{private:"{root}"})
            for name in (r"d:\my workspace\Example\lib",r"D:\\My Workspace\\Example\\lib",
                         "file:///D:/My%20Workspace/Example/lib","D:/MY WORKSPACE/EXAMPLE/lib"):
                self.assertNotIn("example",recorder.redact(name).lower())
                with self.assertRaises(ValueError):
                    scan("archive",name.encode(),roots=[private])

    def test_log_redaction_and_failed_stage_remain_visible(self):
        from tools.verify_candidate import Recorder
        import json
        with TemporaryDirectory() as tmp:
            out=Path(tmp)/"run"
            recorder=Recorder(out,{"example/private":"{host}"})
            recorder.run("ok",[sys.executable,"-B","-c","print('example/private')"])
            bad=[sys.executable,"-B","-c","import sys; print('failure'); sys.exit(5)"]
            with self.assertRaises(RuntimeError):
                recorder.run("fail",bad)
            data=json.loads((out/"record.json").read_bytes())
            self.assertEqual([step["exit"] for step in data["steps"]],[0,5])
            self.assertEqual(data["status"],"failed")
            self.assertNotIn("example/private",(out/"ok.log").read_text())
            self.assertNotIn("example/private",(out/"record.json").read_text())
            self.assertIn("failure",(out/"fail.log").read_text())
            with self.assertRaises(FileExistsError):
                Recorder(out,{})

    def test_all_injected_resources_have_exactly_one_slot(self):
        import build
        for name in ("SAMPLES","WASM","NOTICES","DRAW"):
            slot="/*@"+name+"*/"
            self.assertEqual(build.inject("begin"+slot+"end",name,"ok"),"beginokend")
            for count in (0,2):
                with self.assertRaises(ValueError):
                    build.inject(slot*count,name,"value")

    def test_standalone_app_carries_project_and_dependency_licenses(self):
        from html import escape
        html=(ROOT/"index.html").read_text(encoding="utf8")
        for path in ("NOTICE","LICENSE","THIRD_PARTY_NOTICES.txt"):
            with self.subTest(name=path):
                notices=escape((ROOT/path).read_text(encoding="utf8").rstrip(),quote=False)
                self.assertTrue(notices in html, f"Standalone app lacks {path}")

    def test_embedded_runtime_and_demo_inputs_are_in_scope(self):
        from tools.release import check_embedded
        from tools.verify_candidate import fingerprint
        for name in ("index.html","fictional.mjs","demo.mjs"):
            self.assertIn("plugin/demo/"+name,fingerprint())
        data={"web/cutstock.wasm":b"body","index.html":b'const WASM64="Ym9keQ==";'}
        check_embedded(data)
        with self.assertRaises(ValueError):
            check_embedded({**data,"index.html":b""})
        with self.assertRaises(ValueError):
            check_embedded({**data,"web/cutstock.wasm":b"other"})

    def test_check_never_replaces_outdated_material(self):
        import build
        with TemporaryDirectory() as tmp:
            file=Path(tmp)/"out.mjs"
            file.write_bytes(b"saved")
            with self.assertRaisesRegex(ValueError,"out.mjs"):
                build.output(file,b"new",check=True)
            self.assertEqual(file.read_bytes(),b"saved")
            build.output(file,b"saved",check=True)

    def test_reject_local_ascii_wide_and_escaped_build_paths(self):
        from tools.release import scan
        for s in (r"C:\Users\Example\source",r"D:\\Users\\Example\\project",
                  "/Users/operator/project","/home/operator/demo","E:/users/example/work"):
            for encoding in ("utf8","utf-16-le"):
                with self.subTest(path=s,encoding=encoding),self.assertRaises(ValueError):
                    scan("binary",s.encode(encoding))
        scan("ok",b"/build/deps/.cargo/registry/src/fixture")
        scan("ok",b"src/engine.rs")

    def test_public_verification_omits_private_inputs_even_when_they_exist(self):
        from tools import verify_candidate as check
        from unittest.mock import patch
        with TemporaryDirectory() as tmp, patch.object(check,"ROOT",Path(tmp)):
            def put(name):
                path=Path(tmp)/name
                path.parent.mkdir(exist_ok=True,parents=True)
                path.write_text("synthetic",encoding="utf8")
            put("tests/studio.cjs")
            put("tests/fixtures/single-sheets.json")
            put("tests/fixtures/private-job.json")
            put("tests/fixtures/single-sheets-copy.json")
            public=check.fingerprint()
            self.assertEqual(set(public),{"tests/studio.cjs","tests/fixtures/single-sheets.json"})
            for option in ("study_controls","rehearse","host"):
                with self.assertRaisesRegex(ValueError,"Missing optional"):
                    check.fingerprint(**{option:True})
            controls={"pilot/test_study.py","pilot/study.py"}
            rehearsal=controls | {"tests/study.cjs","pilot/session.html","pilot/session.js"}
            host={"tests/host-fixture.mjs","tests/host-types.mjs"}
            for path in rehearsal | host | {"pilot/local.py","samples/my-private-job.dxf"}:
                put(path)
            self.assertEqual(check.fingerprint(),public)
            for option,extra in (("study_controls",controls),("rehearse",rehearsal),("host",host)):
                with self.subTest(option=option):
                    self.assertEqual(set(check.fingerprint(**{option:True})),set(public)|extra)

    def test_packaged_profile_modules_include_the_exact_rust_test_fixture(self):
        from tools.release import ALLOWED
        from tools.verify_candidate import fingerprint
        required={"src/contact/support.rs","src/contact/support/bounds.rs",
                  "src/contact/support/tests.rs","tests/fixtures/single-sheets.json"}
        self.assertFalse(required-ALLOWED)
        self.assertFalse(required-set(fingerprint()))
        self.assertEqual({name for name in ALLOWED if name.startswith("tests/fixtures/")},
                         {"tests/fixtures/single-sheets.json"})

    def test_offline_walkthrough_includes_inputs_images_and_license(self):
        from tools.release import ALLOWED, document
        from tools.verify_candidate import fingerprint
        checked=set(fingerprint())
        walkthrough=document("docs/examples.md").decode("utf8")
        for path in ("LICENSE","NOTICE","docs/examples.md","docs/studio.png","docs/bars.png",
                     "docs/panels.png","samples/rail-choice.json","samples/paired-rails.json"):
            with self.subTest(path=path):
                self.assertIn(path,ALLOWED)
                self.assertIn(path,checked)
                if path.endswith(".png"):
                    self.assertIn(f"]({Path(path).name})",walkthrough)
        self.assertIn("](../samples/rail-choice.json)",walkthrough)
        self.assertIn("](../samples/paired-rails.json)",walkthrough)

    def test_archive_includes_the_python_boundary_and_fictional_host(self):
        from tools.release import ALLOWED
        from tools.verify_candidate import fingerprint
        inputs=set(fingerprint())
        for name in ("erp_preview.py","plugin/demo/fictional.mjs",
                     "plugin/demo/index.html","plugin/demo/demo.mjs"):
            with self.subTest(path=name):
                self.assertIn(name,ALLOWED)
                self.assertIn(name,inputs)
        self.assertFalse(any(name.startswith(("tests/host-","pilot/")) for name in ALLOWED))

    def test_walkthrough_rejects_incorrect_stock_price_or_yield(self):
        from tools.release import verify_rail
        summary={"gross":3800,"net":3597,"utilization_pct":94.66,
                 "trim":13,"saw_loss":3,"offcut_measure":187}
        plan={"status":"complete","unplaced":[],"layouts":[{"stock_id":"B-02"}],"summary":summary}
        report={"net_cost_micros":"8000000","currency":"USD"}
        result={"plan_only":True,"plan":plan,"report":report}
        verify_rail(result,"B-02",3800,94.66,8)
        for field,key,value in ((plan["layouts"][0],"stock_id","B-01"),
                                (report,"net_cost_micros","5000000"),
                                (summary,"utilization_pct",59.95),
                                (summary,"offcut_measure",203)):
            original=field[key]
            field[key]=value
            with self.assertRaises(ValueError):
                verify_rail(result,"B-02",3800,94.66,8)
            field[key]=original

    def test_every_rust_source_is_on_the_reviewed_package_list(self):
        from tools.release import PAYLOAD
        disk={f.relative_to(ROOT).as_posix() for f in (ROOT/"src").rglob("*.rs")}
        listed={s for s in PAYLOAD if s.endswith(".rs")}
        self.assertEqual(listed,disk)

    def test_boundary_is_explicit_and_reproducible(self):
        from tools.release import archive, verify
        files={"web/cutstock.wasm":b"\0asm","bin/nest-plan":b"test","README.md":b"hello"}
        data=archive(files)
        self.assertEqual(data,archive(dict(reversed(list(files.items())))))
        self.assertEqual(verify(data,set(files)),files)
        self.assertRaises(ValueError,verify,data,set(files)-{"README.md"})
        with ZipFile(BytesIO(data)) as z:
            members={p:z.read(p) for p in z.namelist()}
        members["README.md"]=b"different"
        for name in (None,"../escape","/absolute","bin/../incorrect","a\\b","C:/build"):
            other=BytesIO()
            with ZipFile(other,"w") as out:
                for path,content in members.items():
                    out.writestr(ZipInfo(path),content)
                if name:
                    out.writestr(name,b"x")
            with self.subTest(name=name),self.assertRaises(ValueError):
                verify(other.getvalue(),set(files))

    def test_safety_check_ignores_no_duplicate_case_or_path(self):
        from tools.release import archive
        for name in ("../outside","C:/tmp","/tmp/project","bin\\path","plugin//module",".env",
                     "readme.md","MANIFEST.json"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                archive({"README.md":b"original",name:b"bad"})


if __name__=="__main__":
    unittest.main()
