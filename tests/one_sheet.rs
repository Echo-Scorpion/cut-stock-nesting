//! Generated, fictional cases. These are regression witnesses, never a timing sample.
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn cases() -> Vec<Value> {
    serde_json::from_str(include_str!("fixtures/single-sheets.json")).unwrap()
}

fn solve(request: &Value, settings: Value) -> Value {
    let input = json!({"review_version": 1, "request": request, "settings":settings});
    let answer: Value = serde_json::from_str(&cutstock::review_json(&input.to_string())).unwrap();
    assert!(answer.get("error").is_none(), "{answer}");
    answer
}

#[test]
fn one_sheet_witnesses_beat_the_archived_full_plan_without_losing_a_copy() {
    let fixtures = cases();
    assert_eq!(fixtures.len(), 7);
    for row in fixtures {
        let request = &row["request"];
        let answer = solve(request, json!({}));
        let plan = &answer["plan"];
        let label = &row["name"];
        assert_eq!(plan["summary"]["gross"], row["goal"], "{label}: {answer}");
        assert!(row["goal"].as_u64().unwrap() < row["baseline"].as_u64().unwrap());
        assert_eq!(answer["gross_optimum_proven"], true, "{label}");
        assert_eq!(plan["unplaced"], json!([]), "{label}");
        let layouts = plan["layouts"].as_array().unwrap();
        assert_eq!(layouts.len(), 1, "{label}");
        assert_eq!(layouts[0]["stock_id"], row["stock"], "{label}");
        let lines = request["parts"].as_array().unwrap();
        let mut needed = BTreeSet::new();
        for line in lines {
            for copy in 1..=line["qty"].as_u64().unwrap() {
                needed.insert((line["id"].as_str().unwrap(), copy));
            }
        }
        for part in layouts[0]["placements"].as_array().unwrap() {
            let key = (
                part["line"].as_str().unwrap(),
                part["copy"].as_u64().unwrap(),
            );
            assert!(needed.remove(&key), "{label}: unexpected {key:?}");
            let input = lines.iter().find(|l| l["id"] == part["line"]).unwrap();
            assert!(input["angles"].as_array().unwrap().contains(&part["angle"]));
            assert_eq!(part["revision"], input["revision"]);
            assert_eq!(part["order"], input["order"]);
        }
        assert!(needed.is_empty(), "{label}: missing {needed:?}");
    }
}

#[test]
fn a_held_or_line_restricted_plate_cannot_supply_the_witness() {
    let row = &cases()[0];
    let mut job = row["request"].clone();
    job["stock"]
        .as_array_mut()
        .unwrap()
        .retain(|s| s["id"] == row["stock"]);
    let denied = solve(
        &job,
        json!({"stock_rules":[{"stock_id":row["stock"],"allowed_lines":[]}]}),
    );
    job["stock"][0]["state"] = json!("held");
    let held = solve(&job, json!({}));
    for answer in [denied, held] {
        assert_eq!(answer["plan"]["summary"]["placed"], 0, "{answer}");
        assert_eq!(answer["plan"]["unplaced"].as_array().unwrap().len(), 6);
        assert_eq!(answer["gross_optimum_proven"], false);
    }
}
