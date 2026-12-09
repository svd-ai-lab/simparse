use super::{archive, binary::Cursor, definition, document, invalid, read_member};
use crate::Result;
use roxmltree::{Document, Node};
use serde::Serialize;
use std::{collections::BTreeMap, fs::File, path::Path};
use zip::ZipArchive;

const MAX_INVENTORIED_STATES: usize = 100_000;

#[derive(Debug, Serialize)]
pub struct SavedSolution {
    pub sequence: String,
    pub study: Option<String>,
    pub study_name: Option<String>,
    pub analysis_type: String,
    pub solution_count: usize,
    pub total_size: usize,
    pub solution_resource: String,
    pub static_resource: Option<String>,
    pub block_resource: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times_s: Option<Vec<f64>>,
    pub xmesh_resources: Vec<String>,
    pub native_state: String,
    pub step: Option<String>,
    pub step_name: Option<String>,
    pub savepoint: Option<String>,
    pub meshes: Vec<SavedMesh>,
    pub outer_parameters: BTreeMap<String, f64>,
    pub states: Vec<SavedState>,
    pub parameter_names: Vec<String>,
    pub missing_evidence: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct SavedMesh {
    pub resource: String,
    pub geometries: Vec<String>,
    pub archive_member_present: bool,
}

#[derive(Debug, Serialize)]
pub struct SavedState {
    pub solnum: usize,
    pub time_s: Option<f64>,
    pub parameters: BTreeMap<String, f64>,
}

#[derive(Debug, Serialize)]
pub struct SolutionVector {
    pub solution: SavedSolution,
    pub solnum: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_s: Option<f64>,
    pub real: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imaginary: Option<Vec<f64>>,
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|child| child.has_tag_name(name))
}

fn text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)?.text().map(str::trim)
}

fn reference<'a>(node: Node<'a, '_>, name: &str, prefix: &str) -> Option<&'a str> {
    text(node, name)?
        .strip_prefix(prefix)
        .filter(|tag| !tag.is_empty())
}

fn resource<'a>(node: Node<'a, '_>, name: &str, class: &str) -> Option<&'a str> {
    let resource = child(node, name)?;
    (resource.attribute("class") == Some(class))
        .then(|| resource.attribute("resource"))
        .flatten()
}

fn tagged<'a, 'input>(node: Node<'a, 'input>, name: &str, tag: &str) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|child| child.has_tag_name(name) && child.attribute("tag") == Some(tag))
}

fn numbers(value: &str) -> Option<Vec<f64>> {
    value
        .split(',')
        .map(|part| part.trim().parse::<f64>().ok().filter(|n| n.is_finite()))
        .collect()
}

fn names(value: &str) -> Option<Vec<&str>> {
    let mut parts = value.split(',');
    let count = parts.next()?.trim().parse::<usize>().ok()?;
    let names: Vec<_> = parts
        .map(|part| part.trim().strip_prefix('\'')?.strip_suffix('\''))
        .collect::<Option<_>>()?;
    (count == names.len()).then_some(names)
}

fn named_values(node: Node<'_, '_>, keys: &str, values: &str) -> Option<BTreeMap<String, f64>> {
    let names = names(text(node, keys)?)?;
    if names.is_empty() {
        return Some(BTreeMap::new());
    }
    let values = numbers(text(node, values)?)?;
    if names.len() != values.len() {
        return None;
    }
    let count = names.len();
    let parameters: BTreeMap<_, _> = names.into_iter().map(str::to_owned).zip(values).collect();
    (count == parameters.len()).then_some(parameters)
}

fn has_resource(zip: &mut ZipArchive<File>, resource: &str) -> bool {
    zip.by_name(resource).is_ok_and(|member| member.size() > 0)
}

fn inventory(doc: &Document<'_>, zip: &mut ZipArchive<File>) -> Result<Vec<SavedSolution>> {
    let model = doc.root_element();
    let Some(data) = child(model, "SolutionData") else {
        return Ok(Vec::new());
    };
    let studies = child(model, "StudyList");
    let mut results = Vec::new();
    for sequence in child(model, "SolverSequenceList")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(|node| node.has_tag_name("SolverSequence"))
    {
        let Some(binding) = reference(sequence, "solutionnative", "/soldata/") else {
            continue;
        };
        let saved = tagged(data, "SolutionNative", binding)
            .ok_or_else(|| invalid(format!("missing saved solution {binding}")))?;
        let Some(solution_resource) = resource(saved, "solution", "SOLUTION") else {
            continue;
        };
        let sequence_tag = sequence
            .attribute("tag")
            .ok_or_else(|| invalid("saved solution sequence has no tag"))?;
        let study = reference(sequence, "study", "/study/");
        let study_node = study.and_then(|tag| tagged(studies?, "Study", tag));
        let study_name = study_node.and_then(|node| node.attribute("name"));
        let savepoint = reference(sequence, "savePoint", "/soldata/");
        let point = savepoint.and_then(|tag| tagged(data, "SavePoint", tag));
        let step = point
            .and_then(|node| text(node, "study"))
            .and_then(|value| value.split_once('/'))
            .filter(|(owner, tag)| Some(*owner) == study && !tag.is_empty())
            .map(|(_, tag)| tag);
        let step_name = step.and_then(|tag| {
            study_node?
                .descendants()
                .find(|node| {
                    node.has_tag_name("StudyFeature") && node.attribute("tag") == Some(tag)
                })?
                .attribute("name")
        });
        let meshes: Vec<_> = point
            .into_iter()
            .flat_map(|point| point.children())
            .filter_map(|node| {
                let resource = resource(node, "xmesh", "XMESH")?;
                Some(SavedMesh {
                    resource: resource.into(),
                    geometries: text(node, "geomsSolvedFor")
                        .and_then(names)
                        .unwrap_or_default()
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    archive_member_present: has_resource(zip, resource),
                })
            })
            .collect();
        let xmesh_resources = meshes.iter().map(|mesh| mesh.resource.clone()).collect();

        let solution_count = text(saved, "solnumDescriptions")
            .and_then(|value| value.split(',').next())
            .and_then(|count| count.parse().ok())
            .unwrap_or_default();
        let total_size = text(saved, "totalSize")
            .and_then(|size| size.parse().ok())
            .unwrap_or_default();
        if total_size == 0 {
            continue;
        }
        let analysis_type = text(saved, "analysisType").unwrap_or_default();
        let time_values = text(saved, "tListReal")
            .and_then(numbers)
            .filter(|values| values.len() == solution_count);
        let times_s = (analysis_type == "TIME" && text(saved, "unit") == Some("1,'s'"))
            .then(|| time_values.clone())
            .flatten();
        let outer = named_values(sequence, "paramNames", "paramVals");
        let info = child(sequence, "SolutionInfo");
        let inner_names = info.and_then(|node| names(text(node, "pNames")?));
        let outer_axes = info.and_then(|node| names(text(node, "pNamesOuter")?));
        let mut missing_evidence = Vec::new();
        if step.is_none() {
            missing_evidence.push("missing_study_step");
        }
        if !has_resource(zip, solution_resource) {
            missing_evidence.push("missing_solution_member");
        }
        if meshes.is_empty() || meshes.iter().any(|mesh| !mesh.archive_member_present) {
            missing_evidence.push("missing_mesh_witness");
        } else if meshes.len() != 1 {
            missing_evidence.push("unresolved_per_state_mesh");
        }
        if outer.is_none() && text(sequence, "paramNames").is_some() {
            missing_evidence.push("unresolved_outer_parameters");
        }
        let inner = inner_names.as_deref().and_then(|axes| {
            let [name] = axes else { return None };
            let values = numbers(text(info?, "pLists")?)?;
            (values.len() == solution_count).then_some((*name, values))
        });
        if !matches!(analysis_type, "STATIONARY") && inner.is_none() && times_s.is_none() {
            missing_evidence.push("unresolved_inner_parameters");
        }
        if solution_count == 0 {
            missing_evidence.push("missing_saved_state_numbers");
        }
        let unresolved_outer = outer_axes.is_some_and(|axes| !axes.is_empty());
        if unresolved_outer {
            missing_evidence.push("unresolved_outer_state_mapping");
        }
        let listed = if solution_count > MAX_INVENTORIED_STATES {
            missing_evidence.push("state_inventory_limit_exceeded");
            0
        } else if unresolved_outer {
            0
        } else {
            solution_count
        };
        let states = (0..listed)
            .map(|index| SavedState {
                solnum: index + 1,
                time_s: times_s.as_ref().map(|values| values[index]),
                parameters: inner.as_ref().map_or_else(BTreeMap::new, |(name, values)| {
                    BTreeMap::from([(String::from(*name), values[index])])
                }),
            })
            .collect();
        results.push(SavedSolution {
            sequence: sequence_tag.into(),
            study: study.map(str::to_owned),
            study_name: study_name.map(str::to_owned),
            analysis_type: analysis_type.into(),
            solution_count,
            total_size,
            solution_resource: solution_resource.into(),
            static_resource: resource(saved, "solutionStatic", "SOLUTIONSTATIC").map(str::to_owned),
            block_resource: resource(saved, "solutionBlock", "SOLUTIONBLOCK").map(str::to_owned),
            times_s,
            xmesh_resources,
            native_state: binding.into(),
            step: step.map(str::to_owned),
            step_name: step_name.map(str::to_owned),
            savepoint: savepoint.map(str::to_owned),
            meshes,
            outer_parameters: outer.unwrap_or_default(),
            states,
            parameter_names: inner_names
                .unwrap_or_default()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            missing_evidence,
        });
    }
    Ok(results)
}

pub fn solutions(path: &Path) -> Result<Vec<SavedSolution>> {
    let mut zip = archive(path)?;
    let xml = definition(&mut zip)?;
    inventory(&document(&xml)?, &mut zip)
}

#[derive(Default)]
pub struct SavedQuery<'a> {
    pub study: Option<&'a str>,
    pub step: Option<&'a str>,
    pub sequence: Option<&'a str>,
    pub solnum: Option<usize>,
    pub outer_parameters: BTreeMap<String, f64>,
    pub parameters: BTreeMap<String, f64>,
    pub time_s: Option<f64>,
}

#[derive(Serialize)]
pub struct SavedCandidate<'a> {
    pub solution: &'a SavedSolution,
    pub state: &'a SavedState,
    pub aliases: Vec<&'a str>,
}

#[derive(Serialize)]
pub struct SavedSelection<'a> {
    pub status: &'static str,
    pub matches: Vec<SavedCandidate<'a>>,
    pub unresolved: Vec<&'a SavedSolution>,
}

fn same_value(left: f64, right: f64) -> bool {
    left.is_finite() && right.is_finite() && (left - right).abs() <= right.abs() * 1e-9
}

fn values_match(actual: &BTreeMap<String, f64>, expected: &BTreeMap<String, f64>) -> bool {
    expected.iter().all(|(name, wanted)| {
        actual
            .get(name)
            .is_some_and(|value| same_value(*value, *wanted))
    })
}

pub fn select_saved_states<'a>(
    entries: &'a [SavedSolution],
    query: &SavedQuery<'_>,
) -> SavedSelection<'a> {
    let mut matches: Vec<SavedCandidate<'a>> = Vec::new();
    let mut unresolved = Vec::new();
    let mut sweep_containers = Vec::new();
    for entry in entries {
        if query
            .sequence
            .is_some_and(|wanted| entry.sequence != wanted)
            || query.study.is_some_and(|wanted| {
                entry.study.as_deref() != Some(wanted)
                    && entry.study_name.as_deref() != Some(wanted)
            })
            || query.step.is_some_and(|wanted| {
                entry.step.is_some()
                    && entry.step.as_deref() != Some(wanted)
                    && entry.step_name.as_deref() != Some(wanted)
            })
        {
            continue;
        }
        if entry
            .missing_evidence
            .contains(&"unresolved_outer_state_mapping")
        {
            if query.outer_parameters.is_empty() || query.sequence.is_some() {
                unresolved.push(entry);
            } else {
                sweep_containers.push(entry);
            }
            continue;
        }
        if !values_match(&entry.outer_parameters, &query.outer_parameters) {
            if entry
                .missing_evidence
                .contains(&"unresolved_outer_parameters")
            {
                unresolved.push(entry);
            }
            continue;
        }
        if (query.step.is_some() && entry.step.is_none())
            || entry.missing_evidence.contains(&"missing_solution_member")
            || entry.states.is_empty()
            || ((!query.parameters.is_empty() || query.time_s.is_some())
                && entry
                    .missing_evidence
                    .contains(&"unresolved_inner_parameters"))
        {
            unresolved.push(entry);
            continue;
        }
        for state in &entry.states {
            if query.solnum.is_some_and(|wanted| state.solnum != wanted)
                || !values_match(&state.parameters, &query.parameters)
                || query.time_s.is_some_and(|wanted| {
                    !state
                        .time_s
                        .is_some_and(|actual| same_value(actual, wanted))
                })
            {
                continue;
            }
            let alias = matches.iter_mut().find(|known| {
                entry.study == known.solution.study
                    && entry.step == known.solution.step
                    && entry.native_state == known.solution.native_state
                    && entry.savepoint.is_some()
                    && entry.savepoint == known.solution.savepoint
                    && entry.outer_parameters == known.solution.outer_parameters
                    && state.solnum == known.state.solnum
            });
            if let Some(known) = alias {
                known.aliases.push(&entry.sequence);
            } else {
                matches.push(SavedCandidate {
                    solution: entry,
                    state,
                    aliases: Vec::new(),
                });
            }
        }
    }
    if matches.is_empty() {
        unresolved.extend(sweep_containers);
    }
    let status = match matches.as_slice() {
        [] if !unresolved.is_empty() => "missing_state_evidence",
        [] => "missing_state",
        [_] if !unresolved.is_empty() => "ambiguous",
        [candidate]
            if candidate.solution.meshes.len() != 1
                || !candidate.solution.meshes[0].archive_member_present =>
        {
            "missing_mesh_witness"
        }
        [_] => "selected",
        _ => "ambiguous",
    };
    SavedSelection {
        status,
        matches,
        unresolved,
    }
}

pub fn solution_vector(
    path: &Path,
    sequence: Option<&str>,
    solnum: Option<usize>,
) -> Result<SolutionVector> {
    let mut zip = archive(path)?;
    let xml = definition(&mut zip)?;
    let mut inventory = inventory(&document(&xml)?, &mut zip)?;
    if let Some(tag) = sequence {
        inventory.retain(|entry| entry.sequence == tag);
    }
    let solution = match inventory.len() {
        0 => return Err(invalid("no matching saved COMSOL solution")),
        1 => inventory.pop().unwrap(),
        _ => {
            let tags = inventory
                .iter()
                .map(|entry| entry.sequence.as_str())
                .collect::<Vec<_>>();
            return Err(invalid(format!(
                "multiple saved solutions {tags:?}; specify a sequence"
            )));
        }
    };
    let solnum = match solnum {
        Some(index) if (1..=solution.solution_count).contains(&index) => index,
        Some(index) => {
            return Err(invalid(format!(
                "solution number {index} is outside 1..={}",
                solution.solution_count
            )));
        }
        None if solution.solution_count == 1 => 1,
        None => {
            return Err(invalid(format!(
                "solution has {} saved vectors; specify a solution number",
                solution.solution_count
            )));
        }
    };

    let (real, imaginary) = match solution.analysis_type.as_str() {
        "STATIONARY" if solution.solution_count == 1 => {
            let resource = solution
                .static_resource
                .as_deref()
                .ok_or_else(|| invalid("missing SolutionStatic payload"))?;
            decode_static(
                &read_member(&mut zip, resource, 1 << 30)?,
                solution.total_size,
            )?
        }
        "TIME" => {
            let resource = solution
                .block_resource
                .as_deref()
                .ok_or_else(|| invalid("missing SolutionBlock payload"))?;
            decode_time(
                &read_member(&mut zip, resource, 1 << 30)?,
                solution.total_size,
                solution.solution_count,
                solnum,
            )?
        }
        analysis => {
            return Err(invalid(format!(
                "unsupported COMSOL solution type {analysis:?}"
            )));
        }
    };
    let time_s = solution.times_s.as_ref().map(|times| times[solnum - 1]);
    Ok(SolutionVector {
        solution,
        solnum,
        time_s,
        real,
        imaginary,
    })
}

fn zeros(cursor: &mut Cursor<'_>, count: usize) -> Result<()> {
    if cursor.take(count)?.iter().any(|&byte| byte != 0) {
        return Err(invalid("unsupported SolutionStatic flags"));
    }
    Ok(())
}

fn decode_static(bytes: &[u8], expected: usize) -> Result<(Vec<f64>, Option<Vec<f64>>)> {
    let mut cursor = Cursor(bytes);
    cursor.object("SolutionStatic")?;
    zeros(&mut cursor, 1)?;
    for value in [31, 9, 1, 1] {
        cursor.expect(value)?;
    }
    zeros(&mut cursor, 32)?;

    let count = cursor.u32()?;
    if count == 0 || count != expected {
        return Err(invalid(
            "SolutionStatic vector size disagrees with dmodel.xml",
        ));
    }
    for (index, word) in cursor
        .words(count, 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
    {
        if u32::from_le_bytes(*word) as usize != index {
            return Err(invalid(
                "unsupported SolutionStatic degree-of-freedom index layout",
            ));
        }
    }
    zeros(&mut cursor, 16)?;
    read_vector(&mut cursor, count, 1, 1)
}

fn decode_time(
    bytes: &[u8],
    vector_size: usize,
    solution_count: usize,
    solnum: usize,
) -> Result<(Vec<f64>, Option<Vec<f64>>)> {
    let mut cursor = Cursor(bytes);
    cursor.object("SolutionBlock")?;
    cursor.expect(31)?;
    zeros(&mut cursor, 1)?;
    for value in [9, 1, 3, solution_count] {
        cursor.expect(value)?;
    }
    for descriptor in cursor.words(solution_count, 5)?.as_chunks::<5>().0 {
        if *descriptor != [1, 0, 0, 0, 0] {
            return Err(invalid("unsupported SolutionBlock series layout"));
        }
    }
    cursor.expect(solution_count)?;
    read_vector(&mut cursor, vector_size, solution_count, solnum)
}

fn read_vector(
    cursor: &mut Cursor<'_>,
    count: usize,
    solution_count: usize,
    solnum: usize,
) -> Result<(Vec<f64>, Option<Vec<f64>>)> {
    if count == 0 {
        return Err(invalid("solution vector is empty"));
    }
    let mut selected = None;
    for current in 1..=solution_count {
        let vector = vector_bytes(cursor, count)?;
        if current == solnum {
            selected = Some(vector);
        }
    }
    let (values, width) = selected.ok_or_else(|| invalid("missing primary solution vector"))?;
    let mut real = Vec::with_capacity(count);
    let mut imaginary = (width == 16).then(|| Vec::with_capacity(count));
    for value in values.chunks_exact(width) {
        real.push(finite(&value[..8])?);
        if let Some(imaginary) = &mut imaginary {
            imaginary.push(finite(&value[8..])?);
        }
    }
    Ok((real, imaginary))
}

fn vector_bytes<'a>(cursor: &mut Cursor<'a>, count: usize) -> Result<(&'a [u8], usize)> {
    let width = match cursor.take(1)? {
        [1] => 8,
        [0] => 16,
        _ => return Err(invalid("unsupported MPHBIN solution vector encoding")),
    };
    cursor.expect(count)?;
    Ok((cursor.words(count, width)?, width))
}

fn finite(word: &[u8]) -> Result<f64> {
    let value = f64::from_le_bytes(word.try_into().unwrap());
    if !value.is_finite() {
        return Err(invalid("non-finite value in COMSOL solution vector"));
    }
    Ok(value)
}
