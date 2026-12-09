use super::{archive, binary::Cursor, definition, document, invalid, read_member};
use crate::Result;
use roxmltree::Node;
use std::{
    collections::BTreeSet,
    io::{BufWriter, Write},
    path::Path,
};

fn cell_layout(name: &str) -> Result<(u8, &'static [usize])> {
    Ok(match name {
        "vtx" => (1, &[0]),
        "edg" => (3, &[0, 1]),
        "tri" => (5, &[0, 1, 2]),
        "quad" => (9, &[0, 1, 3, 2]),
        "tet" => (10, &[0, 1, 2, 3]),
        "hex" => (12, &[0, 1, 3, 2, 4, 5, 7, 6]),
        "prism" => (13, &[0, 2, 1, 3, 5, 4]),
        _ => return Err(invalid(format!("unsupported COMSOL cell type {name}"))),
    })
}

struct Cells<'a> {
    vtk: u8,
    corners: Vec<&'a [u8]>,
    entities: &'a [u8],
    count: usize,
}

struct Mesh<'a> {
    axes: Vec<&'a [u8]>,
    points: usize,
    cells: Vec<Cells<'a>>,
}

fn word(row: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(row[index * 4..index * 4 + 4].try_into().unwrap())
}

fn decode<'a>(data: &'a [u8], dimension: usize, entities: &[usize]) -> Result<Mesh<'a>> {
    let mut c = Cursor(data);
    c.object("Mesh")?;
    let version = c.u32()?;
    if version != 9 {
        return Err(invalid(format!(
            "unsupported native Mesh version {version}"
        )));
    }
    c.expect(dimension)?;
    if !(2..=3).contains(&dimension) || entities.len() != dimension + 1 {
        return Err(invalid("unsupported mesh dimension or entity inventory"));
    }
    c.expect(entities.len())?;
    for &count in entities {
        c.expect(count)?;
    }
    if c.take(1)? != [0] {
        return Err(invalid("unsupported void layout"));
    }
    let boundaries = c.u32()?;
    c.words(boundaries, 8)?;
    c.expect(0)?;
    c.expect(0)?;
    let flags = c.take(2)?;
    if flags.iter().any(|&v| v > 1) {
        return Err(invalid("unsupported mesh geometry flags"));
    }
    if dimension == 3 {
        c.expect(1)?;
    }
    let points = c.u32()?;
    if points == 0 {
        return Err(invalid("empty mesh"));
    }
    c.expect(dimension)?;
    let mut axes = Vec::new();
    for _ in 0..dimension {
        c.expect(points)?;
        let row = c.words(points, 8)?;
        if row
            .as_chunks::<8>()
            .0
            .iter()
            .any(|v| !f64::from_le_bytes(*v).is_finite())
        {
            return Err(invalid("non-finite mesh coordinate"));
        }
        axes.push(row);
    }
    let blocks = c.u32()?;
    if !(1..=8).contains(&blocks) {
        return Err(invalid("invalid cell block count"));
    }
    let mut cells = Vec::new();
    let mut seen = BTreeSet::new();
    for _ in 0..blocks {
        let kind = c.string()?;
        let (vtk, order) = cell_layout(&kind)?;
        if !seen.insert(vtk) {
            return Err(invalid("duplicate element type"));
        }
        let arity = order.len();
        c.expect(arity)?;
        let mut native = Vec::new();
        let mut count = 0;
        for i in 0..arity {
            let n = c.u32()?;
            if i == 0 {
                count = n;
            } else if n != count {
                return Err(invalid("inconsistent cell array shape"));
            }
            let row = c.words(n, 4)?;
            if (0..n).any(|i| word(row, i) as usize >= points) {
                return Err(invalid("cell point index out of range"));
            }
            native.push(row);
        }
        c.expect(arity)?;
        let params = c.u32()?;
        if params != 0 {
            if params != count {
                return Err(invalid("unsupported partial element parameter block"));
            }
            match kind.as_str() {
                "edg" => {
                    c.expect(arity)?;
                    for _ in 0..arity {
                        c.expect(count)?;
                        c.words(count, 8)?;
                    }
                }
                "tri" | "quad" if dimension == 3 => {
                    c.words(count, arity * 20)?;
                }
                _ => return Err(invalid(format!("unsupported {kind} parameter block"))),
            }
        }
        c.expect(count)?;
        c.expect(count)?;
        cells.push(Cells {
            vtk,
            corners: order.iter().map(|&i| native[i]).collect(),
            entities: c.words(count, 4)?,
            count,
        });
    }
    Ok(Mesh {
        axes,
        points,
        cells,
    })
}

fn render(mesh: &Mesh<'_>, w: &mut impl Write) -> Result<()> {
    let nc: usize = mesh.cells.iter().map(|c| c.count).sum();
    writeln!(
        w,
        r#"<?xml version="1.0"?><VTKFile type="UnstructuredGrid" version="0.1" byte_order="LittleEndian"><UnstructuredGrid><Piece NumberOfPoints="{}" NumberOfCells="{}">"#,
        mesh.points, nc
    )?;
    writeln!(
        w,
        r#"<Points><DataArray type="Float64" NumberOfComponents="3" format="ascii">"#
    )?;
    for i in 0..mesh.points {
        let mut xyz = [0.; 3];
        for (d, row) in mesh.axes.iter().enumerate() {
            xyz[d] = f64::from_le_bytes(row[i * 8..i * 8 + 8].try_into().unwrap());
        }
        writeln!(w, "{} {} {}", xyz[0], xyz[1], xyz[2])?;
    }
    writeln!(
        w,
        r#"</DataArray></Points><Cells><DataArray type="Int64" Name="connectivity" format="ascii">"#
    )?;
    for block in &mesh.cells {
        for i in 0..block.count {
            for row in &block.corners {
                write!(w, "{} ", word(row, i))?;
            }
            writeln!(w)?;
        }
    }
    writeln!(
        w,
        r#"</DataArray><DataArray type="Int64" Name="offsets" format="ascii">"#
    )?;
    let mut offset = 0u64;
    for block in &mesh.cells {
        for _ in 0..block.count {
            offset += block.corners.len() as u64;
            writeln!(w, "{offset}")?;
        }
    }
    writeln!(
        w,
        r#"</DataArray><DataArray type="UInt8" Name="types" format="ascii">"#
    )?;
    for block in &mesh.cells {
        for _ in 0..block.count {
            writeln!(w, "{}", block.vtk)?;
        }
    }
    writeln!(
        w,
        r#"</DataArray></Cells><CellData><DataArray type="Int32" Name="comsol_entity" format="ascii">"#
    )?;
    for block in &mesh.cells {
        for i in 0..block.count {
            writeln!(w, "{}", word(block.entities, i) as i32)?;
        }
    }
    writeln!(
        w,
        "</DataArray></CellData></Piece></UnstructuredGrid></VTKFile>"
    )?;
    Ok(())
}

fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.has_tag_name(name))?
        .text()
        .map(str::trim)
}

pub fn export_vtu(input: &Path, output: &Path, sequence: Option<&str>) -> Result<()> {
    let mut zip = archive(input)?;
    let xml = definition(&mut zip)?;
    let doc = document(&xml)?;
    let mut bindings = Vec::new();
    for seq in doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("MeshList"))
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("MeshSequence"))
    {
        if sequence.is_some() && seq.attribute("tag") != sequence {
            continue;
        }
        for native in seq.children().filter(|n| n.has_tag_name("MeshNative")) {
            if child_text(native, "existing") != Some("true") {
                continue;
            }
            let counts = child_text(native, "numEntitiesMesh")
                .ok_or_else(|| invalid("missing entity inventory"))?
                .split(',')
                .map(|s| {
                    s.trim()
                        .parse::<usize>()
                        .map_err(|_| invalid("invalid entity count"))
                })
                .collect::<Result<Vec<_>>>()?;
            if counts.iter().all(|&v| v == 0) {
                continue;
            }
            let resource = native
                .children()
                .find(|n| n.has_tag_name("mesh") && n.attribute("class") == Some("MESH"))
                .and_then(|n| n.attribute("resource"))
                .ok_or_else(|| invalid("missing MeshNative binding"))?;
            let dim = child_text(native, "spaceDim")
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| invalid("missing spaceDim"))?;
            bindings.push((seq.attribute("tag"), resource, dim, counts));
        }
    }
    let [(_, resource, dim, counts)] = bindings.as_slice() else {
        return Err(invalid(format!(
            "expected one populated mesh, found {:?}; select a sequence if ambiguous",
            bindings.iter().map(|b| b.0).collect::<Vec<_>>()
        )));
    };
    let bytes = read_member(&mut zip, resource, 1 << 30)?;
    let mesh = decode(&bytes, *dim, counts)?;
    if output.exists() && output.canonicalize()? == input.canonicalize()? {
        return Err(invalid("output is the input MPH"));
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::new(tmp.as_file_mut());
        render(&mesh, &mut writer)?;
        writer.flush()?;
    }
    tmp.persist(output).map_err(|e| e.error)?;
    Ok(())
}
