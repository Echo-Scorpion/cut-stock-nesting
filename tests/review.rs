use serde_json::{json, Value};

fn example(directory: &str) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(format!("examples/{directory}/input.json")).unwrap(),
    )
    .unwrap()
}
fn packet(job: Value) -> Value {
    json!({"review_version":1, "request":job, "settings":{"strategy":"reference"}})
}
fn evaluate(input: &Value) -> Value {
    let answer: Value = serde_json::from_str(&cutstock::review_json(&input.to_string())).unwrap();
    assert!(answer.get("error").is_none(), "{answer}");
    answer
}

#[test]
fn exhausted_profile_groups_are_visible_below_the_global_limit() {
    let mut job = example("04-inner-corner");
    job["stock"][0]["length"] = json!(32);
    job["stock"][0]["width"] = json!(32);
    job["policy"]["edge"] = json!(0);
    job["policy"]["web"] = json!(0);
    let mut part = job["parts"][0].clone();
    part["qty"] = json!(3);
    part["outline"] = json!([[0, 0], [10, 0], [10, 10], [0, 10]]);
    job["parts"] = Value::Array(
        ["A", "B", "C"]
            .iter()
            .map(|id| {
                let mut row = part.clone();
                row["id"] = json!(id);
                row
            })
            .collect(),
    );
    let mut packet = json!({"review_version":1,"request":job});
    let all = evaluate(&packet);
    assert_eq!(all["plan"]["summary"]["placed"], 9);
    assert_eq!(all["plan"]["search"]["budget_reached"], false);
    packet["settings"] = json!({"stock_rules":[{"stock_id":"S-4",
        "keepouts":[[[11,11],[21,11],[21,21],[11,21]]]}]});
    let answer = evaluate(&packet);
    assert_eq!(answer["plan"]["summary"]["placed"], 8);
    assert_eq!(answer["plan"]["unplaced"].as_array().unwrap().len(), 1);
    assert_eq!(answer["gross_optimum_proven"], false);
    assert_eq!(answer["plan"]["search"]["budget_reached"], true);
    assert_eq!(answer["plan"]["unplaced"][0]["reason"], "search_limit");
}

#[test]
fn uniform_profile_stock_chooses_the_compact_authorized_grid() {
    let mut job = example("04-inner-corner");
    job["stock"][0]["length"] = json!(42);
    job["stock"][0]["width"] = json!(42);
    job["policy"]["edge"] = json!(0);
    job["policy"]["web"] = json!(0);
    job["parts"].as_array_mut().unwrap().truncate(1);
    job["parts"][0]["qty"] = json!(2);
    job["parts"][0]["outline"] = json!([[0, 0], [20, 0], [20, 10], [0, 10]]);
    let result = evaluate(&json!({"review_version":1,"request":job}));
    assert_eq!(result["plan"]["summary"]["placed"], 2);
    assert_eq!(result["method"], "rectangular_grid");
    let copies = result["plan"]["layouts"][0]["placements"]
        .as_array()
        .unwrap();
    assert!(copies.iter().all(|p| p["angle"] == 0));
    let extent = |dim: usize| {
        copies
            .iter()
            .flat_map(|p| p["outline"].as_array().unwrap())
            .map(|point| point[dim].as_f64().unwrap() as i64)
            .max()
            .unwrap()
    };
    assert_eq!((extent(0), extent(1)), (41, 10));
}

#[test]
fn each_order_balances_with_each_bar_and_does_not_own_shared_loss() {
    let review = evaluate(&packet(example("02-tube-bundle")));
    assert_eq!(
        review["plan"],
        serde_json::from_str::<Value>(include_str!("../expected/02-tube-bundle.json")).unwrap()
    );
    let report = &review["report"];
    assert_eq!(report["orders"][0]["net"], "8391");
    assert_eq!(report["orders"][1]["net"], "3591");
    assert_eq!(
        report["orders"][0]["stock"][0],
        json!({"stock_id":"B-01","net":"3597","placed":1})
    );
    assert_eq!(report["orders"][0]["stock"][1]["net"], "4794");
    assert!(report["orders"][0].get("trim").is_none());
    assert_eq!(report["stock"][0]["trim"], "3");
    assert_eq!(report["stock"][1]["saw_loss"], "6");
    let quick = evaluate(&packet(example("15-tube-quick")));
    assert_ne!(review["plan_id"], quick["plan_id"]);
    assert_eq!(quick["report"]["orders"][1]["net"], "3591");
    assert_eq!(
        quick["report"]["stock"][2]["drops"][0]["bounds"]["length"],
        4797
    );
    assert_eq!(quick["report"]["stock"][2]["drops"][0]["after_step"], 1);
}

#[test]
fn replay_rejects_a_swapped_policy_a_reordered_cut_and_an_unversioned_hold() {
    let input = packet(example("02-tube-bundle"));
    let saved = evaluate(&input);
    let check = |val: &Value, req: &Value| {
        cutstock::review_against(val, serde_json::from_value(req.clone()).unwrap())
    };
    assert!(check(&saved, &input).is_ok());
    let mut held = input.clone();
    held["request"]["stock"][0]["state"] = json!("held");
    assert!(check(&saved, &held).is_err());
    let mut swapped = saved.clone();
    swapped["plan"] = evaluate(&packet(example("15-tube-quick")))["plan"].take();
    assert!(check(&swapped, &input).is_err());
    let mut broken = saved.clone();
    broken["plan"]["layouts"][0]["cuts"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    assert!(check(&broken, &input).is_err());
}

#[test]
fn half_tick_areas_and_unplaced_revisions_are_preserved() {
    let mut req = example("01-plasma-frame");
    req["parts"].as_array_mut().unwrap().truncate(1);
    let p = &mut req["parts"][0];
    p["outline"] = json!([[0, 0], [0.001, 0], [0, 0.001]]);
    p["holes"] = json!([]);
    p["qty"] = json!(1);
    let tiny = evaluate(&packet(req));
    assert_eq!(tiny["report"]["orders"][0]["net"], "0.0000005");
    let none = evaluate(&packet(example("14-no-stock")));
    assert_eq!(none["report"]["orders"][0]["placed"], 0);
    assert!(none["report"]["orders"][0]["missing"].as_u64().unwrap() > 0);
    assert!(none["plan"]["summary"]["utilization_pct"].is_null());
    let mixed = evaluate(&packet(example("13-distinct-orders")));
    assert_eq!(mixed["report"]["orders"].as_array().unwrap().len(), 2);
    let frame = evaluate(&packet(example("01-plasma-frame")));
    assert_eq!(frame["report"]["stock"][0]["net"], "3287.9552");
    assert_eq!(frame["report"]["stock"][0]["drops"], json!([]));
}

#[test]
fn an_available_bar_may_be_protected_for_one_demand() {
    let mut input = packet(example("02-tube-bundle"));
    input["settings"]["stock_rules"] = json!([{"stock_id":"B-01","allowed_lines":["A","B","C"]}]);
    let result = evaluate(&input);
    for l in result["plan"]["layouts"].as_array().unwrap() {
        if l["stock_id"] == "B-01" {
            for p in l["placements"].as_array().unwrap() {
                assert_eq!(p["order"], "WO-331");
            }
        }
    }
    assert_eq!(result["plan"]["summary"]["placed"], 6);
    input["request"]["stock"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let partial = evaluate(&input);
    assert_eq!(partial["report"]["orders"][1]["missing"], 3);
    for u in partial["plan"]["unplaced"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|u| u["line"] == "D")
    {
        assert_eq!(u["reason"], "restricted_stock");
    }
    input["settings"]["stock_rules"][0]["allowed_lines"] = json!(["NO-LINE"]);
    let error = cutstock::review_json(&input.to_string());
    assert!(error.contains("NO-LINE"), "{error}");
}

#[test]
fn the_native_command_keeps_v1_and_adds_a_separate_review_operation() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_nest-plan"))
        .args(["--review", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = packet(example("02-tube-bundle"));
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let answer = child.wait_with_output().unwrap();
    assert!(answer.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&answer.stdout).unwrap(),
        evaluate(&input)
    );
}

#[test]
fn clamp_length_and_stage_caps_can_change_a_perfect_fill() {
    let mut input = packet(example("02-tube-bundle"));
    input["settings"]["clamp_end"] = json!(1.0);
    let review = evaluate(&input);
    assert_eq!(review["plan"]["summary"]["stock_used"], 3);
    assert_eq!(review["plan"]["summary"]["trim"], 12);
    let mut grid = packet(example("19-panel-exact-grid"));
    grid["settings"]["max_stages"] = json!(1);
    let review = evaluate(&grid);
    assert_eq!(review["plan"]["status"], "unplaced");
    grid["settings"]["max_stages"] = json!(2);
    let review = evaluate(&grid);
    assert_eq!(review["plan"]["status"], "complete");
    assert_eq!(review["report"]["stock"][0]["stages"], 2);
}

fn optimize(job: Value) -> Value {
    json!({"review_version":1,"settings":{"strategy":"optimize"},"request":job})
}

#[test]
fn a_rotated_panel_pair_can_share_one_plate_with_a_kerf_exact_join() {
    let mut job = example("03-cabinet-panels");
    job["policy"]["edge"] = json!(2.5);
    job["policy"]["kerf"] = json!(3);
    job["stock"] = json!([
        {"id":"F","kind":"full","state":"available","material":"M","length":80,"width":73,"thickness":3},
        {"id":"R","kind":"remnant","state":"available","material":"M","length":66,"width":72,"thickness":3}
    ]);
    job["parts"] = json!([
        {"id":"A","order":"O","part":"Side","revision":"D","qty":1,"material":"M","length":47,"width":51,"thickness":3,"angles":[0,90]},
        {"id":"B","order":"O","part":"Rail","revision":"B","qty":1,"material":"M","length":40,"width":18,"thickness":3,"angles":[0,90]}
    ]);
    let answer = evaluate(&optimize(job));
    let s = &answer["plan"]["summary"];
    assert_eq!(s["placed"], 2);
    assert_eq!(s["stock_used"], 1);
    assert_eq!(s["cuts"], 3);
    assert_eq!(s["gross"].as_f64(), Some(5840.0));
}

fn strip_sample(n: usize) -> Value {
    let mut job = example("03-cabinet-panels");
    job["policy"]["edge"] = json!(0);
    job["policy"]["kerf"] = json!(1);
    job["stock"].as_array_mut().unwrap().truncate(1);
    job["stock"][0]["length"] = json!(100);
    job["stock"][0]["width"] = json!(4);
    let mut row = job["parts"][0].clone();
    row["length"] = json!(4);
    row["width"] = json!(2);
    row["qty"] = json!(1);
    row["angles"] = json!([0]);
    job["parts"] = Value::Array(
        (0..n)
            .map(|i| {
                let mut p = row.clone();
                p["id"] = json!(format!("L{i}"));
                p
            })
            .collect(),
    );
    optimize(job)
}

#[test]
fn trimming_the_long_dimension_first_can_shorten_a_three_cut_layout() {
    for swap in [false, true] {
        let mut p = strip_sample(1);
        p["request"]["parts"][0]["qty"] = json!(2);
        if swap {
            p["request"]["stock"][0]["length"] = json!(4);
            p["request"]["stock"][0]["width"] = json!(100);
            p["request"]["parts"][0]["angles"] = json!([90]);
        }
        let r = evaluate(&p);
        assert_eq!(r["plan"]["summary"]["placed"], 2);
        assert_eq!(r["plan"]["summary"]["cuts"], 3);
        assert_eq!(r["report"]["stock"][0]["cut_span"], "15");
        assert_eq!(r["plan"]["layouts"][0]["cuts"][0]["at"], 9);
    }
}

#[test]
fn a_late_usable_sheet_cannot_be_hidden_by_held_or_unrelated_stock() {
    let mut p = strip_sample(7);
    for (line, (length, width, qty)) in p["request"]["parts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip([
            (4, 9, 1),
            (5, 9, 1),
            (3, 8, 1),
            (6, 8, 1),
            (5, 7, 2),
            (8, 10, 1),
            (2, 10, 1),
        ])
    {
        line["length"] = json!(length);
        line["width"] = json!(width);
        line["qty"] = json!(qty);
    }
    let mut usable = p["request"]["stock"][0].clone();
    usable["length"] = json!(22);
    usable["width"] = json!(18);
    for count in [0, 16, 63] {
        let mut stock: Vec<_> = (0..count)
            .map(|i| {
                let mut blocked = usable.clone();
                blocked["id"] = json!(format!("EXTRA{i}"));
                if i % 2 == 0 {
                    blocked["state"] = json!("held");
                } else {
                    blocked["material"] = json!("Other");
                }
                blocked
            })
            .collect();
        stock.push(usable.clone());
        p["request"]["stock"] = Value::Array(stock);
        let r = evaluate(&p);
        let s = &r["plan"]["summary"];
        assert_eq!(s["placed"], 8);
        assert_eq!(s["cuts"], 7);
        assert_eq!(r["plan"]["layouts"][0]["stock_id"], "PLY-16");
        assert_eq!(r["plan"]["search"]["budget_reached"], false);
    }
}

#[test]
fn panel_search_reports_a_pattern_limit_even_when_each_line_is_locked() {
    let r = evaluate(&strip_sample(11));
    assert_eq!(r["plan"]["summary"]["placed"], 11);
    assert_eq!(r["plan"]["search"]["budget_reached"], true);
}

#[test]
fn retained_value_skips_inapplicable_panel_search_without_a_budget_warning() {
    let mut p = strip_sample(2);
    p["settings"]["currency"] = json!("USD");
    p["settings"]["objective"] = json!("value");
    p["settings"]["credit_bps"] = json!(2500);
    p["settings"]["stock_rules"] = json!([{"stock_id":"PLY-16","cost_micros":2000}]);
    let r = evaluate(&p);
    assert_eq!(r["plan"]["search"]["budget_reached"], false);
}

#[test]
fn cabinet_exposes_a_legal_three_stage_minimum_cut_solution() {
    let mut input = optimize(example("03-cabinet-panels"));
    input["settings"]["max_stages"] = json!(3);
    let tested = evaluate(&input);
    let s = &tested["plan"]["summary"];
    assert_eq!(s["placed"], 9);
    assert_eq!(s["stock_used"], 1);
    assert_eq!(s["cuts"], 13);
    assert_eq!(tested["report"]["stock"][0]["stages"], 3);
    assert!(
        tested["report"]["stock"][0]["cut_span"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap()
            <= 10495.0
    );
    assert_eq!(
        tested["report"]["stock"][0]["drops"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let standard = evaluate(&packet(example("03-cabinet-panels")));
    assert_eq!(standard["plan"]["summary"]["cuts"], 17);
    assert_eq!(standard["report"]["stock"][0]["stages"], 5);
}

#[test]
fn smaller_profile_stock_requires_a_new_strategy() {
    let mut input = optimize(example("01-plasma-frame"));
    input["request"]["stock"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    input["request"]["stock"][0]["length"] = json!(90);
    input["request"]["stock_revision"] = json!("SMALL-90");
    let answer = evaluate(&input);
    assert_eq!(answer["plan"]["summary"]["placed"], 18);
    assert_eq!(answer["plan"]["summary"]["stock_used"], 1);
    assert_eq!(answer["report"]["stock"][0]["net"], "3287.9552");
}

#[test]
fn opening_one_full_bar_can_have_a_higher_gross_than_opening_two() {
    let mut sample = example("02-tube-bundle");
    sample["policy"]["edge"] = json!(0);
    sample["policy"]["kerf"] = json!(1);
    for (i, v) in [5, 5, 11].iter().enumerate() {
        sample["stock"][i]["length"] = json!(v);
    }
    sample["parts"].as_array_mut().unwrap().truncate(1);
    sample["parts"][0]["length"] = json!(5);
    sample["parts"][0]["qty"] = json!(2);
    let mut input = optimize(sample);
    let ranked = evaluate(&input);
    assert_eq!(ranked["plan"]["summary"]["full_used"], 1);
    assert_eq!(ranked["plan"]["summary"]["gross"], 11);
    assert_eq!(ranked["gross_optimum_proven"], false);
    input["request"]["policy"]["prefer_remnants"] = json!(false);
    let least = evaluate(&input);
    assert_eq!(least["plan"]["summary"]["full_used"], 2);
    assert_eq!(least["plan"]["summary"]["gross"], 10);
    assert_eq!(least["gross_optimum_proven"], true);
}

fn repeat_bars(qty: u32, lengths: &[u32]) -> Value {
    let mut j = example("02-tube-bundle");
    j["policy"]["prefer_remnants"] = json!(false);
    j["policy"]["edge"] = json!(0);
    j["policy"]["kerf"] = json!(1);
    j["parts"].as_array_mut().unwrap().truncate(1);
    j["parts"][0]["length"] = json!(9);
    j["parts"][0]["qty"] = json!(qty);
    j["stock"] = Value::Array(
        lengths
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let mut bar = j["stock"][0].clone();
                bar["id"] = json!(format!("B{i}"));
                bar["length"] = json!(n);
                bar["kind"] = json!("full");
                bar["state"] = json!("available");
                bar
            })
            .collect(),
    );
    optimize(j)
}

#[test]
fn dominated_profile_stocks_do_not_exhaust_the_search() {
    let mut job = example("04-inner-corner");
    job["policy"]["edge"] = json!(0);
    job["policy"]["web"] = json!(0);
    job["parts"].as_array_mut().unwrap().truncate(1);
    job["parts"][0]["qty"] = json!(2);
    job["parts"][0]["outline"] = json!([[0, 0], [10, 0], [10, 10], [0, 10]]);
    let stock = job["stock"][0].clone();
    for count in [3, 4] {
        job["stock"] = Value::Array(
            (0..count)
                .map(|i| {
                    let mut row = stock.clone();
                    row["id"] = json!(format!("S{i}"));
                    row["length"] = json!(21 + i);
                    row["width"] = json!(10);
                    row
                })
                .collect(),
        );
        let input = json!({"review_version":1,"request":job,
            "settings":{"stock_rules":[{"stock_id":"S0",
            "keepouts":[[[0,0],[21,0],[21,10],[0,10]]]}]}});
        let result = evaluate(&input);
        assert_eq!(result["plan"]["summary"]["placed"], 2);
        assert_eq!(result["plan"]["layouts"][0]["stock_id"], "S1");
        assert_eq!(result["plan"]["search"]["budget_reached"], false, "{count}");
    }
}

#[test]
fn repeated_bar_run_does_not_compare_every_pair_of_counts() {
    let answer = evaluate(&repeat_bars(512, &[5109; 64]));
    let plan = &answer["plan"];
    assert_eq!(plan["summary"]["placed"], 512);
    assert_eq!(plan["summary"]["cuts"], 511);
    assert_eq!(plan["summary"]["stock_used"], 2);
    assert_eq!(plan["layouts"][0]["stock_id"], "B0");
    assert_eq!(
        plan["layouts"][0]["placements"].as_array().unwrap().len(),
        511
    );
    assert_eq!(plan["layouts"][1]["stock_id"], "B1");
    assert_eq!(answer["gross_optimum_proven"], true);
    let visits = plan["search"]["bar_nodes"].as_u64().unwrap();
    assert!(visits < 200_000, "{visits} ranked alternatives");
}

#[test]
fn identical_bars_use_the_best_eligible_prefix_without_a_count_table() {
    // One exact end saves a cut. The other stock size spends a full kerf.
    for (size, cuts) in [(29, 4), (30, 5)] {
        let mut packet = repeat_bars(5, &[size; 4]);
        packet["settings"] = json!({"currency":"USD","objective":"value","credit_bps":9997,
            "min_drop_length":9,"stock_rules":[
              {"stock_id":"B0","cost_micros":17},{"stock_id":"B1","cost_micros":10},
              {"stock_id":"B2","cost_micros":19},{"stock_id":"B3","cost_micros":9}]});
        let result = evaluate(&packet);
        let plan = &result["plan"];
        assert_eq!(plan["summary"]["placed"], 5);
        assert_eq!(plan["summary"]["stock_used"], 2);
        assert_eq!(plan["summary"]["cuts"], cuts);
        let boards = plan["layouts"].as_array().unwrap();
        for (id, count) in [("B3", 3), ("B1", 2)] {
            let board = boards.iter().find(|row| row["stock_id"] == id).unwrap();
            assert_eq!(board["placements"].as_array().unwrap().len(), count);
        }
        assert_eq!(plan["search"]["bar_nodes"], 0);
        assert_eq!(result["gross_optimum_proven"], true);
    }
}

#[test]
fn two_credited_tails_can_beat_one_uncredited_short_tail() {
    let mut packet = repeat_bars(2, &[8, 8]);
    packet["request"]["parts"][0]["length"] = json!(2);
    packet["settings"] = json!({"currency":"USD","objective":"value","credit_bps":10000,
        "min_drop_length":5,"stock_rules":[
          {"stock_id":"B0","cost_micros":8},{"stock_id":"B1","cost_micros":8}]});
    let result = evaluate(&packet);
    assert_eq!(result["plan"]["summary"]["stock_used"], 2);
    assert_eq!(result["report"]["net_cost_micros"], "6");
    assert_eq!(result["gross_optimum_proven"], false);
}

#[test]
fn uniform_capacity_can_prove_a_shortfall_without_claiming_completion() {
    let mut packet = repeat_bars(7, &[29; 3]);
    packet["request"]["stock"][1]["state"] = json!("held");
    let result = evaluate(&packet);
    let plan = &result["plan"];
    assert_eq!(plan["summary"]["placed"], 6);
    assert_eq!(plan["unplaced"].as_array().unwrap().len(), 1);
    assert_eq!(plan["unplaced"][0]["copy"], 7);
    assert_eq!(plan["search"]["bar_nodes"], 0);
    assert_eq!(result["gross_optimum_proven"], false);
}

fn two_rail_runs(first: (u32, u32), second: (u32, u32), bars: usize, length: u32) -> Value {
    let mut input = repeat_bars(first.1, &vec![length; bars]);
    input["request"]["parts"][0]["length"] = json!(first.0);
    let mut rail = input["request"]["parts"][0].clone();
    rail["id"] = json!("B");
    rail["length"] = json!(second.0);
    rail["qty"] = json!(second.1);
    rail["order"] = json!("WO-332");
    input["request"]["parts"].as_array_mut().unwrap().push(rail);
    input
}

#[test]
fn repeated_mixed_orders_share_every_bar_and_leave_only_the_last_tail() {
    for short in [66, 65] {
        let mut packet: Value =
            serde_json::from_str(include_str!("../samples/paired-rails.json")).unwrap();
        packet["request"]["parts"][1]["qty"] = json!(short);
        let answer = evaluate(&packet);
        let plan = &answer["plan"];
        assert_eq!(answer["method"], "bar_patterns");
        assert_eq!(answer["gross_optimum_proven"], true);
        assert_eq!(plan["summary"]["placed"], 33 + short);
        assert_eq!(plan["summary"]["cuts"], 66);
        assert_eq!(plan["summary"]["trim"], 33 * 29);
        assert_eq!(
            plan["summary"]["offcut_measure"],
            if short == 66 { 0 } else { 299 }
        );
        assert_eq!(plan["summary"]["stock_used"], 33);
        for board in plan["layouts"].as_array().unwrap() {
            let parts = board["placements"].as_array().unwrap();
            assert_eq!(parts.iter().filter(|p| p["line"] == "A").count(), 1);
        }
    }
}

#[test]
fn held_bar_withdraws_its_three_slots_and_names_each_missing_copy() {
    let mut packet: Value =
        serde_json::from_str(include_str!("../samples/paired-rails.json")).unwrap();
    packet["request"]["stock"][8]["state"] = json!("held");
    let answer = evaluate(&packet);
    let plan = &answer["plan"];
    assert_eq!(answer["method"], "bar_patterns");
    assert_eq!(answer["gross_optimum_proven"], false);
    assert_eq!(plan["summary"]["placed"], 96);
    assert_eq!(plan["summary"]["stock_used"], 32);
    assert_eq!(plan["summary"]["cuts"], 64);
    assert!(plan["layouts"]
        .as_array()
        .unwrap()
        .iter()
        .all(|b| b["stock_id"] != "RB-09"));
    let missing: Vec<_> = plan["unplaced"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["line"].as_str().unwrap(), p["copy"].as_u64().unwrap()))
        .collect();
    assert_eq!(missing, [("A", 33), ("B", 65), ("B", 66)]);
}

#[test]
fn two_different_fill_patterns_can_share_a_final_credited_piece() {
    let packet = two_rail_runs((1, 4), (2, 7), 3, 11);
    let answer = evaluate(&packet);
    assert_eq!(answer["method"], "bar_patterns");
    assert_eq!(answer["plan"]["summary"]["cuts"], 9);
    assert_eq!(answer["plan"]["summary"]["offcut_measure"], 6);
    assert_eq!(answer["gross_optimum_proven"], true);

    let mut priced = two_rail_runs((3, 2), (2, 3), 2, 9);
    priced["settings"] = json!({"currency":"USD","objective":"value","credit_bps":9999,
        "min_drop_length":2,"stock_rules":[
          {"stock_id":"B0","cost_micros":9},{"stock_id":"B1","cost_micros":18}]});
    let result = evaluate(&priced);
    assert_eq!(result["method"], "bar_patterns");
    assert_eq!(result["report"]["net_cost_micros"], "24");
    assert_eq!(result["plan"]["summary"]["cuts"], 4);
    assert_eq!(result["plan"]["layouts"][1]["stock_id"], "B1");
    assert_eq!(result["plan"]["layouts"][1]["offcuts"][0]["length"], 2);

    let mut packet = two_rail_runs((3, 1), (2, 1), 2, 9);
    packet["settings"] = json!({"currency":"USD","objective":"value","credit_bps":10000,
        "min_drop_length":5,"stock_rules":[
          {"stock_id":"B0","cost_micros":9},{"stock_id":"B1","cost_micros":9}]});
    let answer = evaluate(&packet);
    assert_eq!(answer["plan"]["summary"]["stock_used"], 2);
    assert_eq!(answer["report"]["net_cost_micros"], "7");
    assert_eq!(answer["gross_optimum_proven"], false);
}

#[test]
fn several_tails_cover_both_orders_and_only_the_extra_shorts_go_missing() {
    for short in [76, 80] {
        let mut packet: Value =
            serde_json::from_str(include_str!("../samples/paired-rails.json")).unwrap();
        packet["request"]["parts"][0]["qty"] = json!(23);
        packet["request"]["parts"][1]["qty"] = json!(short);
        let answer = evaluate(&packet);
        let plan = &answer["plan"];
        assert_eq!(plan["summary"]["placed"], 99);
        assert_eq!(plan["summary"]["stock_used"], 33);
        assert_eq!(plan["summary"]["cuts"], 76);
        assert_eq!(plan["summary"]["offcut_measure"], 990);
        assert_eq!(answer["gross_optimum_proven"], short == 76);
        assert_eq!(plan["search"]["budget_reached"], false);
        let missing: Vec<_> = plan["unplaced"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["line"].as_str().unwrap(), p["copy"].as_u64().unwrap()))
            .collect();
        assert_eq!(missing, (77..=short).map(|i| ("B", i)).collect::<Vec<_>>());
        let mut tails = 0;
        for bar in plan["layouts"].as_array().unwrap() {
            let parts = bar["placements"].as_array().unwrap();
            assert_eq!(parts.len(), 3);
            if parts.iter().any(|p| p["line"] == "A") {
                assert_eq!(bar["offcuts"], json!([]));
            } else {
                tails += 1;
                assert_eq!(bar["offcuts"][0]["length"], 99);
            }
        }
        assert_eq!(tails, 10);
    }
}

#[test]
fn equal_length_revisions_share_a_pattern_only_on_their_own_bars() {
    let mut packet: Value =
        serde_json::from_str(include_str!("../samples/paired-rails.json")).unwrap();
    let parts = packet["request"]["parts"].as_array_mut().unwrap();
    parts[0]["qty"] = json!(20);
    let mut other = parts[0].clone();
    other["id"] = json!("C");
    other["order"] = json!("WO-333");
    other["revision"] = json!("D");
    other["qty"] = json!(13);
    parts.push(other);
    let rules: Vec<_> = packet["request"]["stock"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, stock)| {
            let long = if i < 13 { "C" } else { "A" };
            json!({"stock_id":stock["id"],"allowed_lines":[long,"B"]})
        })
        .collect();
    packet["settings"]["stock_rules"] = json!(rules);
    let result = evaluate(&packet);
    assert_eq!(result["plan"]["summary"]["placed"], 99);
    assert_eq!(result["plan"]["summary"]["cuts"], 66);
    assert_eq!(result["gross_optimum_proven"], true);
    for board in result["plan"]["layouts"].as_array().unwrap() {
        let id = board["stock_id"].as_str().unwrap();
        let (long, order, revision) = if id <= "RB-13" {
            ("C", "WO-333", "D")
        } else {
            ("A", "WO-331", "C")
        };
        let rails = board["placements"].as_array().unwrap();
        let p = rails.iter().find(|p| p["line"] == long).unwrap();
        assert_eq!(p["order"], order);
        assert_eq!(p["revision"], revision);
        assert_eq!(rails.iter().filter(|p| p["line"] == "B").count(), 2);
    }

    // Now only 19 bars permit A. No 99-piece layout is possible: three
    // pieces per bar permit at most one long rail on each.
    packet["settings"]["stock_rules"][13]["allowed_lines"] = json!(["C", "B"]);
    let limited = evaluate(&packet);
    let plan = &limited["plan"];
    assert_eq!(plan["summary"]["placed"], 98);
    assert_eq!(plan["unplaced"].as_array().unwrap().len(), 1);
    // Keep all 33 long rails. Two A rails can share a bar, and a third
    // short rail fits on the bar that cannot take the missing A.
    assert_eq!(plan["unplaced"][0]["line"], "B");
    assert_eq!(plan["unplaced"][0]["copy"], 66);
    assert_eq!(plan["summary"]["net"], 32602);
    assert_eq!(plan["summary"]["cuts"], 67);
    assert_eq!(limited["gross_optimum_proven"], false);
    for bar in plan["layouts"].as_array().unwrap() {
        let banned = if bar["stock_id"].as_str().unwrap() <= "RB-14" {
            "A"
        } else {
            "C"
        };
        assert!(bar["placements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["line"] != banned));
    }
}

#[test]
fn gross_proof_survives_a_limited_credit_search() {
    let mut packet: Value =
        serde_json::from_str(include_str!("../samples/paired-rails.json")).unwrap();
    packet["request"]["parts"][0]["qty"] = json!(23);
    packet["request"]["parts"][1]["qty"] = json!(76);
    let rules: Vec<_> = packet["request"]["stock"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| json!({"stock_id":s["id"],"cost_micros":1028}))
        .collect();
    packet["settings"] = json!({"currency":"USD","objective":"value",
        "clamp_end":25,"credit_bps":5000,"stock_rules":rules});
    let answer = evaluate(&packet);
    // Net part length alone fits the gross length of 32 bars. No
    // physical bar takes more than three rails, so 99 require 33.
    let plan = &answer["plan"];
    assert_eq!(plan["summary"]["placed"], 99);
    assert_eq!(plan["summary"]["stock_used"], 33);
    assert_eq!(plan["search"]["budget_reached"], true);
    assert_eq!(answer["gross_optimum_proven"], true);
    // Each of ten 99 mm tails earns 49 micro-units after rounding.
    assert_eq!(answer["report"]["net_cost_micros"], "33434");
}

#[test]
fn multiple_tails_can_be_necessary_even_at_the_copy_limit() {
    // All occupied lengths are multiples of 35, at most 980 per bar.
    // 256 * (140 + 105) = 64 * 980, attained by four of each per bar.
    let packet = two_rail_runs((139, 256), (104, 256), 64, 999);
    let answer = evaluate(&packet);
    let plan = &answer["plan"];
    assert_eq!(plan["summary"]["placed"], 512);
    assert_eq!(plan["summary"]["stock_used"], 64);
    assert_eq!(plan["summary"]["cuts"], 512);
    assert_eq!(plan["summary"]["offcut_measure"], 64 * 19);
    assert_eq!(answer["gross_optimum_proven"], true);
    assert_eq!(plan["search"]["budget_reached"], false);
    for bar in plan["layouts"].as_array().unwrap() {
        assert_eq!(bar["offcuts"][0]["length"], 19);
    }
}

#[test]
fn a_tail_shorter_than_one_cut_can_defeat_the_aggregate_count_bound() {
    // Each 5 mm bar accepts one 3 mm rail and a 2 mm kerf, but
    // a 4 mm rail cannot be separated from the 1 mm remainder.
    let mut packet = two_rail_runs((4, 1), (3, 2), 2, 5);
    packet["request"]["policy"]["kerf"] = json!(2);
    let answer = evaluate(&packet);
    let plan = &answer["plan"];
    assert_eq!(plan["summary"]["placed"], 2);
    assert_eq!(plan["summary"]["stock_used"], 2);
    assert_eq!(plan["summary"]["cuts"], 2);
    assert_eq!(plan["unplaced"][0]["line"], "A");
    assert_eq!(plan["search"]["budget_reached"], false);
    assert_eq!(answer["gross_optimum_proven"], false);

    // Now only the exact-end long rail fits. Leave the second bar closed.
    packet["request"]["parts"][0]["length"] = json!(5);
    packet["request"]["parts"][1]["length"] = json!(4);
    let answer = evaluate(&packet);
    let plan = &answer["plan"];
    assert_eq!(plan["summary"]["placed"], 1);
    assert_eq!(plan["summary"]["stock_used"], 1);
    assert_eq!(plan["summary"]["cuts"], 0);
    assert_eq!(plan["unplaced"][0]["line"], "B");
    assert_eq!(plan["unplaced"][1]["line"], "B");
}

#[test]
fn more_than_one_tail_still_compares_drop_thresholds_and_rounded_credits() {
    // Packing 4 + 4 + 3 + 3 together would discard a two-unit tail.
    // Another two-bar, five-cut split retains all eighteen units.
    let mut packet = two_rail_runs((4, 2), (3, 3), 2, 20);
    packet["settings"]["min_drop_length"] = json!(4);
    let answer = evaluate(&packet);
    let plan = &answer["plan"];
    assert_eq!(plan["summary"]["placed"], 5);
    assert_eq!(plan["summary"]["cuts"], 5);
    assert_eq!(plan["summary"]["offcut_measure"], 18);
    for bar in plan["layouts"].as_array().unwrap() {
        assert!(bar["offcuts"][0]["length"].as_i64().unwrap() >= 4);
    }

    // With a 50% credit the three-unit tail on B0 and two on B1
    // recover 4 + 3 micro-units. Swapping the tails recovers 2 + 4.
    let mut priced = two_rail_runs((2, 1), (1, 3), 3, 15);
    priced["request"]["policy"]["kerf"] = json!(3);
    priced["request"]["policy"]["edge"] = json!(2);
    priced["settings"] = json!({"currency":"USD","objective":"value","credit_bps":5000,
        "handling_micros":1,"stock_rules":[
            {"stock_id":"B0","cost_micros":40},{"stock_id":"B1","cost_micros":48},
            {"stock_id":"B2","cost_micros":86}]});
    let result = evaluate(&priced);
    assert_eq!(result["report"]["net_cost_micros"], "83");
    assert_eq!(result["plan"]["layouts"][0]["offcuts"][0]["length"], 3);
    assert_eq!(result["plan"]["layouts"][1]["offcuts"][0]["length"], 2);
}

#[test]
fn repeated_nonflush_bars_are_interchangeable_only_with_the_same_permissions() {
    let packet = two_rail_runs((3, 4), (5, 2), 3, 10);
    let answer = evaluate(&packet);
    assert_eq!(answer["plan"]["summary"]["placed"], 6);
    assert_eq!(answer["plan"]["summary"]["cuts"], 6);
    assert_eq!(answer["method"], "bar_patterns");
    assert_eq!(answer["gross_optimum_proven"], true);

    let mut protected = two_rail_runs((3, 2), (2, 4), 2, 9);
    protected["settings"]["stock_rules"] = json!([{"stock_id":"B1","allowed_lines":["A"]}]);
    let answer = evaluate(&protected);
    assert_ne!(answer["method"], "bar_patterns");
    assert_eq!(answer["plan"]["summary"]["placed"], 5);
    assert_eq!(answer["gross_optimum_proven"], false);
}

#[test]
fn repeated_remnant_can_attain_the_gross_floor_above_a_shorter_bar() {
    let mut packet = repeat_bars(2, &[19, 9]);
    packet["request"]["policy"]["prefer_remnants"] = json!(true);
    packet["request"]["stock"][0]["kind"] = json!("remnant");
    let answer = evaluate(&packet);
    assert_eq!(answer["plan"]["layouts"][0]["stock_id"], "B0");
    assert_eq!(answer["gross_optimum_proven"], true);

    // Two shorter bars cover the job with no cuts. The remnant preference
    // still selects B0, but this time it cannot certify a gross tie.
    let mut alternative = packet["request"]["stock"][1].clone();
    alternative["id"] = json!("B2");
    packet["request"]["stock"]
        .as_array_mut()
        .unwrap()
        .push(alternative);
    let answer = evaluate(&packet);
    assert_eq!(answer["plan"]["layouts"][0]["stock_id"], "B0");
    assert_eq!(answer["gross_optimum_proven"], false);
}

#[test]
fn equal_rounded_credit_prefers_the_earlier_physical_bar() {
    // Of 22 legal splits only 19+8 and 8+19 cost ten micro-units.
    // Pricing the two tails together instead would admit the wrong split.
    let mut packet = repeat_bars(27, &[245, 245]);
    packet["settings"] = json!({"currency":"USD","objective":"value","credit_bps":10000,
        "min_drop_length":5,"stock_rules":[
          {"stock_id":"B0","cost_micros":9},{"stock_id":"B1","cost_micros":9}]});
    let result = evaluate(&packet);
    assert_eq!(result["report"]["net_cost_micros"], "10");
    for (i, count) in [19, 8].into_iter().enumerate() {
        let board = &result["plan"]["layouts"][i];
        assert_eq!(board["stock_id"], format!("B{i}"));
        assert_eq!(board["placements"].as_array().unwrap().len(), count);
    }
}

#[test]
fn repeated_credit_run_preserves_the_last_micro_unit() {
    let mut packet = repeat_bars(512, &[5109; 64]);
    packet["settings"]["objective"] = json!("value");
    packet["settings"]["currency"] = json!("USD");
    packet["settings"]["credit_bps"] = json!(9997);
    packet["settings"]["min_drop_length"] = json!(1);
    packet["settings"]["stock_rules"] = Value::Array(
        (0..64)
            .map(|i| json!({"stock_id":format!("B{i}"),"cost_micros":238732+i}))
            .collect(),
    );
    let result = evaluate(&packet);
    let plan = &result["plan"];
    assert_eq!(plan["summary"]["placed"], 512);
    assert_eq!(plan["summary"]["cuts"], 511);
    assert_eq!(plan["summary"]["stock_used"], 2);
    assert_eq!(plan["layouts"][0]["stock_id"], "B0");
    assert_eq!(
        plan["layouts"][0]["placements"].as_array().unwrap().len(),
        511
    );
    assert_eq!(plan["layouts"][1]["stock_id"], "B1");
    let credit = 238733_i64 * 5099 * 9997 / (5109 * 10000);
    assert_eq!(
        result["report"]["net_cost_micros"],
        (238732 + 238733 - credit).to_string()
    );
    let visits = plan["search"]["bar_nodes"].as_u64().unwrap();
    assert!(visits < 1_400_000, "{visits} ranked alternatives");
}

#[test]
fn rotated_profile_grid_preserves_holes_and_one_tick_clearance() {
    let mut job = example("04-inner-corner");
    job["policy"]["edge"] = json!(0.5);
    job["policy"]["kerf"] = json!(0.999);
    job["policy"]["web"] = json!(0.002);
    job["parts"].as_array_mut().unwrap().truncate(1);
    let p = &mut job["parts"][0];
    p["qty"] = json!(2);
    p["angles"] = json!([90]);
    p["outline"] = json!([[0, 0], [20, 0], [20, 10], [0, 10]]);
    p["holes"] = json!([[[2, 3], [5, 3], [5, 6], [2, 6]]]);
    job["stock"][0]["length"] = json!(11);
    job["stock"][0]["width"] = json!(42.001);
    let mut held = job["stock"][0].clone();
    held["id"] = json!("unavailable");
    held["state"] = json!("held");
    job["stock"].as_array_mut().unwrap().insert(0, held);
    let mut input = json!({"review_version":1,"request":job});
    let result = evaluate(&input);
    assert_eq!(result["method"], "rectangular_grid");
    assert_eq!(result["gross_optimum_proven"], true);
    let used = &result["plan"]["layouts"][0];
    assert_eq!(used["stock_id"], "S-4");
    let parts = used["placements"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    for (i, part) in parts.iter().enumerate() {
        assert_eq!(part["angle"], 90);
        assert_eq!(part["copy"], i + 1);
        let y = [2.5, 23.501][i];
        assert!(part["holes"][0]
            .as_array()
            .unwrap()
            .contains(&json!([7.5, y])));
    }
    input["request"]["stock"][1]["width"] = json!(42);
    let less = evaluate(&input);
    assert_ne!(less["method"], "rectangular_grid");
    assert_eq!(less["plan"]["summary"]["placed"], 1);
    assert_eq!(less["gross_optimum_proven"], false);
}

fn reserved_bar_job(qty: u32) -> Value {
    let len = qty * 10 - 1;
    let mut p = repeat_bars(qty, &[len, len]);
    let mut other = p["request"]["parts"][0].clone();
    other["id"] = json!("B");
    other["order"] = json!("WO-B");
    p["request"]["parts"].as_array_mut().unwrap().push(other);
    p["settings"]["stock_rules"] = json!([{"stock_id":"B1","allowed_lines":["A"]}]);
    p
}

#[test]
fn two_reserved_runs_require_all_five_hundred_twelve_slots() {
    let p = reserved_bar_job(256);
    let r = evaluate(&p);
    assert_eq!(r["plan"]["summary"]["placed"], 512);
    assert_eq!(r["plan"]["summary"]["cuts"], 510);
    for layout in r["plan"]["layouts"].as_array().unwrap() {
        let line = if layout["stock_id"] == "B1" { "A" } else { "B" };
        assert!(layout["placements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["line"] == line));
    }
}

#[test]
fn eligibility_chain_needs_to_move_an_earlier_line_to_another_bar() {
    let mut p = repeat_bars(40, &[399, 399, 399]);
    for line in ["B", "C"] {
        let mut part = p["request"]["parts"][0].clone();
        part["id"] = json!(line);
        p["request"]["parts"].as_array_mut().unwrap().push(part);
    }
    // All lines have two options. A must leave B0 so that B and C fit.
    p["settings"]["stock_rules"] = json!([
        {"stock_id":"B0","allowed_lines":["A","B","C"]},
        {"stock_id":"B1","allowed_lines":["B","C"]},
        {"stock_id":"B2","allowed_lines":["A"]}]);
    let r = evaluate(&p);
    assert_eq!(r["plan"]["summary"]["placed"], 120);
    assert_eq!(r["plan"]["summary"]["cuts"], 117);
}

#[test]
fn irrelevant_sections_must_not_spend_the_assignment_budget() {
    let mut p = reserved_bar_job(1);
    for i in 0..15 {
        let mut bar = p["request"]["stock"][0].clone();
        bar["id"] = json!(format!("EXTRA{i}"));
        bar["section"] = json!("DIFFERENT");
        p["request"]["stock"].as_array_mut().unwrap().push(bar);
    }
    let r = evaluate(&p);
    assert_eq!(r["plan"]["summary"]["placed"], 2);
    assert_eq!(r["plan"]["search"]["budget_reached"], false);
}

#[test]
fn two_useful_tails_beat_a_large_tail_and_a_scrap_of_equal_total_length() {
    let mut p = repeat_bars(4, &[35, 35]);
    p["settings"]["min_drop_length"] = json!(10);
    let r = evaluate(&p);
    // 3+1 would leave 5 and 25. Only the latter can be retained.
    for board in r["plan"]["layouts"].as_array().unwrap() {
        assert_eq!(board["offcuts"][0]["length"], 15);
    }
}

#[test]
fn a_long_run_can_gain_a_kerf_by_opening_a_second_bar() {
    // 25 nines on one bar require 24 cuts. On 12 + 13, only 23 cuts.
    let r = evaluate(&repeat_bars(25, &[29, 129, 119, 249]));
    let summary = &r["plan"]["summary"];
    assert_eq!(summary["placed"], 25);
    assert_eq!(summary["gross"], 248);
    assert_eq!(summary["cuts"], 23);
    assert_eq!(r["gross_optimum_proven"], true);
}

#[test]
fn identical_dimensions_preserve_order_restrictions_and_cost() {
    let mut p = repeat_bars(12, &[119, 129, 129, 260]);
    let mut other = p["request"]["parts"][0].clone();
    other["order"] = json!("WO-OTHER");
    other["id"] = json!("B");
    other["qty"] = json!(13);
    p["request"]["parts"].as_array_mut().unwrap().push(other);
    p["settings"]["currency"] = json!("USD");
    p["settings"]["objective"] = json!("value");
    p["settings"]["stock_rules"] = json!([
      {"stock_id":"B0","allowed_lines":["A"],"cost_micros":40},
      {"stock_id":"B1","allowed_lines":["A"],"cost_micros":1},
      {"stock_id":"B2","allowed_lines":["B"],"cost_micros":50},
      {"stock_id":"B3","cost_micros":49}
    ]);
    let r = evaluate(&p);
    assert_eq!(r["plan"]["summary"]["placed"], 25);
    assert_eq!(r["report"]["net_cost_micros"], "49");
    assert_eq!(r["plan"]["layouts"][0]["stock_id"], "B3");
    assert_eq!(r["gross_optimum_proven"], false);
}

#[test]
fn a_full_run_of_five_hundred_twelve_respects_each_tail_and_hold() {
    let mut p = repeat_bars(512, &[5122, 2562, 2562, 5122]);
    p["settings"]["clamp_end"] = json!(3);
    p["request"]["stock"][0]["state"] = json!("held");
    p["settings"]["stock_rules"] = json!([{"stock_id":"B3","allowed_lines":[]}]);
    let r = evaluate(&p);
    assert_eq!(r["plan"]["summary"]["placed"], 512);
    assert_eq!(r["plan"]["summary"]["cuts"], 510);
    assert_eq!(r["plan"]["summary"]["stock_used"], 2);
    assert_eq!(r["gross_optimum_proven"], true);
    assert_eq!(r["plan"]["search"]["budget_reached"], false);
}

#[test]
fn a_proven_length_tie_can_still_waste_a_fresh_bar() {
    let mut sample = example("02-tube-bundle");
    sample["policy"]["edge"] = json!(0);
    sample["policy"]["kerf"] = json!(1);
    let mut stock = vec![];
    for i in 0..17 {
        let mut bar = sample["stock"][0].clone();
        bar["id"] = json!(format!("S{i}"));
        bar["kind"] = json!(if i < 2 { "remnant" } else { "full" });
        bar["length"] = json!(10);
        stock.push(bar);
    }
    sample["stock"] = json!(stock);
    sample["parts"].as_array_mut().unwrap().truncate(2);
    for (i, len) in [6, 5].iter().enumerate() {
        sample["parts"][i]["length"] = json!(len);
        sample["parts"][i]["qty"] = json!(1);
    }
    let mut input = optimize(sample);
    input["settings"]["stock_rules"] = json!([{"stock_id":"S1","allowed_lines":["A"]}]);
    let ranked = evaluate(&input);
    let s = &ranked["plan"]["summary"];
    assert_eq!(s["placed"], 2);
    assert_eq!(s["full_used"], 0);
    assert_eq!(s["gross"], 20);
    assert_eq!(ranked["gross_optimum_proven"], true);
}

#[test]
fn explicit_prices_can_change_the_selected_physical_bar() {
    let mut job = example("02-tube-bundle");
    job["parts"].as_array_mut().unwrap().truncate(1);
    let mut input = optimize(job);
    input["settings"]["objective"] = json!("value");
    input["settings"]["currency"] = json!("USD");
    input["settings"]["stock_rules"] = json!([
        {"stock_id":"B-01","cost_micros":2000000},
        {"stock_id":"B-02","cost_micros":1100000},
        {"stock_id":"B-03","cost_micros":1200000}]);
    let answer = evaluate(&input);
    assert_eq!(answer["plan"]["layouts"][0]["stock_id"], "B-02");
    assert_eq!(answer["report"]["net_cost_micros"], "1100000");
    input["settings"]["stock_rules"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(cutstock::review_json(&input.to_string()).contains("B-03"));
}

#[test]
fn linear_saw_has_a_kerf_but_no_invented_cross_section_travel() {
    let result = evaluate(&optimize(example("02-tube-bundle")));
    assert!(result["report"]["stock"][0]["cut_span"].is_null());
    assert_eq!(result["report"]["stock"][0]["saw_loss"], "6");
}

fn plate() -> Value {
    optimize(json!({
        "version":1,"job_id":"MEASURED","process":"laser","unit":"mm",
        "stock_revision":"S1","demand_revision":"D1",
        "policy":{"edge":0,"kerf":1,"web":0,"search":"multi","prefer_remnants":true},
        "stock":[{"id":"R","kind":"remnant","state":"available","material":"A","thickness":1,"length":100,"width":80}],
        "parts":[{"id":"X","order":"O","part":"Panel","revision":"A","qty":1,"material":"A","thickness":1,"angles":[0],
            "outline":[[0,0],[45,0],[45,30],[0,30]]}]
    }))
}

#[test]
fn skip_an_unnecessary_remnant_without_overriding_reservations() {
    let mut input = plate();
    let request = &mut input["request"];
    request["stock"][0]["length"] = json!(55);
    request["stock"][0]["width"] = json!(38);
    request["stock"].as_array_mut().unwrap().push(json!({
        "id":"F","state":"available","kind":"full","length":95,"width":31,"thickness":1,"material":"A"
    }));
    request["parts"][0]["qty"] = json!(2);
    let review = evaluate(&input);
    assert_eq!(review["plan"]["summary"]["placed"], 2);
    assert_eq!(review["plan"]["summary"]["stock_used"], 1);
    assert_eq!(review["report"]["stock"][0]["stock_id"], "F");
    assert_eq!(review["gross_optimum_proven"], true);
    input["settings"]["stock_rules"] = json!([{"stock_id":"F","allowed_lines":[]}]);
    let restricted = evaluate(&input);
    assert_eq!(restricted["plan"]["summary"]["placed"], 1);
    assert_eq!(restricted["report"]["stock"][0]["stock_id"], "R");
    assert_eq!(restricted["gross_optimum_proven"], false);
}

#[test]
fn nested_angles_need_different_orientations_on_the_same_plate() {
    let mut input = plate();
    let job = &mut input["request"];
    job["process"] = json!("plasma");
    job["policy"]["kerf"] = json!(3);
    job["policy"]["web"] = json!(2);
    job["stock"] = json!([
        {"id":"F","state":"available","kind":"full","length":60,"width":66,"thickness":1,"material":"A"},
        {"id":"R","state":"available","kind":"remnant","length":99,"width":50,"thickness":1,"material":"A"}
    ]);
    job["parts"] = json!([
        {"id":"B1","order":"O","part":"Bracket","revision":"A","qty":2,"material":"A","thickness":1,"angles":[90],
            "outline":[[0,27],[5,27],[5,5],[49,5],[49,0],[0,0]]},
        {"id":"B2","order":"O","part":"Bracket","revision":"B","qty":2,"material":"A","thickness":1,"angles":[90],
            "outline":[[0,0],[28,0],[28,5],[5,5],[5,37],[0,37]]},
        {"id":"B3","order":"P","part":"Brace","revision":"C","qty":2,"material":"A","thickness":1,"angles":[0,90,180,270],
            "outline":[[0,0],[69,0],[69,5],[5,5],[5,44],[0,44]]}
    ]);
    let r = evaluate(&input);
    assert_eq!(r["plan"]["summary"]["placed"], 6);
    assert_eq!(r["plan"]["summary"]["stock_used"], 2);
}

#[test]
fn adjacent_source_arcs_must_meet_only_at_their_shared_vertex() {
    for (vertices, bulges) in [
        (json!([[0, 0], [10, 0], [0, -0.1]]), json!([0.05, 0, 0])),
        (
            json!([[0, 0], [10, 0], [0, -0.1]]),
            json!([0.05, -0.005, 0]),
        ),
        (json!([[10, 0], [0, -0.1], [0, 0]]), json!([0, 0, 0.05])),
        (json!([[0, 0], [10, 0], [0, 0.1]]), json!([-0.05, 0, 0])),
    ] {
        let mut input = plate();
        input["request"]["parts"][0]["outline"] = vertices;
        input["settings"]["curves"] = json!([{"line":"X","tolerance":0.4,"outline":bulges}]);
        let r = cutstock::review_json(&input.to_string());
        assert!(r.contains("Adjacent"), "{r}");
    }
    let mut input = plate();
    input["request"]["parts"][0]["holes"] = json!([[[1, 2], [11, 2], [1, 1.9]]]);
    input["settings"]["curves"] =
        json!([{"line":"X","tolerance":0.4,"outline":[0,0,0,0],"holes":[[0.05,0,0]]}]);
    assert!(cutstock::review_json(&input.to_string()).contains("Adjacent"));
    // The opposite bulge bends away from the returning edge.
    input["settings"]["curves"][0]["holes"] = json!([[-0.05, 0, 0]]);
    assert_eq!(evaluate(&input)["plan"]["status"], "complete");
}

#[test]
fn the_middle_of_a_measured_diamond_is_a_legal_origin() {
    let mut input = plate();
    input["request"]["stock"][0]["length"] = json!(10);
    input["request"]["stock"][0]["width"] = json!(10);
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [4, 0], [4, 4], [0, 4]]);
    input["settings"]["stock_rules"] =
        json!([{"stock_id":"R","boundary":[[5,0],[10,5],[5,10],[0,5]]}]);
    for (edge, placed) in [(0., 1), (0.5, 1), (0.707, 1), (0.708, 0)] {
        input["request"]["policy"]["edge"] = json!(edge);
        let r = evaluate(&input);
        assert_eq!(r["plan"]["summary"]["placed"], placed, "edge={edge}");
        if edge == 0.707 {
            let p = &r["plan"]["layouts"][0]["placements"][0]["bounds"];
            assert_eq!((&p["x"], &p["y"]), (&json!(3), &json!(3)));
        }
    }
}

#[test]
fn a_narrow_off_center_slot_between_two_slopes() {
    let mut input = plate();
    input["request"]["stock"][0]["length"] = json!(10);
    input["request"]["stock"][0]["width"] = json!(10);
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [4, 0], [4, 4], [0, 4]]);
    for boundary in [
        json!([[0, 0], [10, 2], [0, 10]]),
        json!([[0, 10], [10, 2], [0, 0]]),
    ] {
        input["settings"]["stock_rules"] = json!([{"stock_id":"R","boundary":boundary}]);
        for (edge, placed) in [(0.60, 1), (0.61, 0)] {
            input["request"]["policy"]["edge"] = json!(edge);
            let r = evaluate(&input);
            assert_eq!(r["plan"]["summary"]["placed"], placed, "edge={edge}");
        }
    }
}

#[test]
fn sub_tick_translation_window_on_long_slope_has_legal_rows() {
    let mut input = plate();
    let j = &mut input["request"];
    j["policy"] = json!({"edge":1,"kerf":0.5,"web":0,"search":"multi","prefer_remnants":false});
    j["stock"][0]["length"] = json!(20);
    j["parts"][0]["outline"] = json!([[0, 0], [7.024, 0], [7.024, 7], [0, 7]]);
    for (top, right, placed) in [(13.951, 26.951, 1), (13.950, 26.950, 0)] {
        input["request"]["stock"][0]["width"] = json!(right);
        input["settings"]["stock_rules"] =
            json!([{"stock_id":"R","boundary":[[0,0],[20,13],[20,right],[0,top]]}]);
        let r = evaluate(&input);
        assert_eq!(r["plan"]["summary"]["placed"], placed, "height={right}");
        if placed == 1 {
            let rect = &r["plan"]["layouts"][0]["placements"][0]["bounds"];
            let x = (rect["x"].as_f64().unwrap() * 1000.).round() as i64;
            let y = (rect["y"].as_f64().unwrap() * 1000.).round() as i64;
            // Both integer normal distances must reach ceil(sqrt(569)*1000).
            assert_eq!(20 * y - 13 * (x + 7024), 23854);
            assert_eq!(20 * (13951 - y - 7000) + 13 * x, 23854);
        }
    }
}

#[test]
fn a_distant_notch_cannot_remove_the_only_sloped_fit() {
    let mut input = plate();
    input["request"]["stock"][0]["length"] = json!(10);
    input["request"]["stock"][0]["width"] = json!(10);
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [4, 0], [4, 4], [0, 4]]);
    input["request"]["policy"]["edge"] = json!(0.6);
    let mut boundary = json!([[0, 0], [10, 2], [8, 2.5], [7, 4.4], [0, 10]]);
    for _ in 0..2 {
        input["settings"]["stock_rules"] = json!([{"stock_id":"R","boundary":boundary}]);
        let r = evaluate(&input);
        assert_eq!(r["plan"]["summary"]["placed"], 1);
        boundary.as_array_mut().unwrap().reverse();
    }
}

#[test]
fn similar_blanks_still_honor_restrictions_and_one_identity_per_sheet() {
    let mut input = plate();
    let request = &mut input["request"];
    request["parts"][0]["qty"] = json!(2);
    request["parts"][0]["outline"] = json!([[0, 0], [90, 0], [90, 70], [0, 70]]);
    request["stock"] = Value::Array(
        (0..6)
            .map(|i| {
                let mut row = request["stock"][0].clone();
                row["id"] = json!(format!("R{i}"));
                row
            })
            .collect(),
    );
    input["settings"]["stock_rules"] = json!([
        {"stock_id":"R0","allowed_lines":[]},
        {"stock_id":"R1","keepouts":[[[45,35],[55,35],[55,45],[45,45]]]},
        {"stock_id":"R2","boundary":[[0,0],[100,0],[0,80]]}
    ]);
    let r = evaluate(&input);
    let ids: Vec<_> = r["plan"]["layouts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["stock_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["R3", "R4"]);
}

#[test]
fn undersized_sheets_do_not_consume_the_fitting_set_budget() {
    let mut input = plate();
    let j = &mut input["request"];
    j["policy"]["prefer_remnants"] = json!(false);
    j["parts"][0]["outline"] = json!([[0, 0], [4, 0], [4, 4], [0, 4]]);
    j["stock"] = Value::Array(
        (0..24)
            .map(|i| {
                let length = if i < 20 {
                    8. + f64::from(i) / 100.
                } else if i < 22 {
                    9.
                } else {
                    10.
                };
                json!({"id":format!("P{i}"),"state":"available","kind":"full","length":length,
               "width":8,"material":"A","thickness":1})
            })
            .collect(),
    );
    for qty in [2, 4] {
        input["request"]["parts"][0]["qty"] = json!(qty);
        let r = evaluate(&input);
        assert_eq!(r["plan"]["summary"]["placed"], qty);
        assert_eq!(r["plan"]["summary"]["gross"], qty * 36);
    }
}

#[test]
fn measured_stock_has_no_preferred_start_or_winding() {
    let mut input = plate();
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [4, 0], [4, 4], [0, 4]]);
    input["request"]["parts"][0]["qty"] = json!(2);
    input["request"]["policy"]["prefer_remnants"] = json!(false);
    input["request"]["stock"] = Value::Array(
        (0..10)
            .map(|i| {
                let length = if i < 8 { 8 } else { i + 1 };
                json!({"id":format!("M{i}"),"kind":"remnant","state":"available","length":length,
               "width":8,"material":"A","thickness":1})
            })
            .collect(),
    );
    input["settings"]["stock_rules"] = Value::Array(
        (0..8)
            .map(|i| {
                let mut vertices = [[0., 0.], [8., 0.], [8., 8.], [0., 8.]];
                if i >= 4 {
                    vertices.reverse();
                }
                vertices.rotate_left(i % 4);
                json!({"stock_id":format!("M{i}"),"boundary":vertices})
            })
            .collect(),
    );
    let r = evaluate(&input);
    assert_eq!(r["plan"]["summary"]["gross"], 72);
    assert_eq!(r["gross_optimum_proven"], true);
    assert_eq!(
        r["input"]["settings"]["stock_rules"][5]["boundary"],
        input["settings"]["stock_rules"][5]["boundary"]
    );
}

#[test]
fn interchangeable_stock_ids_cannot_crowd_out_a_better_plate() {
    let mut input = plate();
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [4, 0], [4, 4], [0, 4]]);
    input["request"]["parts"][0]["qty"] = json!(2);
    input["request"]["policy"]["prefer_remnants"] = json!(false);
    for count in [1, 7, 8, 62] {
        input["request"]["stock"] = Value::Array(
            (0..count + 2)
                .map(|n| {
                    let w = if n < count {
                        8
                    } else if n == count {
                        9
                    } else {
                        10
                    };
                    json!({"id":format!("B{n}"),"state":"available","kind":"full","material":"A",
                   "length":w,"width":8,"thickness":1})
                })
                .collect(),
        );
        let r = evaluate(&input);
        assert_eq!(r["plan"]["summary"]["gross"], 72, "count={count}");
        assert_eq!(r["plan"]["layouts"][0]["stock_id"], format!("B{count}"));
        assert_eq!(r["gross_optimum_proven"], true);
    }
}

#[test]
fn a_measured_drop_is_a_polygon_not_its_bounding_blank() {
    let mut input = plate();
    input["settings"]["stock_rules"] =
        json!([{"stock_id":"R","boundary":[[0,0],[30,0],[30,40],[100,40],[100,80],[0,80]]}]);
    let review = evaluate(&input);
    assert_eq!(review["plan"]["summary"]["gross"], 5200);
    assert_eq!(review["report"]["stock"][0]["gross"], "5200");
    let shape = &review["plan"]["layouts"][0]["placements"][0]["bounds"];
    assert!(shape["y"].as_f64().unwrap() >= 40.);
    assert_eq!(review["report"]["stock"][0]["drops"], json!([]));
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [45, 0], [45, 41], [0, 41]]);
    assert_eq!(evaluate(&input)["plan"]["status"], "unplaced");
}

#[test]
fn a_clamp_zone_vetoes_an_otherwise_valid_profile_placement() {
    let mut input = plate();
    input["settings"]["stock_rules"] =
        json!([{"stock_id":"R","keepouts":[[[0,0],[50,0],[50,80],[0,80]]]}]);
    let r = evaluate(&input);
    assert_eq!(r["plan"]["status"], "complete");
    assert!(
        r["plan"]["layouts"][0]["placements"][0]["bounds"]["x"]
            .as_f64()
            .unwrap()
            >= 50.
    );
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [51, 0], [51, 30], [0, 30]]);
    assert_eq!(evaluate(&input)["plan"]["status"], "unplaced");
}

#[test]
fn a_bulge_cannot_buy_an_illegal_fit_by_chord_approximation() {
    let mut input = plate();
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [20, 0], [20, 10], [0, 10]]);
    input["request"]["parts"][0]["qty"] = json!(2);
    input["settings"]["curves"] = json!([{"line":"X","tolerance":0.1,"outline":[0,0,1,0]}]);
    let r = evaluate(&input);
    assert_eq!(r["plan"]["status"], "complete");
    let net = r["plan"]["summary"]["net"].as_f64().unwrap();
    assert!((net - 2.0 * (200. + 50. * std::f64::consts::PI)).abs() < 8.);
    assert_eq!(r["report"]["approximation"]["max_error"], 0.1);
    assert_eq!(r["report"]["approximation"]["required_gap"], 1.2);
    let b = &r["plan"]["layouts"][0]["placements"][0]["bounds"];
    assert!(b["x"].as_f64().unwrap() >= 0.1 && b["y"].as_f64().unwrap() >= 0.1);
    assert_eq!(
        r["input"],
        serde_json::to_value(
            serde_json::from_value::<cutstock::ReviewInput>(input.clone()).unwrap()
        )
        .unwrap()
    );
    input["settings"]["curves"][0]["tolerance"] = json!(0.001);
    let failure = cutstock::review_json(&input.to_string());
    assert!(failure.contains("64"), "{failure}");
}

#[test]
fn negative_bulge_reduces_area_instead_of_reversing_the_contour() {
    let mut input = plate();
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [20, 0], [20, 25], [0, 25]]);
    input["settings"]["curves"] = json!([{"line":"X","tolerance":0.1,"outline":[0,0,-1,0]}]);
    let net = evaluate(&input)["plan"]["summary"]["net"].as_f64().unwrap();
    assert!((net - (500. - 50. * std::f64::consts::PI)).abs() < 4.);
}

#[test]
fn normalized_browser_numbers_are_portable_but_evidence_is_exact() {
    let input = optimize(example("02-tube-bundle"));
    let mut saved = evaluate(&input);
    saved["input"]["request"]["stock"][0]["length"] = json!(6000);
    let replay =
        |r: &Value| cutstock::review_against(r, serde_json::from_value(input.clone()).unwrap());
    assert!(replay(&saved).is_ok());
    saved["input"]["request"]["stock"][0]["length"] = json!(6000.00000001);
    assert!(replay(&saved).is_err());
}

#[test]
fn validating_a_draft_does_not_publish_a_layout() {
    let mut input = optimize(example("02-tube-bundle"));
    let check = |r: &Value| {
        serde_json::from_str::<Value>(&cutstock::validate_review_json(&r.to_string())).unwrap()
    };
    let ok = check(&input);
    assert_eq!(ok["status"], "valid");
    assert!(ok.get("plan").is_none());
    input["settings"]["stock_rules"] = json!([{"stock_id":"B-03","allowed_lines":["unknown"]}]);
    assert_eq!(check(&input)["status"], "invalid");
}

#[test]
fn an_internal_arc_does_not_inflate_a_straight_outer_contour() {
    let mut input = plate();
    input["request"]["stock"] = json!([
        {"id":"S","kind":"full","state":"available","material":"A","thickness":1,"length":10,"width":10},
        {"id":"T","kind":"full","state":"available","material":"A","thickness":1,"length":11,"width":11}
    ]);
    input["request"]["parts"][0]["outline"] = json!([[0, 0], [10, 0], [10, 10], [0, 10]]);
    input["request"]["parts"][0]["holes"] = json!([[[4, 4], [6, 4], [6, 6], [4, 6]]]);
    input["settings"]["curves"] = json!([{"line":"X","tolerance":0.05,
        "outline":[0,0,0,0],"holes":[[0.1,0,0,0]]}]);
    let r = evaluate(&input);
    assert_eq!(r["plan"]["summary"]["gross"], 100);
    assert_eq!(r["report"]["approximation"]["required_edge"], 0);
    assert_eq!(r["report"]["approximation"]["required_gap"], 1);
    assert_eq!(r["gross_optimum_proven"], true);
    // A curved external feature with an enlarged clearance band can
    // exclude a smaller blank. The adjusted geometry cannot certify it.
    input["settings"]["curves"][0]["outline"] = json!([-0.05, 0, 0, 0]);
    let r = evaluate(&input);
    assert_eq!(r["plan"]["summary"]["gross"], 121);
    assert_eq!(r["gross_optimum_proven"], false);
}

#[test]
fn two_bulges_make_a_round_opening_and_separation_is_conservative() {
    let mut input = plate();
    input["request"]["parts"][0]["holes"] = json!([[[5, 10], [15, 10]]]);
    input["settings"]["curves"] =
        json!([{"line":"X","tolerance":0.1,"outline":[0,0,0,0],"holes":[[1,1]]}]);
    let r = evaluate(&input);
    assert!(
        (r["plan"]["summary"]["net"].as_f64().unwrap() - (1350. - 25. * std::f64::consts::PI))
            .abs()
            < 3.
    );
    input["request"]["parts"][0]["holes"] = json!([[[0.12, 10], [10.12, 10]]]);
    assert!(cutstock::review_json(&input.to_string()).contains("separate"));
}

#[test]
fn command_keeps_streamed_jobs_and_invalid_responses_separate() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_nest-plan"))
        .arg("--review-lines")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = optimize(example("02-tube-bundle"));
    writeln!(child.stdin.take().unwrap(), "{{}}\n{input}").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let rows: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["status"], "invalid");
    assert_eq!(rows[1], evaluate(&input));
}
