use super::{archive, definition, document, invalid};
use crate::Result;
use roxmltree::Node;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub type ModelSettings = BTreeMap<String, Setting>;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Setting {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub feature_order: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<String>>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Selection {
    Explicit { ids: Vec<u32> },
    SavedExpression,
    NamedReference,
    Implicit,
}

fn selection(node: Node<'_, '_>) -> Option<Selection> {
    if !matches!(
        node.parent_element()?.tag_name().name(),
        "selection" | "outputSelection"
    ) {
        return None;
    }
    Some(match node.tag_name().name() {
        "named" => Selection::NamedReference,
        "explicit" => match node.attribute("entities") {
            None => Selection::Implicit,
            Some(raw) => explicit_ids(raw)
                .map(|ids| Selection::Explicit { ids })
                .unwrap_or(Selection::SavedExpression),
        },
        _ => Selection::SavedExpression,
    })
}

fn explicit_ids(raw: &str) -> Option<Vec<u32>> {
    let mut values = raw.split(',').map(str::trim);
    let head = values.next()?;
    let max_id = match head.strip_prefix('-') {
        Some(count) => {
            let count = count.parse::<u32>().ok()?;
            if values.next()? != "-1" {
                return None;
            }
            count
        }
        None => head.parse::<u32>().ok()?.checked_sub(1)?,
    };
    if max_id == 0 {
        return None;
    }
    let ids: Vec<u32> = values
        .map(str::parse)
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    if ids.iter().any(|&id| id == 0 || id > max_id) || ids.windows(2).any(|w| w[0] >= w[1]) {
        return None;
    }
    Some(ids)
}

pub(crate) fn value_list(raw: &str) -> Option<Vec<String>> {
    let (rows, mut rest) = raw.split_once('|')?;
    let rows: usize = rows.parse().ok()?;
    let mut out = Vec::new();
    for row in 0..rows {
        if row > 0 {
            rest = rest.strip_prefix('|')?;
        }
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let n: usize = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        for _ in 0..n {
            rest = rest.strip_prefix(",'")?;
            let mut value = String::new();
            loop {
                let end = rest.find('\'')?;
                value.push_str(&rest[..end]);
                rest = &rest[end + 1..];
                match rest.strip_prefix('\'') {
                    Some(more) => {
                        value.push('\'');
                        rest = more;
                    }
                    None => break,
                }
            }
            out.push(value);
        }
    }
    rest.is_empty().then_some(out)
}

fn values(node: Node<'_, '_>) -> Option<Vec<String>> {
    match (node.attribute("valueMatrix"), node.attribute("value")) {
        (Some(raw), _) => value_list(raw),
        (None, Some(raw)) if node.has_tag_name("param") => value_list(raw),
        _ => None,
    }
}

#[derive(Debug, Serialize)]
pub struct SettingChange {
    pub path: String,
    pub before: Option<Setting>,
    pub after: Option<Setting>,
}

fn encode(s: &str) -> String {
    s.replace('%', "%25")
        .replace('/', "%2F")
        .replace('#', "%23")
        .replace('=', "%3D")
}

fn segment(node: Node<'_, '_>) -> String {
    let kind = node.tag_name().name();
    for key in ["tag", "param", "name"] {
        if let Some(value) = node.attribute(key) {
            return format!("{kind}={key}={}", encode(value));
        }
    }
    kind.to_string()
}

fn capture(node: Node<'_, '_>, path: String, out: &mut ModelSettings, depth: usize) -> Result<()> {
    if depth > 192 {
        return Err(invalid("excessive model tree depth"));
    }
    let mut setting = Setting {
        selection: selection(node),
        attributes: node
            .attributes()
            .filter(|a| !matches!(a.name(), "created" | "modified"))
            .map(|a| (a.name().into(), a.value().into()))
            .collect(),
        text: node
            .children()
            .filter(Node::is_text)
            .filter_map(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        feature_order: Vec::new(),
        values: values(node),
    };
    let mut occurrences = BTreeMap::<String, usize>::new();
    for child in node.children().filter(Node::is_element) {
        if matches!(
            child.tag_name().name(),
            "entityComments"
                | "entityAuthor"
                | "entityModifiedBy"
                | "SolutionNative"
                | "SolverLog"
                | "MeshNative"
                | "GeomNative"
        ) {
            continue;
        }
        let mut key = segment(child);
        let count = occurrences.entry(key.clone()).or_default();
        *count += 1;
        if *count > 1 {
            key += &format!("#{count}");
        }
        if child.attribute("tag").is_some() && !child.tag_name().name().ends_with("List") {
            setting.feature_order.push(key.clone());
        }
        capture(child, format!("{path}/{key}"), out, depth + 1)?;
    }
    out.insert(path, setting);
    Ok(())
}

pub fn settings(path: &Path) -> Result<ModelSettings> {
    let xml = definition(&mut archive(path)?)?;
    let doc = document(&xml)?;
    let mut out = BTreeMap::new();
    for node in doc.root_element().children().filter(Node::is_element) {
        if matches!(
            node.tag_name().name(),
            "ModelParam"
                | "ModelNodeList"
                | "ExprList"
                | "FunctionFeatureList"
                | "CplList"
                | "SelectionList"
                | "PairList"
                | "CoordsysList"
                | "MaterialList"
                | "PhysicsList"
                | "MultiphysicsCouplingList"
                | "StudyList"
                | "SolverSequenceList"
                | "FrameList"
                | "CommonList"
                | "ExtraDimList"
        ) {
            capture(node, format!("/{}", segment(node)), &mut out, 0)?;
        }
    }
    Ok(out)
}

pub fn compare_settings(before: &Path, after: &Path) -> Result<Vec<SettingChange>> {
    let mut left = settings(before)?;
    let mut right = settings(after)?;
    let keys: BTreeSet<_> = left.keys().chain(right.keys()).cloned().collect();
    Ok(keys
        .into_iter()
        .filter_map(|path| {
            let before = left.remove(&path);
            let after = right.remove(&path);
            (before != after).then_some(SettingChange {
                path,
                before,
                after,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{Selection, explicit_ids, selection, value_list};

    #[test]
    fn named_selection_output_is_decoded() {
        let xml = r#"<SelectionFeature tag="sel_port1"><outputSelection><explicit dim="2" entities="-25,-1,14"/></outputSelection><other><explicit entities="-25,-1,14"/></other></SelectionFeature>"#;
        let doc = roxmltree::Document::parse(xml).unwrap();
        let found: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("explicit"))
            .map(selection)
            .collect();
        assert_eq!(
            found,
            vec![Some(Selection::Explicit { ids: vec![14] }), None]
        );
    }

    #[test]
    fn explicit_ids_decode_both_verified_headers() {
        assert_eq!(explicit_ids("-41,-1,21"), Some(vec![21]));
        assert_eq!(explicit_ids("9,2,4,5,6,7"), Some(vec![2, 4, 5, 6, 7]));
        assert_eq!(explicit_ids("-68,-1"), Some(vec![]));
        assert_eq!(explicit_ids("2"), Some(vec![]));
        for raw in ["-24,1,4,11", "9,9", "9,4,2", "1,1", "-41,-1,0", "x"] {
            assert_eq!(explicit_ids(raw), None, "{raw}");
        }
    }

    #[test]
    fn value_lists_decode_rows_and_quotes() {
        assert_eq!(value_list("1|1,'Uniform'"), Some(vec!["Uniform".into()]));
        assert_eq!(
            value_list("3|1,'0'|1,'0'|1,'1'"),
            Some(vec!["0".into(), "0".into(), "1".into()])
        );
        assert_eq!(
            value_list("1|2,'geom1','mesh1'"),
            Some(vec!["geom1".into(), "mesh1".into()])
        );
        assert_eq!(value_list("1|0"), Some(vec![]));
        assert_eq!(value_list("1|1,'it''s'"), Some(vec!["it's".into()]));
        for raw in ["50[ohm]", "1|2,'a'", "2|1,'a'", "1|1,'a"] {
            assert_eq!(value_list(raw), None, "{raw}");
        }
    }
}
