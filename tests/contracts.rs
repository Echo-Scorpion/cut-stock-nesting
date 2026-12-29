use serde_json::{json, Value};
use std::{fs, path::Path};

fn request(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
        .join("input.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}
fn solve(r: &Value) -> Value {
    cutstock::from_json(&r.to_string()).unwrap()
}
#[test]
fn every_reference_case_matches_the_public_api() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut count = 0;
    for file in fs::read_dir(root.join("expected")).unwrap() {
        let path = file.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let key = path.file_stem().unwrap().to_str().unwrap();
        let want: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let text = request(key).to_string();
        let got: Value = serde_json::from_str(&cutstock::plan_json(&text)).unwrap();
        assert_eq!(got, want, "case {key}");
        count += 1;
    }
    assert!(count >= 24);
}

#[test]
fn reuses_a_concave_corner_and_reserves_interior_openings() {
    let fit = solve(&request("04-inner-corner"));
    assert_eq!(fit["summary"]["placed"], 2);
    let pieces = fit["layouts"][0]["placements"].as_array().unwrap();
    let a = &pieces[0]["bounds"];
    let b = &pieces[1]["bounds"];
    for (coord, span) in [("x", "length"), ("y", "width")] {
        let start = |p: &Value| p[coord].as_f64().unwrap();
        let end = |p: &Value| start(p) + p[span].as_f64().unwrap();
        assert!(
            start(a) < end(b) && start(b) < end(a),
            "overlapping bounding boxes expected"
        );
    }
    let opening = solve(&request("06-reserved-opening"));
    assert_eq!(opening["summary"]["net"], 3600);
    assert_eq!(opening["unplaced"][0]["part"], "Small tab");
}

#[test]
fn search_comparison_is_reproducible_and_accounts_for_all_material() {
    let mut input = request("02-tube-bundle");
    let best = solve(&input);
    assert_eq!(best, solve(&input));
    assert_eq!(best["summary"]["stock_used"], 2);
    assert_eq!(best["summary"]["cuts"], 4);
    assert_eq!(best["summary"]["saw_loss"], 12);
    assert_eq!(best["summary"]["trim"], 6);
    assert_eq!(best["summary"]["net"], 11982);
    input["policy"]["search"] = json!("quick");
    assert_eq!(solve(&input)["summary"]["stock_used"], 3);
}

#[test]
fn locked_panel_cannot_turn_without_explicit_permission() {
    let mut input = request("07-panel-grain-locked");
    assert_eq!(solve(&input)["status"], "unplaced");
    input["parts"][0]["angles"] = json!([0, 90]);
    assert_eq!(solve(&input)["layouts"][0]["placements"][0]["angle"], 90);
    input["parts"][0]["angles"] = json!([45]);
    assert!(cutstock::from_json(&input.to_string()).is_err());
}

#[test]
fn rejects_ambiguous_or_unbounded_inputs() {
    for text in [
        "null",
        "{",
        "{}",
        "{\"version\":1,\"version\":1}",
        &" ".repeat(1_048_577),
    ] {
        let answer: Value = serde_json::from_str(&cutstock::plan_json(text)).unwrap();
        assert_eq!(answer["plan_only"], true);
        assert_eq!(answer["status"], "invalid");
        assert!(answer.get("layouts").is_none());
    }
    let input = request("04-inner-corner");
    for (key, value) in [
        ("/parts/0/qty", json!(49)),
        ("/unit", json!("ft")),
        ("/stock/0/length", json!(1.1234)),
        ("/policy/edge", json!(-1)),
        ("/policy/kerf", json!(0)),
        ("/parts/0/angles", json!([90, 90])),
    ] {
        let mut edited = input.clone();
        *edited.pointer_mut(key).unwrap() = value;
        assert!(cutstock::from_json(&edited.to_string()).is_err(), "{key}");
    }
}
#[test]
fn a_single_thousandth_can_change_the_result() {
    let mut input = request("22-gap-limits-fit");
    assert_eq!(solve(&input)["summary"]["placed"], 1);
    input["policy"]["web"] = json!(1);
    assert_eq!(solve(&input)["summary"]["placed"], 2);
}
