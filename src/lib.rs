//! Deterministic, preview-only cutting stock layouts. No I/O, machine commands or reservations.
mod contact;
mod curves;
mod engine;
mod geometry;
mod linear;
pub mod model;
pub mod output;
mod panels;
mod profile;
mod report;
pub mod review;
pub use review::{
    prepare_review, review_against, review_json, validate_review_json, Review, ReviewInput,
};
mod saw;
mod slicing;
mod solver;
mod stocksets;
mod surface;
use model::Job;
pub use model::{PartRow, Policy, Request, StockRow};
pub use output::{Plan, Reason, Status};
use serde_json::{json, Value};

/// Validate a request, search deterministic placements, replay checks, and report every copy.
///
/// ```
/// let data = include_str!("../examples/02-tube-bundle/input.json");
/// let input: cutstock::Request = serde_json::from_str(data)?;
/// let plan = cutstock::plan(input)?;
/// assert_eq!(plan.status, cutstock::Status::Complete);
/// assert_eq!(plan.summary.stock_used, 2);
/// assert_eq!(plan.layouts[0].cuts[0].kerf.0, 3000); // thousandths of a millimetre
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
pub fn plan(request: Request) -> Result<Plan, String> {
    let job = Job::checked(request)?;
    let answer = job.solve();
    job.audit(&answer)
        .map_err(|e| format!("Plan check failed. {e}"))?;
    Ok(job.render(&answer))
}
pub fn from_json(input: &str) -> Result<Value, String> {
    if input.len() > 1_048_576 {
        return Err("Job exceeds the 1 MiB preview limit.".into());
    }
    let request = serde_json::from_str(input.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Invalid job. {e}"))?;
    serde_json::to_value(plan(request)?).map_err(|e| e.to_string())
}
pub fn plan_json(input: &str) -> String {
    from_json(input)
        .unwrap_or_else(|e| json!({"version":1,"status":"invalid","plan_only":true,"error":e}))
        .to_string()
}

// A private input and output buffer per single-threaded WebAssembly instance. The caller
// copies the reply before the next invocation. No raw pointer is dereferenced by Rust.
#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::RefCell;
    thread_local! {
        static INPUT:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
        static OUTPUT:RefCell<String>=const{RefCell::new(String::new())};
    }
    #[no_mangle]
    pub extern "C" fn reserve_input(size: usize) -> usize {
        if size > 1_048_576 {
            return 0;
        }
        INPUT.with(|cell| {
            let mut bytes = cell.borrow_mut();
            bytes.resize(size, 0);
            bytes.as_mut_ptr() as usize
        })
    }
    #[no_mangle]
    pub extern "C" fn solve_job() -> usize {
        solve(super::plan_json)
    }
    #[no_mangle]
    pub extern "C" fn review_job() -> usize {
        solve(super::review_json)
    }
    #[no_mangle]
    pub extern "C" fn validate_review() -> usize {
        solve(super::validate_review_json)
    }
    fn solve(operation: fn(&str) -> String) -> usize {
        let answer =
            INPUT.with(|cell| operation(std::str::from_utf8(&cell.borrow()).unwrap_or("")));
        OUTPUT.with(|cell| {
            *cell.borrow_mut() = answer;
            cell.borrow().as_ptr() as usize
        })
    }
    #[no_mangle]
    pub extern "C" fn result_len() -> usize {
        OUTPUT.with(|cell| cell.borrow().len())
    }
}
