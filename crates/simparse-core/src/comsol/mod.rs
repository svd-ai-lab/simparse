mod binary;
mod mesh;
mod mesh_summary;
mod settings;
mod solution;

pub use mesh::export_vtu;
pub use mesh_summary::{MeshSequenceSummary, MeshStep, MeshSummary, mesh_summary};
pub use settings::{ModelSettings, Selection, Setting, SettingChange, compare_settings, settings};
pub use solution::{
    SavedCandidate, SavedMesh, SavedQuery, SavedSelection, SavedSolution, SavedState,
    SolutionVector, select_saved_states, solution_vector, solutions,
};

use crate::{Result, SimparseError};
use std::{fs::File, io::Read, path::Path};
use zip::ZipArchive;

fn invalid(reason: impl Into<String>) -> SimparseError {
    SimparseError::Parse(reason.into())
}

fn archive(path: &Path) -> Result<ZipArchive<File>> {
    Ok(ZipArchive::new(File::open(path)?)?)
}

fn read_member(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let member = zip.by_name(name)?;
    if member.size() > limit {
        return Err(invalid(format!(
            "{name} exceeds the {limit}-byte decoding limit"
        )));
    }
    let mut data = Vec::new();
    member.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(invalid("decompressed member exceeds limit"));
    }
    Ok(data)
}

fn definition(zip: &mut ZipArchive<File>) -> Result<String> {
    String::from_utf8(read_member(zip, "dmodel.xml", 256 << 20)?)
        .map_err(|_| invalid("dmodel.xml is not UTF-8"))
}

fn document(xml: &str) -> Result<roxmltree::Document<'_>> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| invalid(e.to_string()))?;
    if !doc.root_element().has_tag_name("Model") {
        return Err(invalid("expected Model in dmodel.xml"));
    }
    Ok(doc)
}
