use std::path::PathBuf;

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use simparse_core::{
    InspectOptions, ScanOptions, SimFormat, inspect_path, scan_paths, summarize_result,
};

#[pyfunction]
#[pyo3(signature = (path, format = "auto", include_paths = false, summary = false))]
fn inspect(
    py: Python<'_>,
    path: &str,
    format: &str,
    include_paths: bool,
    summary: bool,
) -> PyResult<Py<PyAny>> {
    let options = InspectOptions {
        format: parse_format(format)?,
        include_paths,
        max_text_bytes: InspectOptions::default().max_text_bytes,
    };
    let result = inspect_path(path, options).map_err(to_py_err)?;
    if summary {
        json_to_py(py, &summarize_result(&result))
    } else {
        json_to_py(py, &result)
    }
}

#[pyfunction]
#[pyo3(signature = (paths, recursive = true, include_paths = false, summary = false))]
fn scan(
    py: Python<'_>,
    paths: Vec<String>,
    recursive: bool,
    include_paths: bool,
    summary: bool,
) -> PyResult<Py<PyAny>> {
    let options = ScanOptions {
        recursive,
        include_paths,
        inspect: InspectOptions {
            include_paths,
            ..InspectOptions::default()
        },
        ..ScanOptions::default()
    };
    let paths: Vec<_> = paths.into_iter().map(PathBuf::from).collect();
    let result = scan_paths(&paths, options).map_err(to_py_err)?;
    if summary {
        let compact: Vec<_> = result.iter().map(summarize_result).collect();
        json_to_py(py, &compact)
    } else {
        json_to_py(py, &result)
    }
}

#[pyfunction]
fn comsol_settings(py: Python<'_>, path: PathBuf) -> PyResult<Py<PyAny>> {
    json_to_py(
        py,
        &simparse_core::comsol::settings(&path).map_err(to_py_err)?,
    )
}
#[pyfunction]
fn comsol_diff(py: Python<'_>, before: PathBuf, after: PathBuf) -> PyResult<Py<PyAny>> {
    json_to_py(
        py,
        &simparse_core::comsol::compare_settings(&before, &after).map_err(to_py_err)?,
    )
}
#[pyfunction]
#[pyo3(signature=(path, output, sequence=None))]
fn comsol_vtu(path: PathBuf, output: PathBuf, sequence: Option<&str>) -> PyResult<()> {
    simparse_core::comsol::export_vtu(&path, &output, sequence).map_err(to_py_err)
}
#[pyfunction]
fn comsol_mesh_summary(py: Python<'_>, path: PathBuf) -> PyResult<Py<PyAny>> {
    json_to_py(
        py,
        &simparse_core::comsol::mesh_summary(&path).map_err(to_py_err)?,
    )
}
#[pyfunction]
fn comsol_solutions(py: Python<'_>, path: PathBuf) -> PyResult<Py<PyAny>> {
    json_to_py(
        py,
        &simparse_core::comsol::solutions(&path).map_err(to_py_err)?,
    )
}

#[pyfunction]
#[pyo3(signature=(path, sequence=None, solnum=None))]
fn comsol_solution(
    py: Python<'_>,
    path: PathBuf,
    sequence: Option<&str>,
    solnum: Option<usize>,
) -> PyResult<Py<PyAny>> {
    json_to_py(
        py,
        &simparse_core::comsol::solution_vector(&path, sequence, solnum).map_err(to_py_err)?,
    )
}

#[pymodule]
fn _simparse(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(comsol_settings, m)?)?;
    m.add_function(wrap_pyfunction!(comsol_diff, m)?)?;
    m.add_function(wrap_pyfunction!(comsol_vtu, m)?)?;
    m.add_function(wrap_pyfunction!(comsol_mesh_summary, m)?)?;
    m.add_function(wrap_pyfunction!(comsol_solutions, m)?)?;
    m.add_function(wrap_pyfunction!(comsol_solution, m)?)?;
    m.add_function(wrap_pyfunction!(inspect, m)?)?;
    m.add_function(wrap_pyfunction!(scan, m)?)?;
    Ok(())
}

fn parse_format(value: &str) -> PyResult<Option<SimFormat>> {
    if value.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    value
        .parse::<SimFormat>()
        .map(Some)
        .map_err(PyRuntimeError::new_err)
}

fn json_to_py<T: serde::Serialize>(py: Python<'_>, value: &T) -> PyResult<Py<PyAny>> {
    let text = serde_json::to_string(value).map_err(to_py_err)?;
    let json = py.import("json")?;
    let obj = json.call_method1("loads", (text,))?;
    Ok(obj.unbind())
}

fn to_py_err<E: std::fmt::Display>(err: E) -> PyErr {
    PyRuntimeError::new_err(err.to_string())
}
