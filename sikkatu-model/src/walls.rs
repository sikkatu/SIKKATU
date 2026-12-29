// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the walls of a house are made of, layer by layer (PR 4.9).
//!
//! The house has a frame, so a wall fills it: its core of blocks, of bricks or of panels of
//! reinforced concrete stands between the columns and under the beam. What covers an outside wall
//! goes in front of the columns and of the beams, from the core outwards: insulation, air, a
//! facing. So the thickness of a type of wall is that of its core, which the rooms are measured
//! by, and [`WallType::outside`] has the rest.
//!
//! The core of a bare wall stands in the middle of the frame. One that is covered is moved out,
//! up to the faces of the columns, so that the columns do not stick through the insulation and
//! the rooms are larger: as far as its beam still carries it and as the rooms end at the axes.
//!
//! A facing of bricks stands by itself on the foundation, all the storeys of it, and is only
//! tied to the wall. Render lies on the insulation. Boards, siding and solar panels hang in front
//! of the core on a frame of rails, whose brackets reach through the insulation to it: the air
//! behind them goes by the facing, and the brackets let some heat out ([`Held`]).
//!
//! [`WallsSaid`] is what the user has said, [`made`] what comes of it: where nobody has said how
//! thick a layer is, the usual thickness is taken and named, so that the answer can say so.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::catalog::{masonry_name, part_name, wall_data, FrameData, Product};
use crate::model::{Masonry, Material, MaterialKind, WallType};
use crate::units::{Mm, Real};
use crate::{Fact, MatId, Origin, Project, Source, WtpId};

/// What keeps the heat out.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Insulation {
    /// Slabs of stone (basalt) wool.
    StoneWool,
    GlassWool,
    /// Expanded polystyrene, white foam.
    Eps,
    /// Extruded polystyrene.
    Xps,
    /// Polyisocyanurate or polyurethane foam boards.
    Pir,
    /// Another one, by the numbers of its maker.
    Other,
}

impl Insulation {
    pub fn as_str(self) -> &'static str {
        match self {
            Insulation::StoneWool => "stone_wool",
            Insulation::GlassWool => "glass_wool",
            Insulation::Eps => "eps",
            Insulation::Xps => "xps",
            Insulation::Pir => "pir",
            Insulation::Other => "other",
        }
    }
}

/// What the house shows outside.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Facing {
    /// Solid facing brick.
    Brick,
    /// Facing brick with holes.
    HollowBrick,
    /// Natural stone laid as a wall.
    Stone,
    /// Plaster on the insulation, or on the core where there is none.
    Render,
    /// Boards or tiles on a metal frame: fibre cement, porcelain, composite.
    Panels,
    /// Solar panels on a metal frame.
    SolarPanels,
    /// Siding of vinyl or metal.
    Siding,
    /// Boards of wood on battens.
    Wood,
}

impl Facing {
    pub fn as_str(self) -> &'static str {
        match self {
            Facing::Brick => "brick",
            Facing::HollowBrick => "hollow_brick",
            Facing::Stone => "stone",
            Facing::Render => "render",
            Facing::Panels => "panels",
            Facing::SolarPanels => "solar_panels",
            Facing::Siding => "siding",
            Facing::Wood => "wood",
        }
    }
}

/// What the rails and the brackets are of that hold a facing in front of a wall.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FrameOf {
    Aluminium,
    /// Galvanised.
    Steel,
    Stainless,
    /// Battens as thick as the insulation.
    Wood,
}

impl FrameOf {
    pub fn as_str(self) -> &'static str {
        match self {
            FrameOf::Aluminium => "aluminium",
            FrameOf::Steel => "steel",
            FrameOf::Stainless => "stainless",
            FrameOf::Wood => "wood",
        }
    }
}

/// The core of a wall as the user has said it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoreSaid {
    pub of: Masonry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<Mm>,
}

/// The insulation as the user has said it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InsulationSaid {
    pub of: Insulation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<Mm>,
    /// What the program has taken for the climate of the place, where nobody has said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_mm: Option<Mm>,
    /// Its maker and its name, as the program lists it or as the user says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// By the sheet of the maker, where the user has given it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_kg_m3: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lambda_w_mk: Option<Real>,
}

/// The facing as the user has said it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FacingSaid {
    pub of: Facing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<Mm>,
    /// By the square metre without what holds it, where the user has given it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kg_m2: Option<Real>,
    /// What it hangs on, where the user has said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameOf>,
}

/// What the user has said the walls are made of (schema 1.18, PR 4.9). What is left out the
/// program takes by `design_settings.walls`, by the place of the house and by habit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallsSaid {
    /// The core of the outside walls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer: Option<CoreSaid>,
    /// The partitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<CoreSaid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insulation: Option<InsulationSaid>,
    /// The air behind the facing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<FacingSaid>,
    pub source: Source,
}

/// A layer on the outside of a wall (schema 1.18, PR 4.9).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallLayer {
    pub of: LayerOf,
    /// None of air.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<MatId>,
    pub thickness_mm: Mm,
    /// A facing that carries its own weight down to the foundation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stands: bool,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LayerOf {
    Insulation,
    Air,
    Facing,
}

impl WallType {
    /// How far from the axis of the wall the two faces of its core are: the one in the rooms and
    /// the one outside, each on its side.
    pub fn faces(&self) -> [f64; 2] {
        let mm = self.thickness_mm.0 as f64;
        let out = self.core_out_mm.map_or(mm / 2.0, |v| v.0 as f64);
        [mm - out, out]
    }

    /// From the axis of the wall to its outside face with all that covers it, whole mm.
    pub fn out_mm(&self) -> i64 {
        self.faces()[1].ceil() as i64 + self.outside_mm()
    }

    /// All that covers the core outside.
    pub fn outside_mm(&self) -> i64 {
        self.outside.iter().map(|l| l.thickness_mm.0).sum()
    }

    /// The layers outside with the distances of their two faces from the axis.
    pub fn outside_at(&self) -> Vec<(&WallLayer, [f64; 2])> {
        let mut at = self.faces()[1];
        let mut out = Vec::new();
        for l in &self.outside {
            let next = at + l.thickness_mm.0 as f64;
            out.push((l, [at, next]));
            at = next;
        }
        out
    }
}

/// A layer as it is made, with what it is and what it weighs.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// None of the core.
    pub of: Option<LayerOf>,
    /// `rc_panel`, `stone_wool`, `air`, `brick`.
    pub key: &'static str,
    /// In the current language; of a product its maker and its name.
    pub name: String,
    /// Whether its name is one of a product.
    pub product: bool,
    pub mm: i64,
    /// None of air.
    pub kind: Option<MaterialKind>,
    pub density_kg_m3: f64,
    pub lambda_w_mk: f64,
    pub stands: bool,
}

impl Layer {
    pub fn kg_m2(&self) -> f64 {
        self.density_kg_m3 * self.mm as f64 / 1000.0
    }
}

/// What the program has taken because nobody has said it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Taken {
    /// What the walls are built of.
    Walls,
    /// What the partitions are built of, where only the outside walls were spoken of.
    Inner,
    OuterThickness,
    InsulationThickness,
    /// The numbers of a product the program does not know, by those of its kind.
    InsulationNumbers,
    Gap,
    FacingThickness,
}

/// What holds a facing that hangs in front of the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub of: FrameOf,
    /// The rails with their brackets, by the square metre; the layer of the facing weighs with
    /// them.
    pub kg_m2: f64,
    /// It is anchored to the beams and columns of the house: the wall itself is too light.
    pub on_beams: bool,
    /// From the outside face of the core, or of the beams it is anchored to, to the back of the
    /// facing.
    pub reach_mm: i64,
    /// The same from the columns, where these come out farther.
    pub from_columns_mm: Option<i64>,
    /// How deep a rail there is room for behind the facing.
    pub room_mm: i64,
    /// The heat that goes out by them, W/(m² K).
    pub heat_w_m2k: f64,
}

/// How long the brackets are to be: any from the least to the most do, for the rail slides in
/// them. `take_mm` is one that is sold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bracket {
    pub least_mm: i64,
    pub most_mm: i64,
    pub take_mm: Option<i64>,
}

impl Held {
    /// The deepest of the usual rails there is room for. None where the air is too narrow for
    /// any, or where there are battens in place of rails.
    pub fn rail_mm(&self) -> Option<i64> {
        let d = wall_data();
        let rails = d.brackets.rails_mm.iter().rev();
        let some = !d.frames[&self.of].brackets_mm.is_empty();
        rails.copied().find(|r| some && *r <= self.room_mm)
    }

    /// The brackets that hold a rail `rail_mm` deep with its outer edge `reach_mm` from what they
    /// stand on. None where the rail itself lies there.
    pub fn bracket(&self, rail_mm: i64, reach_mm: i64) -> Option<Bracket> {
        let d = wall_data();
        let b = &d.brackets;
        let sold = &d.frames[&self.of].brackets_mm;
        let (first, last) = (*sold.first()?, *sold.last()?);
        let (least, most) = (reach_mm - (rail_mm - b.in_mm), reach_mm - b.out_mm);
        if most < first {
            return None;
        }
        let least = least.max(first);
        let fits = |l: &i64| (least..=most).contains(l);
        // Not every maker has the same lengths: some have them by 20 mm, and brackets of sheet
        // are bent to any ten.
        let by = |step: i64| Some(most.min(last) / step * step).filter(fits);
        let sold = sold.iter().copied().filter(fits).max();
        Some(Bracket {
            least_mm: least,
            most_mm: most,
            take_mm: sold.or_else(|| by(20)).or_else(|| by(10)),
        })
    }
}

/// The walls of a house as they are made.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// The core of an outside wall, then what covers it, from the core outwards.
    pub outer: Vec<Layer>,
    pub inner: Layer,
    /// How far from the axis the outside face of the core is, where it is covered.
    pub core_out: Option<i64>,
    /// How much of the insulation is left in front of the columns, below zero where they come
    /// through it; none without insulation.
    pub over_columns: Option<i64>,
    /// None of a facing that stands by itself or lies on what is behind it.
    pub held: Option<Held>,
    pub taken: BTreeSet<Taken>,
}

impl Made {
    /// From the axis of an outside wall to its outside face, whole mm.
    pub fn out_mm(&self) -> i64 {
        let [core, rest @ ..] = &self.outer[..] else {
            return 0;
        };
        let core_out = self.core_out.unwrap_or((core.mm + 1) / 2);
        core_out + rest.iter().map(|l| l.mm).sum::<i64>()
    }

    /// How far an outside wall and a partition come into the rooms from their axes, whole mm.
    pub fn inside_mm(&self) -> [i64; 2] {
        let core = self.outer.first().map_or(0, |l| l.mm);
        let outer = self.core_out.map_or(core / 2, |out| core - out);
        [outer, self.inner.mm / 2]
    }

    /// How much heat an outside wall lets through, W/(m² K): its layers, and what goes out by the
    /// brackets of its facing.
    pub fn u_w_m2k(&self) -> f64 {
        layers_u_w_m2k(&self.outer) + self.held.map_or(0.0, |h| h.heat_w_m2k)
    }
}

/// Whether the walls of `p` are covered with solar panels.
pub fn solar_walls(p: &Project) -> bool {
    let said = p.design_settings.wall_layers.as_ref();
    let facing = said.and_then(|s| s.facing.as_ref());
    facing.is_some_and(|f| f.of == Facing::SolarPanels)
}

/// How far from the axis the outside face of a covered core `mm` thick is: at the faces of the
/// smallest columns, unless a third of it would hang over the narrowest beam or the rooms would
/// go beyond the axes. The larger columns of a finished frame do not move it, so the rooms stay
/// as they are.
pub fn core_out(mm: i64) -> i64 {
    let f = &wall_data().frame_half_mm;
    let rests = f.beam + mm / 3;
    f.column.min(rests).min(mm).max((mm + 1) / 2)
}

/// A product by what the user calls it: every word of its maker and of its name is there, or its
/// key is.
pub fn product(said: &str) -> Option<&'static Product> {
    let words = |s: &str| -> BTreeSet<String> {
        let one = |c: char| if c.is_alphanumeric() { c } else { ' ' };
        let low: String = s.chars().flat_map(char::to_lowercase).map(one).collect();
        low.split_whitespace().map(str::to_string).collect()
    };
    let here = words(said);
    let all = wall_data().products.iter();
    // The one with the most words: "Thermalrock S80" before "Thermalrock".
    all.filter(|p| p.key == said || words(&p.name).is_subset(&here))
        .max_by_key(|p| words(&p.name).len())
}

fn core(kind: Masonry, mm: i64) -> Layer {
    let of = &wall_data().materials[&kind];
    Layer {
        of: None,
        key: kind.as_str(),
        name: masonry_name(kind).to_string(),
        product: false,
        mm,
        kind: Some(match kind {
            Masonry::RcPanel => MaterialKind::Panel,
            _ => MaterialKind::Masonry,
        }),
        density_kg_m3: of.density_kg_m3,
        lambda_w_mk: of.lambda_w_mk,
        stands: false,
    }
}

/// How thick the insulation in front of a core `core_mm` thick is where nobody has said it: by
/// whether it snows there, and so much that the columns are covered too. Of a product the
/// thinnest slab sold that is not thinner than that.
pub fn usual_insulation(core_mm: i64, snow: bool, product: Option<&Product>) -> i64 {
    let d = wall_data();
    let want = match snow {
        true => d.insulation_mm.usual.snow,
        false => d.insulation_mm.usual.warm,
    };
    let columns = d.frame_half_mm.column - core_out(core_mm);
    let want = want.max(columns + d.insulation_mm.over_columns);
    let sold = product.map(|p| p.mm.iter().copied().filter(|t| *t >= want).min());
    sold.flatten().unwrap_or(want)
}

fn insulation(s: &InsulationSaid, snow: bool, core_mm: i64, taken: &mut BTreeSet<Taken>) -> Layer {
    let d = wall_data();
    let usual = &d.insulation[&s.of];
    let known = s.product.as_deref().and_then(product);
    let mm = s.thickness_mm.map(|t| t.0).unwrap_or_else(|| {
        taken.insert(Taken::InsulationThickness);
        let mm = s.taken_mm.map(|t| t.0);
        mm.unwrap_or_else(|| usual_insulation(core_mm, snow, known))
    });
    let number =
        |said: Option<Real>, of: Option<f64>, usual: f64| said.map(|v| v.0).or(of).unwrap_or(usual);
    if known.is_none() && s.lambda_w_mk.is_none() {
        let own = s.product.is_some() || s.of == Insulation::Other;
        own.then(|| taken.insert(Taken::InsulationNumbers));
    }
    Layer {
        of: Some(LayerOf::Insulation),
        key: s.of.as_str(),
        name: match (known, &s.product) {
            (Some(p), _) => format!("{} {}", p.brand, p.name),
            (None, Some(said)) => said.clone(),
            (None, None) => part_name(s.of.as_str()).to_string(),
        },
        product: s.product.is_some(),
        mm,
        kind: Some(MaterialKind::Insulation),
        density_kg_m3: number(
            s.density_kg_m3,
            known.and_then(|p| p.density_kg_m3),
            usual.density_kg_m3,
        ),
        lambda_w_mk: number(
            s.lambda_w_mk,
            known.map(|p| p.lambda_w_mk),
            usual.lambda_w_mk,
        ),
        stands: false,
    }
}

/// The heat that goes out by the brackets of a square metre of a facade through `insulation_mm` to
/// a wall that conducts `lambda`: a bar of metal with what stands before and behind it. Where the
/// wall has no insulation they let out no more than the wall itself.
fn by_brackets(f: &FrameData, insulation_mm: i64, lambda: f64) -> f64 {
    if insulation_mm <= 0 {
        return 0.0;
    }
    let along = insulation_mm as f64 / 1000.0 / f.bar_w_m_k;
    f.per_m2 / (along + f.spread / lambda + f.rest_k_w)
}

/// The walls of `p` by what the user has said and, where nothing was said, by habit.
pub fn made(p: &Project) -> Made {
    made_round(p, crate::facade::frame_out(p))
}

/// The same round a frame whose columns come `frame_out` from the axes of the outside walls.
pub fn made_round(p: &Project, frame_out: i64) -> Made {
    let d = wall_data();
    let none = WallsSaid {
        outer: None,
        inner: None,
        insulation: None,
        gap_mm: None,
        facing: None,
        source: Source::Assumption {
            reason: String::new(),
        },
    };
    let s = &p.design_settings;
    let said = s.wall_layers.as_ref().unwrap_or(&none);
    let mut taken = BTreeSet::new();
    let usual = s.walls.unwrap_or(d.types[0].material);
    let kind = |c: &Option<CoreSaid>| c.as_ref().map_or(usual, |c| c.of);
    match (s.walls, &said.outer, &said.inner) {
        (None, None, _) => taken.insert(Taken::Walls),
        (None, Some(_), None) => taken.insert(Taken::Inner),
        _ => false,
    };
    let thick = |c: &Option<CoreSaid>, at: usize| {
        let said = c.as_ref().and_then(|c| c.thickness_mm).map(|t| t.0);
        let of = &d.materials[&kind(c)];
        (said, of.usual_mm.unwrap_or(d.types[at].thickness_mm))
    };
    let (outer_said, outer_usual) = thick(&said.outer, 0);
    if outer_said.is_none() && said.outer.is_some() {
        taken.insert(Taken::OuterThickness);
    }
    let mut outer = vec![core(kind(&said.outer), outer_said.unwrap_or(outer_usual))];
    let (inner_said, inner_usual) = thick(&said.inner, 1);
    let mut inner = core(kind(&said.inner), inner_said.unwrap_or(inner_usual));
    // What nobody has spoken of is just masonry.
    if s.walls.is_none() {
        for (l, said) in [(&mut outer[0], &said.outer), (&mut inner, &said.inner)] {
            if said.is_none() {
                l.name = part_name("unsaid").to_string();
            }
        }
    }
    let covered = said.insulation.is_some() || said.facing.is_some();
    let core_out = covered.then(|| core_out(outer[0].mm));
    // How far the frame sticks out of the core.
    let bare = frame_out - core_out.unwrap_or_default();
    let mut over_columns = None;
    if let Some(i) = &said.insulation {
        let snow = p.site.snow.as_ref();
        let snow = snow.is_some_and(|s| s.value.ground_kpa.0 > 0.0);
        let l = insulation(i, snow, outer[0].mm, &mut taken);
        over_columns = Some(l.mm - bare);
        outer.push(l);
    }
    let mut held = None;
    if let Some(f) = &said.facing {
        let of = &d.facings[&f.of];
        let gap = match (&of.gap, said.gap_mm) {
            (None, _) => 0,
            (Some(_), Some(g)) => g.0,
            (Some(g), None) => {
                taken.insert(Taken::Gap);
                g.mm
            }
        };
        // The air is measured from the columns where they come through the insulation.
        let gap_said = gap;
        let gap = match gap {
            0 => 0,
            g => g + (-over_columns.unwrap_or(-bare)).max(0),
        };
        if gap > 0 {
            outer.push(Layer {
                of: Some(LayerOf::Air),
                key: "air",
                name: part_name("air").to_string(),
                product: false,
                mm: gap,
                kind: None,
                density_kg_m3: 0.0,
                lambda_w_mk: 0.0,
                stands: false,
            });
        }
        let mm = f.thickness_mm.map(|t| t.0).unwrap_or_else(|| {
            taken.insert(Taken::FacingThickness);
            of.mm
        });
        held = of.frame.map(|usual| {
            let kind = f.frame.unwrap_or(usual);
            let frame = &d.frames[&kind];
            let wool = outer.iter().find(|l| l.of == Some(LayerOf::Insulation));
            // Blocks full of air do not hold anchors that carry a facade; battens are light and
            // stand close.
            let light = [Masonry::Aac, Masonry::HollowBlock].map(Masonry::as_str);
            let on_beams = light.contains(&outer[0].key) && !frame.brackets_mm.is_empty();
            let from_core: i64 = outer[1..].iter().map(|l| l.mm).sum();
            let back = match on_beams {
                true => core_out.unwrap_or_default() - crate::facade::beams_out(p),
                false => 0,
            };
            let reach_mm = from_core + back;
            let columns = Some(from_core - bare).filter(|r| *r < reach_mm);
            Held {
                of: kind,
                kg_m2: frame.kg_m2,
                on_beams,
                reach_mm,
                from_columns_mm: columns.filter(|_| !frame.brackets_mm.is_empty()),
                room_mm: gap_said - wool.map_or(0, |_| d.brackets.free_mm),
                heat_w_m2k: by_brackets(frame, wool.map_or(0, |l| l.mm), outer[0].lambda_w_mk),
            }
        });
        // The frame weighs on the wall with the facing.
        let own = f.kg_m2.map(|v| v.0).or(of.kg_m2);
        let by_area = match held {
            Some(h) => Some(own.unwrap_or(of.density_kg_m3 * mm as f64 / 1000.0) + h.kg_m2),
            None => own,
        };
        outer.push(Layer {
            of: Some(LayerOf::Facing),
            key: f.of.as_str(),
            name: part_name(&format!("facing_{}", f.of.as_str())).to_string(),
            product: false,
            mm,
            kind: Some(MaterialKind::Facing),
            density_kg_m3: by_area.map_or(of.density_kg_m3, |kg| kg * 1000.0 / mm as f64),
            lambda_w_mk: of.lambda_w_mk,
            stands: of.stands == "self",
        });
    }
    Made {
        outer,
        inner,
        core_out,
        over_columns,
        held,
        taken,
    }
}

/// How much heat the layers of an outside wall let through, W/(m² K): one after another, the air
/// on both sides (SP 50.13330: 8.7 inside and 23 outside). Behind a facing with air under it only
/// what is before the air counts, with 10.8 on its face.
fn layers_u_w_m2k(outer: &[Layer]) -> f64 {
    const INSIDE: f64 = 8.7;
    let mut r = 1.0 / INSIDE;
    for l in outer {
        if l.of == Some(LayerOf::Air) {
            return 1.0 / (r + 1.0 / 10.8);
        }
        r += l.mm as f64 / 1000.0 / l.lambda_w_mk;
    }
    1.0 / (r + 1.0 / 23.0)
}

/// Whether `m` is the material of `l`.
fn is_of(m: &Material, l: &Layer) -> bool {
    Some(m.kind) == l.kind
        && m.grade == l.name
        && m.density_kg_m3.0 == l.density_kg_m3
        && m.norm_class == class(l)
}

fn class(l: &Layer) -> &'static str {
    match l.kind {
        Some(MaterialKind::Masonry) => "masonry",
        _ => l.key,
    }
}

/// The materials of the walls and the type of the outside walls and of the partitions, by what
/// the library has of them.
struct Shelf<'a> {
    materials: &'a mut Vec<Material>,
    next: &'a mut u64,
    origin: Option<Origin>,
    /// Whether a layer says how it keeps the heat: only where the user has spoken of layers.
    heat: bool,
}

impl Shelf<'_> {
    fn material(&mut self, l: &Layer) -> Option<MatId> {
        let kind = l.kind?;
        let heat = self.heat.then_some(Real(l.lambda_w_mk));
        let had = self.materials.iter_mut().find(|m| is_of(m, l));
        if let Some(m) = had {
            m.lambda_w_mk = heat.or(m.lambda_w_mk);
            return Some(m.id.clone());
        }
        let id = MatId::new(*self.next);
        *self.next += 1;
        self.materials.push(Material {
            id: id.clone(),
            kind,
            grade: l.name.clone(),
            norm_class: class(l).into(),
            density_kg_m3: Real(l.density_kg_m3),
            lambda_w_mk: heat,
            origin: self.origin.clone(),
        });
        Some(id)
    }

    fn outer(&mut self, id: WtpId, made: &Made) -> Option<WallType> {
        let (core, rest) = made.outer.split_first()?;
        let material = self.material(core)?;
        let mut outside = Vec::new();
        for l in rest {
            outside.push(WallLayer {
                of: l.of?,
                material: self.material(l),
                thickness_mm: Mm(l.mm),
                stands: l.stands,
            });
        }
        let mut ty = WallType {
            id,
            name: String::new(),
            thickness_mm: Mm(core.mm),
            material,
            infill_gap: false,
            core_out_mm: made.core_out.map(Mm),
            outside,
            u_w_m2k: None,
            origin: self.origin.clone(),
        };
        let all = core.mm + ty.outside_mm();
        ty.name = part_name("outer").replace("{t}", &all.to_string());
        if self.heat {
            let u = (made.u_w_m2k() * 1000.0).round() / 1000.0;
            let from = vec!["/lib/materials".into(), "/lib/wall_types".into()];
            ty.u_w_m2k = Some(Fact::new(Real(u), Source::Derived { from }));
        }
        Some(ty)
    }

    fn inner(&mut self, id: WtpId, l: &Layer) -> Option<WallType> {
        Some(WallType {
            id,
            name: part_name("inner").replace("{t}", &l.mm.to_string()),
            thickness_mm: Mm(l.mm),
            material: self.material(l)?,
            infill_gap: false,
            core_out_mm: None,
            outside: Vec::new(),
            u_w_m2k: None,
            origin: self.origin.clone(),
        })
    }
}

/// The materials and the two types of wall of a new plan of `p`, numbered from `mat` and `wtp` on:
/// the outside walls, then the partitions.
pub fn types(p: &Project, made: &Made, mat: u64, wtp: u64) -> (Vec<Material>, Vec<WallType>) {
    let (mut materials, mut next) = (Vec::new(), mat);
    let mut shelf = Shelf {
        materials: &mut materials,
        next: &mut next,
        origin: None,
        heat: p.design_settings.wall_layers.is_some(),
    };
    let outer = shelf.outer(WtpId::new(wtp), made);
    let inner = shelf.inner(WtpId::new(wtp + 1), &made.inner);
    (materials, [outer, inner].into_iter().flatten().collect())
}

/// The type of the parapets of the terraces on the roofs of a house (PR 5.7): concrete as the frame
/// is of, `concrete`. It is of one piece with the beam under it and has its bars in it, so it stands
/// over the beam and not over the core of the `outer` walls, which goes farther out; and all that
/// covers these goes on over it: the insulation, or the air, is so much thicker there. Where neither
/// is, the concrete itself comes out to the face of the core.
pub fn parapet(outer: &WallType, id: WtpId, concrete: MatId, origin: Option<Origin>) -> WallType {
    let mut thickness = crate::terrace::terrace_rules().parapet.thickness_mm;
    let mut outside = outer.outside.clone();
    let mut out = outer.faces()[1].round() as i64;
    let back = (out - wall_data().frame_half_mm.beam).max(0);
    match outside.first_mut().filter(|l| l.of != LayerOf::Facing) {
        Some(l) => {
            l.thickness_mm.0 += back;
            out -= back;
        }
        None => thickness += back,
    }
    let mut ty = WallType {
        id,
        name: String::new(),
        thickness_mm: Mm(thickness),
        material: concrete,
        infill_gap: false,
        core_out_mm: Some(Mm(out)),
        outside,
        u_w_m2k: None,
        origin,
    };
    let all = thickness + ty.outside_mm();
    ty.name = part_name("parapet").replace("{t}", &all.to_string());
    ty
}

/// Makes the walls of the plan of `p` as `made` has them: its outside walls all of one type, what
/// covers them on its parapets too, and its partitions too where the user has said what those are.
/// Types and materials keep their numbers, and what no wall is of any more goes. Without a plan
/// there is nothing to change yet.
pub fn lay(p: &mut Project, made: &Made, origin: &Origin) {
    let guards = p.arch.walls.iter();
    let guards = guards.filter(|w| crate::terrace::parapet_of(p, w).is_some());
    let guards: BTreeSet<crate::WalId> = guards.map(|w| w.id.clone()).collect();
    let of = |external: bool| -> BTreeSet<WtpId> {
        let walls = p.arch.walls.iter().filter(|w| !guards.contains(&w.id));
        let walls = walls.filter(|w| w.external == external);
        walls.map(|w| w.wall_type.clone()).collect()
    };
    let (outer, inner) = (of(true), of(false));
    if outer.is_empty() {
        return;
    }
    let said_inner = p.design_settings.wall_layers.as_ref();
    let said_inner = said_inner.is_some_and(|s| s.inner.is_some());
    let next = |p: &Project, prefix: &str| p.meta.next_id.get(prefix).copied().unwrap_or(1).max(1);
    let (mut mat, mut wtp) = (next(p, "mat"), next(p, "wtp"));
    // A type the partitions have too stays theirs.
    let by_number = |a: &&WtpId, b: &&WtpId| a.number().cmp(&b.number());
    let own = outer
        .iter()
        .filter(|id| !inner.contains(*id))
        .min_by(by_number);
    let outer_id = own.cloned().unwrap_or_else(|| {
        wtp += 1;
        WtpId::new(wtp - 1)
    });
    let inner_id = inner.iter().min_by(by_number).cloned();
    let mut shelf = Shelf {
        materials: &mut p.lib.materials,
        next: &mut mat,
        origin: Some(origin.clone()),
        heat: true,
    };
    let mut fresh: Vec<WallType> = shelf.outer(outer_id.clone(), made).into_iter().collect();
    if let Some(id) = inner_id.filter(|_| said_inner) {
        fresh.extend(shelf.inner(id, &made.inner));
    }
    if let Some(outer) = fresh.first().cloned() {
        let on = |w: &&crate::Wall| guards.contains(&w.id);
        let ids: BTreeSet<WtpId> = p
            .arch
            .walls
            .iter()
            .filter(on)
            .map(|w| w.wall_type.clone())
            .collect();
        for id in ids {
            let had = p.lib.wall_types.iter().find(|t| t.id == id);
            if let Some(material) = had.map(|t| t.material.clone()) {
                fresh.push(parapet(&outer, id, material, Some(origin.clone())));
            }
        }
    }
    for w in &mut p.arch.walls {
        if guards.contains(&w.id) {
            continue;
        }
        if w.external {
            w.wall_type = outer_id.clone();
        } else if let (true, Some(ty)) = (said_inner, fresh.get(1)) {
            w.wall_type = ty.id.clone();
        }
    }
    for mut f in fresh {
        match p.lib.wall_types.iter_mut().find(|t| t.id == f.id) {
            Some(t) => {
                // The same wall was made by the operation that made it.
                let had = std::mem::replace(&mut f.origin, t.origin.clone());
                if f != *t {
                    f.origin = had;
                    *t = f;
                }
            }
            None => p.lib.wall_types.push(f),
        }
    }
    let used: BTreeSet<&WtpId> = p.arch.walls.iter().map(|w| &w.wall_type).collect();
    p.lib.wall_types.retain(|t| used.contains(&t.id));
    let mut held: BTreeSet<MatId> = BTreeSet::new();
    for t in &p.lib.wall_types {
        held.insert(t.material.clone());
        held.extend(t.outside.iter().filter_map(|l| l.material.clone()));
    }
    let of_walls = |m: &Material| !matches!(m.kind, MaterialKind::Concrete | MaterialKind::Rebar);
    p.lib
        .materials
        .retain(|m| !of_walls(m) || held.contains(&m.id));
    p.meta.next_id.insert("mat".into(), mat);
    p.meta.next_id.insert("wtp".into(), wtp);
    p.normalize();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One bracket of a facade by the tables of the Russian code of practice SP 230.1325800, W/K:
    /// through 100 and 150 mm of insulation, on a wall that conducts 0.2, 0.6 and 1.8 W/(m K).
    #[test]
    fn what_goes_out_by_a_bracket() {
        let of = [
            (
                FrameOf::Aluminium,
                [[0.042, 0.064, 0.080], [0.039, 0.054, 0.064]],
            ),
            (
                FrameOf::Steel,
                [[0.017, 0.026, 0.031], [0.015, 0.021, 0.024]],
            ),
        ];
        for (metal, by_wool) in of {
            let f = &wall_data().frames[&metal];
            for (mm, by_wall) in [100, 150].into_iter().zip(by_wool) {
                for (lambda, table) in [0.2, 0.6, 1.8].into_iter().zip(by_wall) {
                    let one = by_brackets(f, mm, lambda) / f.per_m2;
                    let apart = (one / table - 1.0).abs();
                    assert!(apart < 0.14, "{metal:?} {mm} {lambda}: {one} {table}");
                }
            }
        }
        // Without insulation there is nothing for them to go through.
        let f = &wall_data().frames[&FrameOf::Aluminium];
        assert_eq!(by_brackets(f, 0, 2.04), 0.0);
    }

    /// A bracket holds its facing as far from the wall as its maker says: NVELOPE NH3 of aluminium
    /// 75, 90, 150, 210 and 300 mm long, AXR2 of stainless steel 90, 180 and 300 mm long.
    #[test]
    fn brackets_reach_as_far_as_their_makers_say() {
        let held = |of: FrameOf| Held {
            of,
            kg_m2: 5.0,
            on_beams: false,
            reach_mm: 0,
            from_columns_mm: None,
            room_mm: 80,
            heat_w_m2k: 0.0,
        };
        let of = [
            (FrameOf::Aluminium, 75, [77, 117]),
            (FrameOf::Aluminium, 90, [92, 132]),
            (FrameOf::Aluminium, 150, [152, 192]),
            (FrameOf::Aluminium, 210, [212, 252]),
            (FrameOf::Aluminium, 300, [302, 342]),
            (FrameOf::Stainless, 90, [93, 123]),
            (FrameOf::Stainless, 180, [183, 213]),
            (FrameOf::Stainless, 300, [303, 333]),
        ];
        for (metal, long, [least, most]) in of {
            let h = held(metal);
            assert_eq!(h.rail_mm(), Some(60));
            let does = |reach: i64| {
                let b = h.bracket(60, reach).unwrap();
                (b.least_mm..=b.most_mm).contains(&long)
            };
            // What the program says will do does by the maker too, but for 7 mm at the far end,
            // where a rail 60 mm deep is still 20 mm in its bracket.
            let ours: Vec<i64> = (least - 10..=most + 10).filter(|r| does(*r)).collect();
            let (first, last) = (ours[0], ours[ours.len() - 1]);
            assert!(
                first >= least && last <= most + 7,
                "{metal:?} {long}: {first} {last}"
            );
        }
        // The air behind a facing leaves room for a rail with 20 mm before the wool, or for none.
        let mut h = held(FrameOf::Steel);
        let deep = [80, 60, 59, 40, 39].map(|room| {
            h.room_mm = room;
            h.rail_mm()
        });
        assert_eq!(deep, [Some(60), Some(60), Some(40), Some(40), None]);
        // A rail that lies on the wall itself, and a frame of battens.
        assert_eq!(h.bracket(40, 40), None);
        assert_eq!(held(FrameOf::Wood).rail_mm(), None);
        // Farther than brackets are made: how long they would have to be.
        let far = held(FrameOf::Steel).bracket(60, 320).unwrap();
        assert_eq!((far.least_mm, far.most_mm, far.take_mm), (280, 317, None));
    }

    /// Every facing has a frame or stands, and what hangs on a frame has air behind it: the rails
    /// are in it. The usual sizes are among those there are.
    #[test]
    fn the_data_hold_together() {
        let d = wall_data();
        for (of, f) in &d.facings {
            assert_eq!(
                f.frame.is_some(),
                f.stands == "core" && f.gap.is_some(),
                "{of:?}"
            );
            assert!((f.least_mm..=f.most_mm).contains(&f.mm), "{of:?}");
            if let Some(g) = &f.gap {
                let usual = g.least_mm..=d.gap_mm.most;
                assert!(
                    d.gap_mm.least <= g.least_mm && usual.contains(&g.mm),
                    "{of:?}"
                );
                // The usual air has room for a rail that stays off the insulation.
                let b = &d.brackets;
                let rails = f
                    .frame
                    .is_some_and(|of| !d.frames[&of].brackets_mm.is_empty());
                assert!(!rails || g.mm >= b.rails_mm[0] + b.free_mm, "{of:?}");
            }
        }
        for (of, f) in &d.frames {
            assert!(f.brackets_mm.is_sorted(), "{of:?}");
        }
        assert!(d.brackets.rails_mm.is_sorted());
        for (of, m) in &d.materials {
            let known = m
                .made_mm
                .iter()
                .all(|t| (m.least_mm..=m.most_mm).contains(t));
            let usual = m.usual_mm.is_none_or(|t| m.made_mm.contains(&t));
            assert!(known && usual, "{of:?}");
        }
        for (of, i) in &d.insulation {
            let all = d.insulation_mm.least..=d.insulation_mm.most;
            assert!(i.made_mm.iter().all(|t| all.contains(t)), "{of:?}");
            assert!(i.made_mm.is_sorted(), "{of:?}");
        }
    }
}
