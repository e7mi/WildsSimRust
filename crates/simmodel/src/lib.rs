pub mod charm_appraiser;
pub mod charm_import;
pub mod config;
pub mod csv_util;
pub mod error;
pub mod file_operation;
pub mod job;
pub mod model;
pub mod parse_util;
pub mod searcher;
pub mod simulator;
mod solver;

// The same checks as in tests/, but built with a solver that splits its trees after
// a few steps, which small problems would otherwise never reach.
#[cfg(test)]
extern crate self as simmodel;
#[cfg(test)]
#[path = "../tests/solver_exact.rs"]
mod solver_exact;

pub use uuid::Uuid;

pub use charm_import::{parse_charms, CharmImport};
pub use config::{move_column, GridOrders, LogicConfig, ViewConfig, GRID_CONFIG_CSV};
pub use error::{SimError, SimResult};
pub use file_operation::FileOperation;
pub use job::{Job, JobOutput, JobResult, JobState};
pub use model::*;
pub use searcher::Searcher;
pub use simulator::Simulator;
