use super::*;
use crate::{geometry::conflicts, review::Strategy};
use serde_json::{json, Value};

fn square_job() -> Job {
    Job::checked(serde_json::from_value(json!({
        "version":1,"job_id":"CORNER","process":"plasma","unit":"mm",
        "stock_revision":"S1","demand_revision":"D1",
        "policy":{"edge":0,"kerf":3,"web":2,"search":"multi","prefer_remnants":false},
        "stock":[{"id":"S","kind":"full","state":"available","material":"A","thickness":1,"length":7,"width":8}],
        "parts":[{"id":"T","order":"O","part":"Tab","revision":"A","qty":2,"material":"A","thickness":1,
                  "angles":[0],"outline":[[0,0],[2,0],[2,2],[0,2]]}]
    })).unwrap()).unwrap()
}

fn first() -> Value {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/single-sheets.json")).unwrap();
    rows[0]["request"].clone()
}

fn checked(job: Value) -> Job {
    Job::checked(serde_json::from_value(job).unwrap()).unwrap()
}

#[test]
fn a_three_four_five_gap_needs_the_ordinary_round_corner_fallback() {
    let job = square_job();
    let catalog = Catalog::new(&job);
    let (cost, id) = target(&job, &catalog, None).unwrap();
    let cache = Contacts::new(&job, false);
    // Displacement (5,6) between origins gives exactly (3,4) between
    // corners. Neither the axis nor the diagonal can certify this tangent.
    let ring = &job.parts[0].shapes[0].outer;
    assert!(!conflicts(ring, &shifted(ring, 5000, 6000), job.gap));
    assert!(conflicts(ring, &shifted(ring, 4999, 6000), job.gap));
    assert!(propose(&job, &cache, cost, id).is_none());
    let plan = job.select(Strategy::Optimize).solution;
    assert!(plan.missing.is_empty());
    assert_eq!(plan.boards[id].parts.len(), 2);
    job.audit(&plan).unwrap();
}

#[test]
fn a_miss_inside_repair_preserves_the_deeper_search() {
    let job = square_job();
    let mut calls = 0;
    // One node cannot place both pieces. The same iteration loop as in
    // production must reach the probe, miss, then resume the 64-node pass.
    let (result, visits, limited) = super::super::repair::repair_with(
        &job,
        &mut [None, None],
        &mut Catalog::new(&job),
        None,
        1,
        |job, cache, cost, id| {
            calls += 1;
            let proposal = propose(job, cache, cost, id);
            assert!(proposal.is_none());
            proposal
        },
    );
    assert_eq!(calls, 1);
    assert!(!limited);
    assert!(visits > 1 && visits <= 65);
    let plan = result.expect("deep pass found a legal round corner");
    assert_eq!(plan.boards[0].parts.len(), 2);
    job.audit(&plan).unwrap();
}

#[test]
fn ceil_clearance_rejects_a_diagonal_rounding_error_and_keeps_axis_contact() {
    let ring = [[0, 0], [2, 0], [2, 2], [0, 2]];
    let planes = directions(&ring, &ring, 3);
    let certifies = |dx: i64, dy: i64| {
        planes
            .iter()
            .any(|p| p.normal[0] * dx + p.normal[1] * dy >= p.rhs)
    };
    assert!(conflicts(&ring, &shifted(&ring, 4, 4), 3));
    assert!(!certifies(4, 4));
    assert!(certifies(5, 0) && certifies(-5, 0));
    assert!(!conflicts(&ring, &shifted(&ring, 5, 0), 3));
    let extreme = [[0, 0], [100_000_000, 0], [1, 100_000_000]];
    assert!(directions(&extreme, &extreme, 200_000_000)
        .iter()
        .all(|p| p.rhs > 0));
}

#[test]
fn catalog_must_have_a_joint_policy_and_gross_floor() {
    let mut job = checked(first());
    let catalog = Catalog::new(&job);
    let (cost, id) = target(&job, &catalog, None).unwrap();
    assert_eq!(id, 1);
    assert!(target(&job, &catalog, Some(cost)).is_none());
    job.economics.value_first = true;
    for (i, s) in job.stocks.iter_mut().enumerate() {
        s.value = Some(if i == 0 { 1 } else { 20 });
    }
    let priced = Catalog::new(&job);
    assert_eq!(priced.targets[0].1, 1);
    assert!(target(&job, &priced, None).is_none());

    let mut input = first();
    input["stock"][0]["kind"] = json!("remnant");
    input["stock"][1]["kind"] = json!("full");
    let job = checked(input);
    let preferred = Catalog::new(&job);
    assert_eq!(preferred.targets[0].1, 1);
    assert!(target(&job, &preferred, None).is_none());
}

#[test]
fn a_workholding_zone_or_measured_edge_disables_the_box_probe() {
    let mut job = square_job();
    job.stocks[0]
        .surface
        .keepouts
        .push(vec![[0, 0], [100, 0], [0, 100]]);
    let catalog = Catalog::new(&job);
    assert!(!catalog.targets.is_empty());
    assert!(target(&job, &catalog, None).is_none());
    job.stocks[0].surface.keepouts.clear();
    job.stocks[0].surface.boundary = vec![[0, 0], [7000, 0], [7000, 8000], [0, 8000]];
    assert!(target(&job, &Catalog::new(&job), None).is_none());
}

#[test]
fn truncated_catalog_must_not_claim_a_global_floor() {
    let mut input = first();
    let plate = input["stock"][0].clone();
    input["stock"] = Value::Array(
        (0..14)
            .map(|n| {
                let mut stock = plate.clone();
                stock["id"] = json!(format!("X{n}"));
                stock["length"] = json!(85 + n);
                stock
            })
            .collect(),
    );
    let job = checked(input);
    let catalog = Catalog::new(&job);
    assert!(!catalog.targets.is_empty());
    assert!(!catalog.cheapest(Some(catalog.targets[0].0)));
    assert!(target(&job, &catalog, None).is_none());
}

#[test]
fn rotation_sequence_removes_only_permutations_of_identical_copies() {
    let mut job = first();
    job["parts"].as_array_mut().unwrap().truncate(2);
    job["parts"][0]["qty"] = json!(2);
    job["parts"][1]["qty"] = json!(2);
    let job = checked(job);
    let cache = Contacts::new(&job, false);
    let mut r = Rotations::new(&job, &cache, job.usable(0)).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    loop {
        assert!(seen.insert(r.keys()));
        if !r.next() {
            break;
        }
    }
    assert_eq!(seen.len(), 3 * 10);
}
