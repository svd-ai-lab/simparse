use std::{collections::BTreeMap, path::PathBuf};

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use simparse_core::{
    InspectOptions, ScanOptions, SimFormat, inspect_path, scan_paths, summarize_result,
};

#[derive(Debug, Parser)]
#[command(name = "simparse")]
#[command(about = "Inspect simulation project and case files.")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[command(about = "Inspect scoped COMSOL settings saved in dmodel.xml")]
    ComsolSettings { path: PathBuf },
    #[command(about = "Compare model settings by stable paths")]
    ComsolDiff { before: PathBuf, after: PathBuf },
    #[command(about = "Export corner cells and native geometric entity labels as VTU")]
    ComsolVtu {
        path: PathBuf,
        output: PathBuf,
        #[arg(long)]
        sequence: Option<String>,
    },
    #[command(
        about = "Summarise COMSOL mesh sequences: steps and scope, element types, entity counts"
    )]
    ComsolMeshSummary { path: PathBuf },
    #[command(about = "List saved COMSOL solutions and their study and mesh bindings")]
    ComsolSolutions { path: PathBuf },
    #[command(about = "Find a COMSOL state using its recorded study, step and parameter values")]
    ComsolSavedState {
        path: PathBuf,
        #[arg(long)]
        study: Option<String>,
        #[arg(long)]
        step: Option<String>,
        #[arg(long)]
        sequence: Option<String>,
        #[arg(long, value_parser = parse_parameter)]
        parameter: Vec<(String, f64)>,
        #[arg(long, value_parser = parse_parameter)]
        outer: Vec<(String, f64)>,
        #[arg(long, value_parser = parse_finite)]
        time: Option<f64>,
        #[arg(long, value_parser = clap::value_parser!(usize))]
        solnum: Option<usize>,
    },
    #[command(about = "Read one saved COMSOL solution vector")]
    ComsolSolution {
        path: PathBuf,
        #[arg(long)]
        sequence: Option<String>,
        #[arg(long)]
        solnum: Option<usize>,
    },
    Inspect {
        path: PathBuf,
        #[arg(long, default_value = "auto")]
        format: String,
        #[arg(long)]
        json: bool,
        #[arg(long, requires = "json")]
        summary: bool,
        #[arg(long)]
        include_paths: bool,
        #[arg(long, default_value_t = 2 * 1024 * 1024)]
        max_text_bytes: usize,
    },
    Scan {
        path: PathBuf,
        #[arg(long)]
        jsonl: bool,
        #[arg(
            long,
            default_value = "*.step,*.stp,*.mph,*.inp,*.inc,*.cas.h5,*.msh.h5,*.aedt,*.aedtz,*.mechdb,*.mechdat,*.tzr,*.floxml,*.xml,*.pack,*.slx,*.mdl,*.mat"
        )]
        include: String,
        #[arg(long)]
        include_paths: bool,
        #[arg(long, default_value_t = true)]
        recursive: bool,
        #[arg(long, default_value_t = 2 * 1024 * 1024)]
        max_text_bytes: usize,
    },
}

fn parse_finite(value: &str) -> std::result::Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "Expected a finite number".to_owned())
}

fn parse_parameter(value: &str) -> std::result::Result<(String, f64), String> {
    let (name, number) = value
        .split_once('=')
        .filter(|(name, _)| !name.is_empty())
        .ok_or_else(|| "Expected NAME=VALUE".to_owned())?;
    Ok((name.to_owned(), parse_finite(number)?))
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::ComsolSettings { path } => println!(
            "{}",
            serde_json::to_string_pretty(&simparse_core::comsol::settings(&path)?)?
        ),
        Command::ComsolDiff { before, after } => println!(
            "{}",
            serde_json::to_string_pretty(&simparse_core::comsol::compare_settings(
                &before, &after
            )?)?
        ),
        Command::ComsolVtu {
            path,
            output,
            sequence,
        } => simparse_core::comsol::export_vtu(&path, &output, sequence.as_deref())?,
        Command::ComsolMeshSummary { path } => println!(
            "{}",
            serde_json::to_string_pretty(&simparse_core::comsol::mesh_summary(&path)?)?
        ),
        Command::ComsolSolutions { path } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&simparse_core::comsol::solutions(&path)?)?
            );
        }
        Command::ComsolSavedState {
            path,
            study,
            step,
            sequence,
            parameter,
            outer,
            time,
            solnum,
        } => {
            use simparse_core::comsol::{SavedQuery, select_saved_states};
            let parameter_count = parameter.len();
            let outer_count = outer.len();
            let parameters: BTreeMap<_, _> = parameter.into_iter().collect();
            let outer_parameters: BTreeMap<_, _> = outer.into_iter().collect();
            if parameters.len() != parameter_count
                || outer_parameters.len() != outer_count
                || solnum == Some(0)
            {
                bail!("Duplicate parameter name or invalid one-based solution number");
            }
            let inventory = simparse_core::comsol::solutions(&path)?;
            let report = select_saved_states(
                &inventory,
                &SavedQuery {
                    study: study.as_deref(),
                    step: step.as_deref(),
                    sequence: sequence.as_deref(),
                    parameters,
                    outer_parameters,
                    time_s: time,
                    solnum,
                },
            );
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::ComsolSolution {
            path,
            sequence,
            solnum,
        } => {
            let vector =
                simparse_core::comsol::solution_vector(&path, sequence.as_deref(), solnum)?;
            let mut output = std::io::BufWriter::new(std::io::stdout().lock());
            serde_json::to_writer(&mut output, &vector)?;
            use std::io::Write;
            writeln!(output)?;
            output.flush()?;
        }
        Command::Inspect {
            path,
            format,
            json,
            summary,
            include_paths,
            max_text_bytes,
        } => {
            let options = InspectOptions {
                format: parse_format(&format)?,
                include_paths,
                max_text_bytes,
            };
            let result = inspect_path(&path, options)
                .with_context(|| format!("failed to inspect {}", path.display()))?;
            if summary {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summarize_result(&result))?
                );
            } else if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}: {}", result.file_name, result.format);
                println!("{}", serde_json::to_string_pretty(&result.summary)?);
            }
        }
        Command::Scan {
            path,
            jsonl,
            include,
            include_paths,
            recursive,
            max_text_bytes,
        } => {
            let options = ScanOptions {
                recursive,
                include_paths,
                includes: include
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect(),
                inspect: InspectOptions {
                    format: None,
                    include_paths,
                    max_text_bytes,
                },
            };
            let results = scan_paths(&[path], options)?;
            if jsonl {
                for result in results {
                    println!("{}", serde_json::to_string(&result)?);
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&results)?);
            }
        }
    }
    Ok(())
}

fn parse_format(value: &str) -> anyhow::Result<Option<SimFormat>> {
    if value.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    match value.parse::<SimFormat>() {
        Ok(format) => Ok(Some(format)),
        Err(err) => bail!(err),
    }
}
