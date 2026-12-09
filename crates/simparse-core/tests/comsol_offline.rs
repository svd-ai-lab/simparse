use simparse_core::comsol::{
    SavedQuery, compare_settings, export_vtu, mesh_summary, select_saved_states, settings,
    solution_vector, solutions,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::Path,
};
use tempfile::tempdir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn mph(path: &Path, xml: &str, resource: Option<(&str, &[u8])>) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    zip.start_file("dmodel.xml", options).unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    if let Some((name, data)) = resource {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn scoped_diff_tracks_selections_properties_and_order() {
    let dir = tempdir().unwrap();
    let a = dir.path().join("a.mph");
    let b = dir.path().join("b.mph");
    let xml = r#"<Model><PhysicsList><Physics tag="solid" created="1"><PhysicsFeature tag="fix1"><selection><named>/selection/box1</named></selection></PhysicsFeature><PhysicsFeature tag="load1"><param param="force" value="2[N]"/></PhysicsFeature></Physics></PhysicsList><StudyList><Study tag="std1"><StudyFeature tag="stat"/><StudyFeature tag="time"/></Study></StudyList><Results>old</Results></Model>"#;
    mph(&a, xml, None);
    mph(
        &b,
        &xml.replace("created=\"1\"", "created=\"2\"")
            .replace("old", "new"),
        None,
    );
    assert!(compare_settings(&a, &b).unwrap().is_empty());
    mph(
        &b,
        &xml.replace(
            "<named>/selection/box1</named>",
            r#"<explicit dim="2" entities="-106,-1,1,3,4"/>"#,
        )
        .replace("2[N]", "4[N]")
        .replace(
            r#"<StudyFeature tag="stat"/><StudyFeature tag="time"/>"#,
            r#"<StudyFeature tag="time"/><StudyFeature tag="stat"/>"#,
        ),
        None,
    );
    let diff = serde_json::to_value(compare_settings(&a, &b).unwrap()).unwrap();
    let rows = diff.as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let change = |suffix: &str| {
        rows.iter()
            .find(|r| r["path"].as_str().unwrap().ends_with(suffix))
            .unwrap()
    };
    assert_eq!(
        change("/selection/explicit")["after"]["selection"]["ids"],
        serde_json::json!([1, 3, 4])
    );
    assert_eq!(
        change("/selection/named")["before"]["selection"]["kind"],
        "named_reference"
    );
    assert_eq!(
        change("/param=param=force")["after"]["attributes"]["value"],
        "4[N]"
    );
    assert_ne!(
        change("/Study=tag=std1")["before"],
        change("/Study=tag=std1")["after"]
    );
    mph(
        &b,
        &xml.replace(
            "<named>/selection/box1</named>",
            r#"<explicit entities="-24,1,4,11"/>"#,
        ),
        None,
    );
    assert!(
        serde_json::to_string(&settings(&b).unwrap())
            .unwrap()
            .contains("saved_expression")
    );
}

fn words(out: &mut Vec<u8>, values: &[u32]) {
    for &n in values {
        out.extend_from_slice(&n.to_le_bytes());
    }
}
fn string(out: &mut Vec<u8>, value: &str) {
    words(out, &[value.len() as u32]);
    for c in value.chars() {
        words(out, &[c as u32]);
    }
}

fn quad(version: u32, last_node: u32) -> Vec<u8> {
    let mut b = vec![];
    words(&mut b, &[0, 1, 1]);
    string(&mut b, "g");
    words(&mut b, &[1]);
    string(&mut b, "obj");
    words(&mut b, &[0, 0, 1]);
    string(&mut b, "Mesh");
    words(&mut b, &[version, 2, 3, 4, 4, 1]);
    b.push(0);
    words(&mut b, &[4, 0, 1, 0, 1, 0, 1, 0, 1, 0, 0]);
    b.extend([0, 0]);
    words(&mut b, &[4, 2]);
    for row in [[0f64, 1., 0., 1.], [0., 0., 1., 1.]] {
        words(&mut b, &[4]);
        for x in row {
            b.extend(x.to_le_bytes());
        }
    }
    words(&mut b, &[1]);
    string(&mut b, "quad");
    words(&mut b, &[4, 1, 0, 1, 1, 1, 2, 1, last_node, 4, 0, 1, 1, 1]);
    b
}

const SEQ: &str = r#"<MeshSequence tag="mesh1"><MeshNative><existing>true</existing><spaceDim>2</spaceDim><numEntitiesMesh>4,4,1</numEntitiesMesh><mesh class="MESH" resource="mesh1.mphbin"/></MeshNative></MeshSequence>"#;
fn model(seq: &str) -> String {
    format!("<Model><MeshList>{seq}</MeshList></Model>")
}

#[test]
fn exports_valid_cells_selects_sequence_and_fails_atomically() {
    let dir = tempdir().unwrap();
    let a = dir.path().join("input.mph");
    let out = dir.path().join("mesh.vtu");
    let xml = model(&format!(
        "{SEQ}{}",
        SEQ.replace("tag=\"mesh1\"", "tag=\"mesh2\"")
    ));
    mph(&a, &xml, Some(("mesh1.mphbin", &quad(9, 3))));
    assert!(export_vtu(&a, &out, None).is_err());
    export_vtu(&a, &out, Some("mesh1")).unwrap();
    let text = fs::read_to_string(&out).unwrap();
    let doc = roxmltree::Document::parse(&text).unwrap();
    let array = |name| {
        doc.descendants()
            .find(|n| n.attribute("Name") == Some(name))
            .unwrap()
            .text()
            .unwrap()
            .trim()
    };
    assert_eq!(array("connectivity"), "0 1 3 2");
    assert_eq!(array("types"), "9");
    assert_eq!(array("comsol_entity"), "1");
    for bad in [quad(7, 3), quad(9, 4), quad(9, 3)[..100].to_vec()] {
        mph(&a, &model(SEQ), Some(("mesh1.mphbin", &bad)));
        assert!(export_vtu(&a, &out, None).is_err());
        assert_eq!(text, fs::read_to_string(&out).unwrap());
    }
    mph(&a, &model(""), None);
    assert!(export_vtu(&a, &out, None).is_err());
}

fn mp_object(class: &str) -> Vec<u8> {
    let mut data = Vec::new();
    words(&mut data, &[0, 1, 1]);
    string(&mut data, "R0");
    words(&mut data, &[1]);
    string(&mut data, "obj");
    words(&mut data, &[0, 0, 1]);
    string(&mut data, class);
    data
}

fn vector(data: &mut Vec<u8>, encoding: u8, count: u32, values: &[f64]) {
    data.push(encoding);
    words(data, &[count]);
    for value in values {
        data.extend(value.to_le_bytes());
    }
}

fn solution_model(kind: &str, count: u32, multiple: bool) -> String {
    let second = if multiple {
        r#"<SolverSequence tag="alias"><solutionnative>/soldata/local</solutionnative></SolverSequence>"#
    } else {
        ""
    };
    format!(
        r#"<Model><StudyList><Study tag="std1" name="Fixed Board"/></StudyList>
        <SolverSequenceList><SolverSequence tag="sol3"><solutionnative>/soldata/local</solutionnative>
        <savePoint>/soldata/point</savePoint><study>/study/std1</study></SolverSequence>{second}</SolverSequenceList>
        <SolutionData><SavePoint tag="point"><XMeshNative><xmesh class="XMESH" resource="xmesh9.mphbin"/></XMeshNative></SavePoint>
        <SolutionNative tag="local"><analysisType>{kind}</analysisType><solnumDescriptions>{count},'saved'</solnumDescriptions>
        <unit>1,'s'</unit><tListReal>0.0,0.25</tListReal><totalSize>2</totalSize>
        <solution class="SOLUTION" resource="solution9.mphbin"/><solutionStatic class="SOLUTIONSTATIC" resource="solutionstatic9.mphbin"/>
        <solutionBlock class="SOLUTIONBLOCK" resource="solutionblock9.mphbin"/></SolutionNative></SolutionData></Model>"#
    )
}

#[test]
fn reads_interleaved_stationary_solution_using_sequence_links() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("solution.mph");
    let xml = solution_model("STATIONARY", 1, true);
    let mut data = mp_object("SolutionStatic");
    data.push(0);
    words(&mut data, &[31, 9, 1, 1]);
    data.extend([0; 32]);
    words(&mut data, &[2, 0, 1]);
    data.extend([0; 16]);
    vector(&mut data, 0, 2, &[4., -1., 7., 8.]);
    mph(&path, &xml, Some(("solutionstatic9.mphbin", &data)));
    let entries = solutions(&path).unwrap();
    assert_eq!(entries[0].study_name.as_deref(), Some("Fixed Board"));
    assert_eq!(entries[0].xmesh_resources, ["xmesh9.mphbin"]);
    assert!(solution_vector(&path, None, None).is_err());
    let result = solution_vector(&path, Some("sol3"), None).unwrap();
    assert_eq!(result.real, [4., 7.]);
    assert_eq!(result.imaginary.unwrap(), [-1., 8.]);
    assert_eq!(result.time_s, None);
    let compact = xml.replace("<totalSize>2</totalSize>", "<totalSize>0</totalSize>");
    for empty in ["<Model/>", &compact] {
        mph(&path, empty, None);
        assert!(solutions(&path).unwrap().is_empty());
    }
    assert!(solution_vector(&path, None, None).is_err());
}

#[test]
fn reads_time_frame_and_rejects_truncated_series() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("time.mph");
    let xml = solution_model("TIME", 2, false);
    let mut data = mp_object("SolutionBlock");
    words(&mut data, &[31]);
    data.push(0);
    words(&mut data, &[9, 1, 3, 2]);
    data.extend([1, 0, 0, 0, 0].repeat(2));
    words(&mut data, &[2]);
    vector(&mut data, 1, 2, &[1., 2.]);
    vector(&mut data, 1, 2, &[3., 4.]);
    mph(&path, &xml, Some(("solutionblock9.mphbin", &data)));
    assert!(solution_vector(&path, None, None).is_err());
    assert!(solution_vector(&path, None, Some(0)).is_err());
    assert!(solution_vector(&path, None, Some(3)).is_err());
    let result = solution_vector(&path, None, Some(2)).unwrap();
    assert_eq!(result.real, [3., 4.]);
    assert_eq!(result.time_s, Some(0.25));
    assert!(result.imaginary.is_none());
    data.pop();
    mph(&path, &xml, Some(("solutionblock9.mphbin", &data)));
    assert!(solution_vector(&path, None, Some(1)).is_err());
}

#[test]
fn matches_frozen_sweep_states_and_reports_missing_mesh_evidence() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("parameter.mph");
    let xml = r#"<Model><StudyList><Study tag="std1" name="Virtual Crack Extension Study">
    <StudyFeature tag="stat" name="Stationary"/></Study></StudyList>
    <SolverSequenceList>
      <SolverSequence tag="sol1"><study>/study/std1</study><savePoint>/soldata/m0</savePoint>
        <solutionnative>/soldata/left</solutionnative><paramNames>1,'Xa'</paramNames><paramVals>0.5</paramVals>
        <SolutionInfo><pNames>1,'aux'</pNames><pLists>0,1</pLists><pNamesOuter>0</pNamesOuter></SolutionInfo>
      </SolverSequence>
      <SolverSequence tag="sol2"><study>/study/std1</study><savePoint>/soldata/m1</savePoint>
        <solutionnative>/soldata/right</solutionnative><paramNames>1,'Xa'</paramNames><paramVals>0.7</paramVals>
        <SolutionInfo><pNames>1,'aux'</pNames><pLists>0,1</pLists><pNamesOuter>0</pNamesOuter></SolutionInfo>
      </SolverSequence>
    </SolverSequenceList><SolutionData>
      <SavePoint tag="m0"><study>std1/stat</study><XMeshNative><xmesh class="XMESH" resource="xmesh1.mphbin"/>
        <geomsSolvedFor>1,'geom1'</geomsSolvedFor></XMeshNative></SavePoint>
      <SavePoint tag="m1"><study>std1/stat</study><XMeshNative><xmesh class="XMESH" resource="xmesh2.mphbin"/>
        <geomsSolvedFor>1,'geom1'</geomsSolvedFor></XMeshNative></SavePoint>
      <SolutionNative tag="left"><analysisType>PARAMETRIC</analysisType><solnumDescriptions>2,'0','1'</solnumDescriptions>
        <totalSize>20</totalSize><solution class="SOLUTION" resource="solution1.mphbin"/></SolutionNative>
      <SolutionNative tag="right"><analysisType>PARAMETRIC</analysisType><solnumDescriptions>2,'0','1'</solnumDescriptions>
        <totalSize>30</totalSize><solution class="SOLUTION" resource="solution2.mphbin"/></SolutionNative>
    </SolutionData></Model>"#;
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    for (name, bytes) in [
        ("dmodel.xml", xml),
        ("solution1.mphbin", "solver state"),
        ("solution2.mphbin", "solver state"),
        ("xmesh1.mphbin", "extended mesh"),
        ("mesh1.mphbin", "orphan mesh"),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let inventory = solutions(&path).unwrap();
    let mut query = SavedQuery {
        study: Some("Virtual Crack Extension Study"),
        step: Some("Stationary"),
        parameters: BTreeMap::from([("aux".to_owned(), 1.0)]),
        ..SavedQuery::default()
    };
    assert_eq!(select_saved_states(&inventory, &query).status, "ambiguous");
    query.outer_parameters = BTreeMap::from([("Xa".to_owned(), 0.5)]);
    let selected = select_saved_states(&inventory, &query);
    assert_eq!(selected.status, "selected");
    assert_eq!(selected.matches[0].state.solnum, 2);
    assert_eq!(selected.matches[0].solution.meshes[0].geometries, ["geom1"]);
    query.outer_parameters.insert("Xa".to_owned(), 0.7);
    assert_eq!(
        select_saved_states(&inventory, &query).status,
        "missing_mesh_witness"
    );
    query.outer_parameters.insert("Xa".to_owned(), 0.9);
    assert_eq!(
        select_saved_states(&inventory, &query).status,
        "missing_state"
    );
}

#[test]
fn mesh_summary_reports_steps_scopes_elements_and_orders() {
    let dir = tempdir().unwrap();
    let a = dir.path().join("hybrid.mph");
    let xml = r#"<Model><GeomList><GeomSequence tag="geom1"><GeomFeature op="Block" tag="blk1"/><GeomFeature op="PartitionDomains" tag="pard1"/><GeomFeature op="IgnoreEdges" tag="ige1"/></GeomSequence></GeomList>
<PhysicsList><Physics tag="ht"><PhysicsProp tag="ShapeProperty"><param param="order_temperature" value="1|1,'2'"/><param param="order_temperatureExpr" value="1|1,'2'"/></PhysicsProp></Physics></PhysicsList>
<MeshList><MeshSequence tag="mesh1" name="Mesh 1"><geom T="50">/geom/geom1</geom><built T="3">true</built><autogenerated T="3">false</autogenerated>
<buildOutput T="2">3|4,'Triangles','10','0.5','0.8'|4,'Tetrahedra','300','0.2','0.6'|4,'Prisms','100','0.1','0.5'</buildOutput>
<MeshFeatureList tag="feature">
<MeshFeature op="MeshSizeDefault" tag="size"><propertyValue T="30" value="4" name="p:hauto"></propertyValue></MeshFeature>
<MeshFeature op="BndLayer" tag="bl1"><selection T="32" selection="MeshSelection" selType="GEOM"><explicit geom="/geom/geom1"/></selection>
<MeshFeatureList tag="feature"><MeshFeature op="BndLayerProp" tag="blp"><selection T="32" selection="MeshSelection" selType="GEOMDIM"><explicit dim="2" entities="-6,-1,2"/></selection></MeshFeature></MeshFeatureList></MeshFeature>
<MeshFeature op="FreeTet" tag="ftet1"><entityFlags T="51">DISABLED</entityFlags><selection T="32" selection="MeshSelection" selType="MESHREMAINING"><remaining>{}</remaining></selection>
<MeshFeatureList tag="feature"><MeshFeature op="Size" tag="size1"/></MeshFeatureList></MeshFeature>
</MeshFeatureList>
<MeshNative><existing>true</existing><spaceDim>3</spaceDim><numEntitiesMesh>8,12,6,1</numEntitiesMesh></MeshNative>
</MeshSequence></MeshList></Model>"#;
    mph(&a, xml, None);
    let summary = serde_json::to_value(mesh_summary(&a).unwrap()).unwrap();
    let seq = &summary["sequences"][0];
    assert_eq!(seq["space_dim"], 3);
    assert_eq!(seq["geometry"], "/geom/geom1");
    assert_eq!(seq["size_preset"], 4);
    assert_eq!(seq["physics_controlled"], false);
    assert_eq!(
        seq["elements"],
        serde_json::json!({"tri": 10, "tet": 300, "prism": 100})
    );
    assert_eq!(seq["structured_share"], 0.25);
    assert_eq!(seq["geometry_entities"], serde_json::json!([8, 12, 6, 1]));
    assert_eq!(
        seq["step_counts"],
        serde_json::json!({"MeshSizeDefault": 1, "BndLayer": 1, "BndLayerProp": 1, "FreeTet": 1, "Size": 1})
    );
    let steps = seq["steps"].as_array().unwrap();
    let scopes: Vec<_> = steps.iter().map(|s| s["scope"].as_str().unwrap()).collect();
    assert_eq!(
        scopes,
        ["unscoped", "global", "selection", "remaining", "unscoped"]
    );
    assert_eq!(steps[2]["parent"], "BndLayer");
    assert_eq!(steps[3]["active"], false);
    assert_eq!(summary["geometry_operations"]["PartitionDomains"], 1);
    assert_eq!(
        summary["shape_orders"],
        serde_json::json!({"ht/temperature": "2"})
    );
}
