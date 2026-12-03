pub mod compute_wci;
pub mod ops;
#[allow(clippy::module_inception)]
pub mod wci;
const NO_CYCLEWAY_FOUND_SCORE: i32 = -2; // If there is no cycleway found for an edge, cycle component of WCI.
