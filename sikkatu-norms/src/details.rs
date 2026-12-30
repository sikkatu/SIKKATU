// SPDX-License-Identifier: AGPL-3.0-or-later
//! How a code has bars placed in concrete (PR 5.2): the concrete over them and between them,
//! the least and the farthest of them, the stirrups that hold them, how far they go into a
//! support, and how wide a crack may open. `sikkatu-design` chooses by these numbers and
//! `sikkatu-verify` judges by them; every number stands in the data of the package.
//!
//! Lengths are in mm. As with [`crate::sections`], no load and no force depends on them.

use std::ops::Deref;

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::cite::{whole, Cite, Documents};
use crate::Source;

/// Numbers of one rule and where they stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule<T> {
    of: T,
    pub source: Source,
}

impl<T> Deref for Rule<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.of
    }
}

macro_rules! numbers {
    ($($(#[$doc:meta])* $name:ident { $($(#[$of:meta])* $field:ident),+ $(,)? })+) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $($(#[$of])* pub $field: f64,)+
        }

        impl $name {
            fn all(&self) -> Vec<f64> {
                vec![$(self.$field),+]
            }
        }
    )+};
}

numbers! {
    /// Concrete over the bars that carry, by where the part of the frame stands.
    Cover {
        dry, damp, outdoor,
        /// In the ground, over a bed of lean concrete.
        ground,
        /// By how much less there may be over a stirrup.
        tie_less,
        /// Never less than this, nor than the bar.
        least,
    }
    /// The clear way between two bars, never less than the bar.
    Gap { bottom, top, upright }
    /// The least of the bars at one face, % of `b·h0`, by the slenderness `l0/i`.
    Least {
        stocky_pct, slender_pct, stocky, slender,
        /// Bars all round a section: this many times more, of the whole section.
        all_round,
    }
    /// The farthest two bars stand from each other, between their middles.
    Far {
        thin_h_mm, thin_mm, depths, level_mm,
        /// In a column across the way it bends, and along it.
        across_mm, along_mm,
    }
    /// The bars of a rib wider than `over_mm`: no fewer than `bars`, and the share of them
    /// that goes to the support.
    Through { over_mm, bars, share }
    /// How thick a stirrup is: a share of the bars it holds.
    Tie { share, least_mm }
    /// The step of the stirrups of a beam: where the concrete alone does not carry the shear
    /// force, and where it does.
    Step { needed_depths, needed_mm, plain_depths, plain_mm }
    /// The stirrups that hold bars under pressure.
    Held {
        bars, mm, heavy_pct, heavy_bars, heavy_mm,
        /// A bar in a corner of a stirrup no farther than this from the next.
        bend_mm,
        /// On a side no wider than that one stirrup holds this many bars.
        one_tie,
    }
    /// How concrete holds a bar, shares of `Rbt`.
    Bond { plain, ribbed, thick_over_mm, thick }
    /// How far a bar goes on past the place where it is needed, shares of the full length.
    Anchor {
        pulled, pressed,
        /// With a bend at its end, or with bars welded across it.
        helped,
        bars, mm, share,
        /// Past the face of a free end where the concrete carries the shear force, diameters.
        end_bars,
    }
    /// Two bars side by side in place of one.
    Lap {
        pulled, pressed,
        /// When every bar is lapped in one place.
        all,
        /// The share of the bars lapped in one place, and how long one place is, in laps.
        share, zone,
        bars, mm, least,
    }
    /// The mandrel a bar is bent about, in diameters of the bar.
    Bend { ribbed, ribbed_thick, plain, plain_thick, thick_from_mm }
    /// The most a column may be slender, `l0/i`.
    Slender { column }
    /// What a column of a frame counts as high, a share of what it is.
    Height { share }
    /// How far aside a thrust stands at the least: parts of the height and of the section.
    Aside { height, depth, mm }
    /// How stiff a column is when it sways: `kb·Eb·I / (φl·(add + δe)) + ks·Es·Is`.
    Sway {
        kb, ks, add,
        /// The ends of `δe`.
        least, most,
        long_most,
    }
    /// How wide a crack opens.
    Crack {
        /// The most under what acts long and under all.
        long_mm, short_mm,
        /// How much wider a crack is after long.
        long,
        ribbed, plain, bent, pulled,
        /// What the concrete between two cracks takes off the bars.
        relief,
        /// By how much the moment that cracks a section is more than an elastic one.
        plastic,
        /// The concrete that hangs on the bars: a share of the height that is pulled, from
        /// `covers` times the way to the middle of the bars up to `half` of the section.
        zone, covers, half,
        /// The way between two cracks by that concrete and by the bars, and its ends.
        between, least_bars, least_mm, most_bars, most_mm,
    }
    /// A frame cast on the site.
    Frame {
        /// The thinnest bars of columns, and of beams `beam_h_mm` high and more.
        column_mm, beam_mm, beam_h_mm,
        /// Stirrups along a lap of a column, in diameters of the thinner bar.
        lap_bars,
        /// Bars are lapped at every storey no lower than this, when no thicker than `skip_mm`.
        storey_mm, skip_mm,
        /// A bar is shifted no steeper than 1 to this.
        crank,
        /// The bars one stirrup of a beam holds in a row, pulled and pressed.
        row_pulled, row_pressed,
        /// A beam this wide has stirrups of four legs.
        four_legs_mm,
    }
}

/// What a package says of the place of bars.
#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    pub cover: Rule<Cover>,
    pub gap: Rule<Gap>,
    pub least: Rule<Least>,
    pub far: Rule<Far>,
    pub through: Rule<Through>,
    pub tie: Rule<Tie>,
    pub step: Rule<Step>,
    pub held: Rule<Held>,
    pub bond: Rule<Bond>,
    pub anchor: Rule<Anchor>,
    pub lap: Rule<Lap>,
    pub bend: Rule<Bend>,
    pub slender: Rule<Slender>,
    pub height: Rule<Height>,
    pub aside: Rule<Aside>,
    pub sway: Rule<Sway>,
    pub crack: Rule<Crack>,
    pub frame: Rule<Frame>,
}

impl Cover {
    /// The least concrete over a bar `d` thick where the part asks for `place`; over a stirrup
    /// there may be less.
    pub fn over(&self, place: f64, d: f64, tie: bool) -> f64 {
        let less = if tie { self.tie_less } else { 0.0 };
        (place - less).max(d).max(self.least)
    }
}

impl Least {
    /// The least % at one face of a part this slender.
    pub fn at(&self, slender: f64) -> f64 {
        let far = (slender - self.stocky) / (self.slender - self.stocky);
        self.stocky_pct + (self.slender_pct - self.stocky_pct) * far.clamp(0.0, 1.0)
    }
}

impl Details {
    /// How long a bar `d` thick goes on for concrete to hold all of its strength `rs`, MPa,
    /// before the shares of [`Anchor`] and [`Lap`]; `rbt` is the strength of the concrete in
    /// tension.
    pub fn whole_length(&self, d: f64, ribbed: bool, rs: f64, rbt: f64) -> f64 {
        let kind = match ribbed {
            true => self.bond.ribbed,
            false => self.bond.plain,
        };
        let thick = match d > self.bond.thick_over_mm {
            true => self.bond.thick,
            false => 1.0,
        };
        rs * d / (4.0 * kind * thick * rbt)
    }

    /// How far a bar pulled to the share `share` of its strength goes on, of its whole length
    /// `whole`.
    pub fn anchored(&self, d: f64, whole: f64, share: f64) -> f64 {
        let a = &self.anchor;
        (a.pulled * whole * share)
            .max(a.bars * d)
            .max(a.mm)
            .max(a.share * whole)
    }

    /// The same of a pressed bar: only its straight part counts.
    pub fn pressed(&self, d: f64, whole: f64, share: f64) -> f64 {
        let a = &self.anchor;
        (a.pressed * whole * share)
            .max(a.bars * d)
            .max(a.mm)
            .max(a.share * whole)
    }

    /// The thickness of what a bar `d` thick is bent round, whole mm: a machine is told no parts
    /// of one.
    pub fn mandrel(&self, d: f64, ribbed: bool) -> f64 {
        let b = &self.bend;
        let times = match (ribbed, d < b.thick_from_mm) {
            (true, true) => b.ribbed,
            (true, false) => b.ribbed_thick,
            (false, true) => b.plain,
            (false, false) => b.plain_thick,
        };
        (d * times - 1e-9).ceil()
    }

    /// The lap of two pulled bars, `all` when every bar is lapped in one place.
    pub fn lapped(&self, d: f64, whole: f64, all: bool) -> f64 {
        let l = &self.lap;
        let k = if all { l.all } else { l.pulled };
        (k * whole).max(l.bars * d).max(l.mm)
    }
}

/// Takes the rule `key` out of the file.
fn rule<T: DeserializeOwned>(
    all: &mut Map<String, Value>,
    key: &str,
    d: &Documents,
    numbers: impl Fn(&T) -> Vec<f64>,
) -> Result<Rule<T>, String> {
    let why = |e: String| format!("details.json: {key}: {e}");
    let mut v = all.remove(key).ok_or_else(|| why("absent".into()))?;
    let source = v.as_object_mut().and_then(|o| o.remove("source"));
    let cite: Cite =
        serde_json::from_value(source.unwrap_or_default()).map_err(|e| why(e.to_string()))?;
    let of: T = serde_json::from_value(v).map_err(|e| why(e.to_string()))?;
    if !numbers(&of).iter().all(|n| n.is_finite() && *n > 0.0) {
        return Err(why("a number is not above zero".into()));
    }
    Ok(Rule {
        of,
        source: whole(d, &cite)?,
    })
}

impl Details {
    /// Reads `details.json` of a package.
    pub(crate) fn read(file: Value, d: &Documents) -> Result<Details, String> {
        let Value::Object(mut all) = file else {
            return Err("details.json: no object".into());
        };
        all.remove("note");
        let it = &mut all;
        let out = Details {
            cover: rule(it, "cover", d, Cover::all)?,
            gap: rule(it, "gap", d, Gap::all)?,
            least: rule(it, "least", d, Least::all)?,
            far: rule(it, "far", d, Far::all)?,
            through: rule(it, "through", d, Through::all)?,
            tie: rule(it, "tie", d, Tie::all)?,
            step: rule(it, "step", d, Step::all)?,
            held: rule(it, "held", d, Held::all)?,
            bond: rule(it, "bond", d, Bond::all)?,
            anchor: rule(it, "anchor", d, Anchor::all)?,
            lap: rule(it, "lap", d, Lap::all)?,
            bend: rule(it, "bend", d, Bend::all)?,
            slender: rule(it, "slender", d, Slender::all)?,
            height: rule(it, "height", d, Height::all)?,
            aside: rule(it, "aside", d, Aside::all)?,
            sway: rule(it, "sway", d, Sway::all)?,
            crack: rule(it, "crack", d, Crack::all)?,
            frame: rule(it, "frame", d, Frame::all)?,
        };
        match all.keys().next() {
            Some(k) => Err(format!("details.json: {k}: no such rule")),
            None => Ok(out),
        }
    }
}
