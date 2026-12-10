// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading the HDF5 files of suanPan's recorders, two ways: `hdf5-pure` (no C library) and,
//! with `--features metno`, `hdf5-metno` (the C libhdf5).
//!
//! Layout (suanPan sources, `Recorder/ModalRecorder.cpp`, `ModalForceRecorder.cpp`,
//! `EigenRecorder.cpp`; every dataset is native double of shape `[n, 1]`, default properties):
//! * `R{T}-Modal.h5`: `Frequency` (Hz); a group per requested direction (`U1`, `U2`...) with
//!   `ParticipationFactor` and `EffectiveMass`; groups `Mode 1`, `Mode 2`... with `N{node}`,
//!   the mass-normalised mode shape at the node.
//! * `R{T}-ModalForce.h5`: groups `Mode i` with subgroups `Nodes` (`N{node}`: K*phi assembled
//!   at the node) and `Elements` (`E{element}`: K_e*phi_e of the element, global axes).
//! * `Eigenvalue.h5`: `Eigenvalue` (omega^2) and groups `Eigenvalue i` with `N{node}`.

use std::collections::BTreeMap;
use std::path::Path;

/// One way of reading HDF5.
pub trait Reader {
    fn name(&self) -> &'static str;
    /// A dataset as f64, by its path from the root (`Mode 1/N5`).
    fn read(&self, file: &Path, path: &str) -> Result<Vec<f64>, String>;
    /// Subgroups and datasets of a group (`""` is the root), names only, sorted.
    fn list(&self, file: &Path, group: &str) -> Result<(Vec<String>, Vec<String>), String>;
}

/// `hdf5-pure`.
pub struct Pure;

impl Reader for Pure {
    fn name(&self) -> &'static str {
        "hdf5-pure 0.48.0"
    }

    fn read(&self, file: &Path, path: &str) -> Result<Vec<f64>, String> {
        let f = hdf5_pure::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let ds = f.dataset(path).map_err(|e| format!("{path}: {e}"))?;
        ds.read_f64().map_err(|e| format!("{path}: {e}"))
    }

    fn list(&self, file: &Path, group: &str) -> Result<(Vec<String>, Vec<String>), String> {
        let f = hdf5_pure::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let g = if group.is_empty() {
            f.root()
        } else {
            f.group(group).map_err(|e| format!("{group}: {e}"))?
        };
        let mut groups = g.groups().map_err(|e| format!("{group}: {e}"))?;
        let mut sets = g.datasets().map_err(|e| format!("{group}: {e}"))?;
        groups.sort();
        sets.sort();
        Ok((groups, sets))
    }
}

/// `hdf5-metno` (libhdf5).
#[cfg(feature = "metno")]
pub struct Metno;

#[cfg(feature = "metno")]
impl Reader for Metno {
    fn name(&self) -> &'static str {
        "hdf5-metno 0.15.3"
    }

    fn read(&self, file: &Path, path: &str) -> Result<Vec<f64>, String> {
        let f = hdf5_metno::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let ds = f.dataset(path).map_err(|e| format!("{path}: {e}"))?;
        ds.read_raw::<f64>().map_err(|e| format!("{path}: {e}"))
    }

    fn list(&self, file: &Path, group: &str) -> Result<(Vec<String>, Vec<String>), String> {
        let f = hdf5_metno::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let base = |full: String| full.rsplit('/').next().unwrap_or("").to_string();
        let (gs, ds) = if group.is_empty() {
            (f.groups(), f.datasets())
        } else {
            let g = f.group(group).map_err(|e| format!("{group}: {e}"))?;
            (g.groups(), g.datasets())
        };
        let mut groups: Vec<String> = gs
            .map_err(|e| format!("{group}: {e}"))?
            .into_iter()
            .map(|g| base(g.name()))
            .collect();
        let mut sets: Vec<String> = ds
            .map_err(|e| format!("{group}: {e}"))?
            .into_iter()
            .map(|d| base(d.name()))
            .collect();
        groups.sort();
        sets.sort();
        Ok((groups, sets))
    }
}

/// Every reader built into this probe.
pub fn readers() -> Vec<Box<dyn Reader>> {
    #[allow(unused_mut)]
    let mut v: Vec<Box<dyn Reader>> = vec![Box::new(Pure)];
    #[cfg(feature = "metno")]
    v.push(Box::new(Metno));
    v
}

/// Tag out of `N12` / `E3`.
fn tag_of(name: &str, prefix: char) -> Option<u64> {
    name.strip_prefix(prefix)?.parse().ok()
}

/// Mode number out of `Mode 3` / `Eigenvalue 3`.
fn mode_of(name: &str, prefix: &str) -> Option<usize> {
    name.strip_prefix(prefix)?.trim().parse().ok()
}

/// Contents of `R{T}-Modal.h5`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modal {
    pub frequency: Vec<f64>,
    /// Direction -> (participation factors, effective masses), one value per mode.
    pub directions: BTreeMap<String, (Vec<f64>, Vec<f64>)>,
    /// Per mode: node -> mass-normalised shape at the node.
    pub shapes: Vec<BTreeMap<u64, Vec<f64>>>,
}

pub fn read_modal(r: &dyn Reader, file: &Path) -> Result<Modal, String> {
    let mut m = Modal {
        frequency: r.read(file, "Frequency")?,
        ..Modal::default()
    };
    let (groups, _) = r.list(file, "")?;
    let mut modes: Vec<(usize, String)> = Vec::new();
    for g in groups {
        if let Some(i) = mode_of(&g, "Mode ") {
            modes.push((i, g));
        } else {
            let p = r.read(file, &format!("{g}/ParticipationFactor"))?;
            let e = r.read(file, &format!("{g}/EffectiveMass"))?;
            m.directions.insert(g, (p, e));
        }
    }
    modes.sort();
    for (_, g) in modes {
        let (_, sets) = r.list(file, &g)?;
        let mut shape = BTreeMap::new();
        for s in sets {
            if let Some(t) = tag_of(&s, 'N') {
                shape.insert(t, r.read(file, &format!("{g}/{s}"))?);
            }
        }
        m.shapes.push(shape);
    }
    Ok(m)
}

/// Contents of `R{T}-ModalForce.h5`: per mode, (node forces, element forces).
pub type NodeElementForces = (BTreeMap<u64, Vec<f64>>, BTreeMap<u64, Vec<f64>>);

pub fn read_modal_force(r: &dyn Reader, file: &Path) -> Result<Vec<NodeElementForces>, String> {
    let (groups, _) = r.list(file, "")?;
    let mut modes: Vec<(usize, String)> = groups
        .into_iter()
        .filter_map(|g| mode_of(&g, "Mode ").map(|i| (i, g)))
        .collect();
    modes.sort();
    let mut out = Vec::new();
    for (_, g) in modes {
        let mut nodes = BTreeMap::new();
        let mut elems = BTreeMap::new();
        for (sub, prefix, map) in [("Nodes", 'N', &mut nodes), ("Elements", 'E', &mut elems)] {
            let path = format!("{g}/{sub}");
            let (_, sets) = r.list(file, &path)?;
            for s in sets {
                if let Some(t) = tag_of(&s, prefix) {
                    map.insert(t, r.read(file, &format!("{path}/{s}"))?);
                }
            }
        }
        out.push((nodes, elems));
    }
    Ok(out)
}

/// `Eigenvalue` of `Eigenvalue.h5` (omega^2, 1/s^2).
pub fn read_eigenvalues(r: &dyn Reader, file: &Path) -> Result<Vec<f64>, String> {
    r.read(file, "Eigenvalue")
}
