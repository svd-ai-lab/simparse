# Format coverage

## COMSOL `.mph`

`simparse` treats `.mph` as a ZIP container. It reads `fileversion`,
`modelinfo.xml`, `dmodel.xml`, optional `smodel.json`, `usedlicenses.txt`, and
records binary `.mphbin` blocks by category and size during inspection.

The following operations read a model without starting COMSOL.

```sh
simparse comsol-settings model.mph
simparse comsol-diff before.mph after.mph
simparse comsol-vtu model.mph mesh.vtu --sequence mesh1
simparse comsol-mesh-summary model.mph
simparse comsol-solutions solved.mph
simparse comsol-solution solved.mph --sequence sol1 > solution.json
simparse comsol-solution transient.mph --sequence sol1 --solnum 4 > frame.json
```

Python exposes the same commands as functions with underscores in their names.
Settings are keyed by model-tree
path. The diff returns the before and after values for each changed path.
The settings include saved parameters, materials, physics features, named
selection definitions and references, studies and solver sequences. Explicit
selections include decoded model entity IDs when the saved list starts with one
of the two headers checked against the COMSOL API (`-<count>,-1` or
`<count + 1>`); so does a named selection's stored output (`outputSelection`),
which a `named_reference` such as `/selection/sel1` points to by tag. Saved value lists (`value` on parameter nodes and
`valueMatrix`) are also given as `values`, row by row. Expressions, implicit
selections and other encodings retain their saved representation.
Resolving defaults and evaluating expressions require additional
interpretation.

VTU export requires a populated native mesh. Supply a sequence tag when the
model contains several meshes. The reader supports the verified 2D and 3D
version-9 MPHBIN Mesh layouts with vertex, line, triangle, quadrilateral,
tetrahedron, hexahedron and prism corner connectivity. VTU cell data named
`comsol_entity` carries the raw geometric entity indices from the mesh.
Applying a model boundary condition requires mapping its selection to those
indices in the appropriate geometry and dimension. The export contains
linear cells and carries no CAD surfaces or solution fields.

The mesh summary lists every mesh sequence with its meshing steps in order
(operation, tag, enclosing step for nested attributes such as a Size under
FreeTet, active flag) and each step's scope: `global` for the whole geometry,
`selection` for chosen entities, `remaining` for entities not yet meshed, and
`unscoped` when no selection is saved. Per sequence it also reports the geometry sequence it meshes, step counts by
operation, the predefined size of the default size node, whether the sequence is
physics-controlled, element counts by type (`tet`, `prism`, `hex`, `pyr`, `tri`,
`quad`) from the saved build statistics, the structured share (prisms and
hexahedra over all volume elements in 3D, quadrilaterals over all area elements
in 2D) and the geometric entity counts of the saved mesh. Model-wide it counts
geometry operations by type (for example `PartitionDomains`, `IgnoreEdges`,
`CompositeFaces`, `MeshControlEdges`) and lists the shape-function orders the
physics declare, keyed `<physics>/<field>`. Element counts are present only when
the sequence was built before saving.

The solution inventory lists saved solver tags, study names, available frame
counts, and associated extended mesh resources. Compact models with empty
solution objects yield an empty inventory. `comsol_solution(path, sequence=None,
solnum=None)` returns one primary vector with a `real` array and an
`imaginary` array for complex values. Specify the sequence when the file holds
several solutions and the one-based `solnum` when the chosen sequence holds more
than one frame. Verified COMSOL 6.4 layouts cover single stationary solutions
(real and complex) and time-dependent solutions with a single block and a fixed
vector size. The output includes time in seconds when the saved metadata gives
that unit. Other layouts return a decoding error.

The vector follows COMSOL's native solver order. The extended mesh resource
contains the mapping needed to associate a vector entry with a variable and a
physical coordinate. Use that mapping and the relevant element interpolation
to construct spatial fields. Derived quantities such as von Mises stress also
require the constitutive evaluation used by the model.

Validation used COMSOL 6.4.0.293 native MPHTXT exports for coordinates,
connectivity and entity indices on three meshes (6,875, 33,812 and 311,483
cells, including lower-dimensional cells). Native NASTRAN exports provided
a separate check of corner ordering for top-dimensional elements. A MEMS
model with a changed parameter and fixed-support selection exercised the
settings diff. Six explicit boundary selections, including the empty set,
were compared with the native selection API.

For solution vectors, native `getU` and `getUImag` verified all entries
bit-for-bit for two MEMS studies, a rotor-bearing solution, a serpentine-heater
solution, and real, complex, and time-dependent PDE controls.

## Abaqus `.inp` / `.inc`

`simparse` reads keyword-driven input decks, include graphs, counts of node and
element rows, materials, sections, steps, boundary and load keywords, and
output requests.

## Fluent `.cas.h5` / `.msh.h5`

`simparse-hdf5` reads the HDF5 object tree, attributes, dataset shapes and
datatypes, plus lightweight hints for zones, boundaries, and settings when
names are discoverable. Result `.dat.h5` extraction is out of scope for v0.1.

## Ansys Electronics Desktop `.aedt` / `.aedtz`

`simparse` follows AEDT section boundaries in text projects and zip-packaged
`.aedtz` archives. It reports product/version hints, design types and solution
types, solved status, variables, setups, sweeps, ports, boundaries, materials,
mesh operations, and sidecar lock/result status. For Icepak designs it also
reports thermal-fluid solution options, ambient conditions, default materials,
thermal boundaries and powers, monitors, and mesh regions. Large embedded
payload lines are skipped while the full project structure is scanned. The
serialized format name remains `hfss-aedt` for compatibility, even when an AEDT
project contains Icepak or mixed design types.

## Ansys Mechanical `.mechdb` / `.mechdat`

`simparse-hdf5` reads the shallow Mechanical HDF5 container inventory and
selected metadata streams. It reports the Mechanical release, object and stream
counts, analyses, bodies, materials, contacts, loads and conditions, results,
geometry source basenames, and sidecar status. It does not reconstruct the
Mechanical object model or load result fields.

## Icepak Classic `.tzr`

`simparse` streams the compressed tar archive without extracting its contents.
It reports the common project name, entry and file counts, uncompressed byte
total, the presence of the conventional `job` and `model` payloads, and a
bounded entry inventory. It does not decode the proprietary Classic model,
mesh, or result payloads.

## Simcenter FloTHERM FloXML `.xml` / `.floxml`

`simparse` recognizes declarative project `<xml_case>` and SmartPart
`<sm_xml_case>` roots. It streams the XML and reports model/solve options, grid
hints, named attribute and geometry inventories, heat-source powers, and
solution-domain boundaries. Generic `.xml` files are detected by content and
unrelated XML is skipped during directory scans. FloSCRIPT action logs and
decoding proprietary PDML project payloads are outside this parser's scope.

## Simcenter FloTHERM project archive `.pack`

`simparse` reads the ZIP directory without extracting or decoding project
payloads. It reports the project directory/name, compressed and uncompressed
sizes, entry counts, whether `PDProject/group` is present, whether a
`DataSets/BaseSolution` tree is present, and a bounded entry inventory.

## Simulink `.slx` / `.mdl`

`simparse` reports model kind, release, block and library inventory, subsystems,
Stateflow usage, root ports and the active solver settings. Parameters are not
evaluated.

## MATLAB `.mat`

`simparse` lists variables in Level 4, v5–v7 and v7.3 MAT files: name, class,
dimensions and flags, plus header facts. Data are not loaded.
