// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the strength of a reinforced concrete section is reckoned from (PR 5.1): the strains
//! at which concrete and steel give up, how much weaker concrete is under loads that act for
//! long, and the shares by which a beam carries a shear force. `sikkatu-design` has the
//! arithmetic; every number stands in the data of the package.
//!
//! A run of the analysis does not depend on these numbers, so they have a hash of their own
//! ([`crate::NormPackage::design_hash`]): a change here makes a design stale and not the
//! loads and the forces under it.

use serde::Deserialize;

use crate::cite::{whole, Cite, Documents, Number};
use crate::Source;

/// The strains of concrete, compression above zero.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StrainFile {
    b0: f64,
    b2: f64,
    b1_red: f64,
    source: Cite,
}

/// The factor of concrete cast upright in a lift higher than `layer_mm`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UprightFile {
    v: f64,
    layer_mm: f64,
    source: Cite,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CrackFile {
    concrete: f64,
    least: f64,
    most: f64,
    stirrups: f64,
    from: f64,
    to: f64,
    counted: f64,
    source: Cite,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PunchFile {
    contour: f64,
    source: Cite,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WindsFile {
    share: f64,
    least: f64,
    most: f64,
    source: Cite,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AxialFile {
    rise: f64,
    fall: f64,
    tension: f64,
    source: Cite,
}

/// `sections.json` of a package.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SectionsFile {
    #[allow(dead_code)]
    note: String,
    strain: StrainFile,
    steel_strain: Number,
    long: Number,
    upright: UprightFile,
    strip: Number,
    crack: CrackFile,
    axial: AxialFile,
    torsion: Number,
    winds: WindsFile,
    punch: PunchFile,
}

/// How a beam carries a shear force: shares of `Rb·b·h0` (the strip between the cracks) and
/// of `Rbt·b·h0` (the crack).
#[derive(Clone, Debug, PartialEq)]
pub struct Shear {
    /// The strip of concrete between two inclined cracks: a share of `Rb·b·h0`.
    pub strip: f64,
    /// The concrete over a crack `c` long, in depths: `concrete / c`, no less than `least`
    /// and no more than `most`.
    pub concrete: f64,
    pub least: f64,
    pub most: f64,
    /// The share of the force of the stirrups a crack crosses.
    pub stirrups: f64,
    /// The shortest and the longest crack, in depths.
    pub from: f64,
    pub to: f64,
    /// Stirrups count when they carry this share of `Rbt·b` by the millimetre, or more.
    pub counted: f64,
    /// A thrust makes the concrete of a crack stronger: by `1 + σ/Rb` up to this share of
    /// `Rb`, no more up to `fall`, and less from there to nothing at `Rb`.
    pub rise: f64,
    pub fall: f64,
    /// A pull makes it weaker: `1 − σ/(tension·Rbt)`.
    pub tension: f64,
    pub strip_source: Source,
    pub source: Source,
    pub axial_source: Source,
}

/// How a rectangle holds a moment that twists it along a crack that winds round it (PR 5.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Winds {
    /// The share of the force of the bars at a face.
    pub share: f64,
    /// What the stirrups carry along a face over what its bars do counts between these two:
    /// neither of them helps more than the other lets it.
    pub least: f64,
    pub most: f64,
    pub source: Source,
}

impl Winds {
    /// The moment that twists a rectangle until it parts at the face `z1` wide, N·mm, `z2` being
    /// its other side: one leg of its closed stirrups carries `leg` by the millimetre of the
    /// element, and the bars at that face `bars`, N.
    pub fn takes(&self, [z1, z2]: [f64; 2], leg: f64, bars: f64) -> f64 {
        let (across, along) = (leg * z1, bars);
        let (across, along) = (
            across.min(self.most * along),
            along.min(across / self.least),
        );
        let turn = z1 / (2.0 * z2 + z1);
        (across * turn + self.share * along) * z2
    }
}

/// What the package says of the strength of sections.
#[derive(Clone, Debug, PartialEq)]
pub struct Sections {
    /// The most concrete is shortened by when all of the section is, evenly.
    pub eps_b0: f64,
    /// The most its edge is shortened by when the other side is stretched.
    pub eps_b2: f64,
    /// Where the stress stops to grow in the diagram of two straight lines.
    pub eps_b1_red: f64,
    pub strain_source: Source,
    /// The most a bar is stretched by.
    pub eps_s: f64,
    pub steel_source: Source,
    /// The factor of concrete, in compression and in tension, where only what acts long is on
    /// the house.
    pub long: f64,
    pub long_source: Source,
    /// The factor of concrete in compression that was cast upright in a lift higher than
    /// `upright_over_mm`.
    pub upright: f64,
    pub upright_over_mm: f64,
    pub upright_source: Source,
    pub shear: Shear,
    /// The most torsion a rectangle takes: a share of `Rb·b²·h`.
    pub torsion: f64,
    pub torsion_source: Source,
    pub winds: Winds,
    /// How far from the face of a column or a pile a plate breaks when one is pushed through
    /// it, in depths of the plate.
    pub punch: f64,
    pub punch_source: Source,
}

impl SectionsFile {
    /// The numbers with their sources in full; an error for a source that is not named, or
    /// for numbers that make no diagram.
    pub(crate) fn read(self, d: &Documents) -> Result<Sections, String> {
        let s = Sections {
            eps_b0: self.strain.b0,
            eps_b2: self.strain.b2,
            eps_b1_red: self.strain.b1_red,
            strain_source: whole(d, &self.strain.source)?,
            eps_s: self.steel_strain.v,
            steel_source: whole(d, &self.steel_strain.source)?,
            long: self.long.v,
            long_source: whole(d, &self.long.source)?,
            upright: self.upright.v,
            upright_over_mm: self.upright.layer_mm,
            upright_source: whole(d, &self.upright.source)?,
            shear: Shear {
                strip: self.strip.v,
                concrete: self.crack.concrete,
                least: self.crack.least,
                most: self.crack.most,
                stirrups: self.crack.stirrups,
                from: self.crack.from,
                to: self.crack.to,
                counted: self.crack.counted,
                rise: self.axial.rise,
                fall: self.axial.fall,
                tension: self.axial.tension,
                strip_source: whole(d, &self.strip.source)?,
                source: whole(d, &self.crack.source)?,
                axial_source: whole(d, &self.axial.source)?,
            },
            torsion: self.torsion.v,
            torsion_source: whole(d, &self.torsion.source)?,
            winds: Winds {
                share: self.winds.share,
                least: self.winds.least,
                most: self.winds.most,
                source: whole(d, &self.winds.source)?,
            },
            punch: self.punch.contour,
            punch_source: whole(d, &self.punch.source)?,
        };
        let q = &s.shear;
        let fine = 0.0 < s.eps_b1_red
            && s.eps_b1_red <= s.eps_b0
            && s.eps_b0 <= s.eps_b2
            && 0.0 < s.eps_s
            && [s.long, s.upright].iter().all(|k| 0.0 < *k && *k <= 1.0)
            && 0.0 < q.from
            && q.from <= q.to
            && q.least <= q.most
            && 0.0 < q.rise
            && q.rise < q.fall
            && q.fall < 1.0
            && 0.0 < q.tension
            && 0.0 < s.winds.share
            && 0.0 < s.winds.least
            && s.winds.least < s.winds.most
            && 0.0 < s.punch
            && s.punch <= 1.0;
        fine.then_some(s)
            .ok_or_else(|| "sections.json: the numbers are out of order".to_string())
    }
}
