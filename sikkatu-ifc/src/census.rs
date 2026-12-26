// SPDX-License-Identifier: AGPL-3.0-or-later
//! What an IFC file holds, counted the way `ifc-roundtrip-mismatch` compares it: the
//! number of products per class and the set of their `GlobalId`s. [`expected`] counts
//! the products the model should give, [`read_census`] the products a file gives; the
//! release keeps its own count in `manifest.json` (`counts.ifc`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use sikkatu_model::rafters::RoofFrame;
use sikkatu_model::{sha256_hex, Code, Issue, Project};

use crate::ifc_map::planned_with;
use crate::writer::schema;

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
    expected_with(p, None)
}

/// The same with the members of the frame of its roof (PR 5.7).
pub fn expected_with(p: &Project, rafters: Option<&RoofFrame>) -> Census {
    let mut c = Census::default();
    for x in planned_with(p, rafters) {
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
    let model = ifc::from_step_bytes(bytes).map_err(|e| e.to_string())?;
    Ok(census_of(&model))
}
