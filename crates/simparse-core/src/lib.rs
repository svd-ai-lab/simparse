pub mod comsol;
mod dispatch;
mod error;
mod ir;
pub mod parsers;
mod schema;
mod summary;

pub use dispatch::{detect_format, inspect_path, scan_paths};
pub use error::{Result, SimparseError};
pub use parsers::abaqus::inspect_abaqus_inp;
pub use parsers::comsol::inspect_comsol_mph;
pub use parsers::flotherm::inspect_flotherm_floxml;
pub use parsers::flotherm::inspect_flotherm_pack;
pub use parsers::hfss::inspect_hfss_aedt;
pub use parsers::icepak::inspect_icepak_tzr;
pub use parsers::inspect_fluent_hdf5;
pub use parsers::inspect_mechanical_mechdb;
pub use parsers::matfile::{MatFileSummary, MatVariable, inspect_mat_file};
pub use parsers::simulink::{
    SimulinkModelSummary, SimulinkSolver, StateflowCounts, inspect_simulink_model,
};
pub use schema::*;
pub use summary::*;
