// SPDX-License-Identifier: AGPL-3.0-or-later
//! What an IFC file holds, counted the way `ifc-roundtrip-mismatch` compares it: the
//! number of products per class and the set of their `GlobalId`s. [`expected`] counts
//! the products the model should give, [`read_census`] the products a file gives; the
//! release keeps its own count in `manifest.json` (`counts.ifc`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use sikkatu_model::{sha256_hex, Code, Issue, Project};

use crate::ifc_map::{planned_with, PARAPET};
use crate::writer::{schema, IfcOptions};

/// Products per class (upper case) and their `GlobalId`s.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Census {
    pub products: BTreeMap<String, u64>,
    pub guids: BTreeSet<String>,
    /// Products whose `GlobalId` another product already has.
    pub repeated: u64,
}

impl Census {
    /// SHA-256 of the `GlobalId`s in order, one per line.
    pub fn guids_sha256(&self) -> String {
        let text: Vec<&str> = self.guids.iter().map(String::as_str).collect();
        sha256_hex(text.join("\n").as_bytes()).as_str().to_string()
    }

    /// `counts.ifc` of `manifest.json`.
    pub fn to_json(&self) -> Value {
        json!({"products": self.products, "guids_sha256": self.guids_sha256()})
    }

    /// The products per class and the hash of the `GlobalId`s of `counts.ifc`.
    pub fn counts_of(v: &Value) -> Option<(BTreeMap<String, u64>, String)> {
        let products = v
            .get("products")?
            .as_object()?
            .iter()
            .map(|(k, n)| n.as_u64().map(|n| (k.clone(), n)))
            .collect::<Option<BTreeMap<_, _>>>()?;
        let hash = v.get("guids_sha256")?.as_str()?.to_string();
        Some((products, hash))
    }

    /// Where `found` differs from these counts, as `CLASS want/got` and the `GlobalId`
    /// hash; empty when it does not.
    pub fn differences(
        products: &BTreeMap<String, u64>,
        guids_sha256: &str,
        found: &Census,
    ) -> Vec<String> {
        let mut out = Vec::new();
        let classes: BTreeSet<&String> = products.keys().chain(found.products.keys()).collect();
        for c in classes {
            let want = products.get(c).copied().unwrap_or(0);
            let got = found.products.get(c).copied().unwrap_or(0);
            if want != got {
                out.push(format!("{c} {want}/{got}"));
            }
        }
        if found.repeated > 0 {
            out.push(format!("GlobalId x{}", found.repeated));
        }
        if found.guids_sha256() != guids_sha256 {
            out.push("GlobalId".to_string());
        }
        out
    }

    /// `ifc-roundtrip-mismatch` when `found` is not `self`.
    pub fn mismatch(&self, found: &Census) -> Option<Issue> {
        let diff = Census::differences(&self.products, &self.guids_sha256(), found);
        if diff.is_empty() {
            return None;
        }
        let missing: Vec<&String> = self.guids.difference(&found.guids).take(20).collect();
        let extra: Vec<&String> = found.guids.difference(&self.guids).take(20).collect();
        Some(
            mismatch_issue(&diff)
                .with_data("missing", json!(missing))
                .with_data("extra", json!(extra)),
        )
    }
}

/// `ifc-roundtrip-mismatch` with what differs.
pub fn mismatch_issue(differences: &[String]) -> Issue {
    Issue::new(
        Code::IfcRoundtripMismatch,
        Vec::new(),
        &[("detail", differences.join("; "))],
    )
    .with_data("differences", json!(differences))
}

/// The products the file of `p` must hold.
pub fn expected(p: &Project) -> Census {
    expected_with(p, &IfcOptions::default())
}

/// The same with what `options` add to the house ([`planned_with`]).
pub fn expected_with(p: &Project, options: &IfcOptions) -> Census {
    let mut c = Census::default();
    for x in planned_with(p, options) {
        *c.products.entry(x.class.to_string()).or_default() += 1;
        if !c.guids.insert(x.guid) {
            c.repeated += 1;
        }
    }
    c
}

/// The products of an IFC model in memory.
pub fn census_of(model: &ifc::Model) -> Census {
    let s = schema();
    let mut c = Census::default();
    for (_, e) in model.iter() {
        let name = e.type_name.to_ascii_uppercase();
        if !s.is_a(&name, "IFCPRODUCT") {
            continue;
        }
        *c.products.entry(name).or_default() += 1;
        if let Some(g) = e.text(0) {
            if !c.guids.insert(g.to_string()) {
                c.repeated += 1;
            }
        }
    }
    c
}

/// The products of an IFC file, read back with `openbim-ifc`.
pub fn read_census(bytes: &[u8]) -> Result<Census, String> {
    Ok(read_back(bytes)?.0)
}

/// How much of what is poured and tied on the site the products of a file say they are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    /// Of all that is poured, m3.
    pub concrete_m3: f64,
    /// Of the bars, kg.
    pub steel_kg: f64,
}

/// The products of an IFC file with what they are made of.
pub fn read_back(bytes: &[u8]) -> Result<(Census, Measured), String> {
    let model = ifc::from_step_bytes(bytes).map_err(|e| e.to_string())?;
    Ok((census_of(&model), measured(&model)))
}

/// The entities an attribute refers to.
fn refs(v: Option<&ifc::Value>) -> Vec<ifc::EntityId> {
    let one = |v: &ifc::Value| match v {
        ifc::Value::Ref(id) => Some(*id),
        _ => None,
    };
    match v {
        Some(ifc::Value::List(all)) => all.iter().filter_map(one).collect(),
        other => other.and_then(one).into_iter().collect(),
    }
}

fn of<'m>(model: &'m ifc::Model, v: Option<&ifc::Value>) -> Vec<&'m ifc::Entity> {
    refs(v).into_iter().filter_map(|id| model.get(id)).collect()
}

/// Whether a material is concrete, or that of a layer or a profile in it.
fn is_concrete(model: &ifc::Model, m: &ifc::Entity) -> bool {
    let within = match &*m.type_name {
        "IFCMATERIAL" => return m.text(2) == Some("concrete"),
        "IFCMATERIALLAYERSETUSAGE" | "IFCMATERIALLAYERSET" | "IFCMATERIALLAYER" => 0,
        "IFCMATERIALPROFILESETUSAGE" => 0,
        "IFCMATERIALPROFILESET" | "IFCMATERIALPROFILE" => 2,
        _ => return false,
    };
    let mut within = of(model, m.attribute(within)).into_iter();
    within.any(|m| is_concrete(model, m))
}

/// Whether an element is poured on the site where it is of concrete: piles, the panels walls are
/// made of and those that face them are made elsewhere, but the parapets of terraces are not.
fn is_poured(e: &ifc::Entity) -> bool {
    match &*e.type_name {
        "IFCCOLUMN" | "IFCBEAM" | "IFCSLAB" | "IFCFOOTING" | "IFCSTAIR" => true,
        "IFCWALL" => matches!(e.attribute(8), Some(ifc::Value::Enum(v)) if &**v == PARAPET),
        _ => false,
    }
}

/// The quantity `name` of an `IfcElementQuantity`.
fn quantity(model: &ifc::Model, set: &ifc::Entity, name: &str) -> Option<f64> {
    let mut all = of(model, set.attribute(5)).into_iter();
    let one = all.find(|q| q.text(0) == Some(name))?;
    match one.attribute(3) {
        Some(ifc::Value::Real(v)) => Some(*v),
        Some(ifc::Value::Integer(v)) => Some(*v as f64),
        _ => None,
    }
}

fn measured(model: &ifc::Model) -> Measured {
    let mut concrete: BTreeSet<ifc::EntityId> = BTreeSet::new();
    for (_, e) in model.iter() {
        if &*e.type_name != "IFCRELASSOCIATESMATERIAL" {
            continue;
        }
        let made = of(model, e.attribute(5));
        if made.iter().any(|m| is_concrete(model, m)) {
            let poured = |id: &ifc::EntityId| model.get(*id).is_some_and(is_poured);
            concrete.extend(refs(e.attribute(4)).into_iter().filter(poured));
        }
    }
    let mut out = Measured::default();
    for (_, e) in model.iter() {
        match &*e.type_name {
            "IFCRELDEFINESBYPROPERTIES" => {
                let parts = refs(e.attribute(4)).into_iter();
                let n = parts.filter(|id| concrete.contains(id)).count();
                let sets = of(model, e.attribute(5)).into_iter();
                let sets = sets.filter(|q| &*q.type_name == "IFCELEMENTQUANTITY");
                let each: f64 = sets.filter_map(|q| quantity(model, q, "NetVolume")).sum();
                out.concrete_m3 += n as f64 * each;
            }
            "IFCREINFORCINGBARTYPE" => {
                let sets = of(model, e.attribute(5)).into_iter();
                let sets = sets.filter(|q| &*q.type_name == "IFCELEMENTQUANTITY");
                out.steel_kg += sets
                    .filter_map(|q| quantity(model, q, "Weight"))
                    .sum::<f64>();
            }
            _ => {}
        }
    }
    out
}
