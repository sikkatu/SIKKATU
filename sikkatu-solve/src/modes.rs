// SPDX-License-Identifier: AGPL-3.0-or-later
//! How a structure sways by itself when nothing pushes it: its forms of free vibration, the
//! slowest first (PR 6.1).
//!
//! In a form every joint swings to and fro with one frequency, and what the structure pushes
//! back with moves the masses: `K x = w² M x`, `K` the stiffness, `M` the masses at the joints,
//! `w = 2 pi f`. The masses are points in the joints: they have no turn of their own.
//!
//! * The method is that of Lanczos on `M½ K⁻¹ M½`, whose largest values are `1/w²` of the slowest
//!   forms. It lives where the masses are, so the turns of the joints, which have none, do not
//!   disturb it. Each step costs one solution of the equations the statics has already
//!   factored ([`crate::factor`]). Every new vector is made square to all before it, twice.
//! * One start finds one form of each frequency. A house as long as it is wide has two of one
//!   frequency, and a start may be nearly square to a form. So the forms are counted: `K - s M`
//!   has as many of its own values below zero as there are forms slower than `s`
//!   ([`crate::factor::below_zero`]). Where some are missing, another start square to all that
//!   are known finds them.
//! * Forms are never cut off in the middle of a group of one frequency.
//! * Forms of one frequency may be mixed in any way. Here the first of them is the one that takes
//!   all the mass the group moves along X, the next one all of the rest along Y, then up.
//! * A form is as good with the other sign: its largest shift is above zero here.
//!
//! Only sums, products, quotients and square roots are used, in one order, and the starts come
//! from whole numbers: the same bits on every machine.

use crate::factor::Loose;
use crate::scheme::FREE;
use crate::statics::{Shift, Structure};

/// A form of free vibration.
#[derive(Clone, Debug)]
pub struct Form {
    /// The square of `2 pi f`, 1/s² (the masses in tonnes, the forces in newtons).
    pub square: f64,
    /// How the joints move in it: so far that the squares of their shifts times their masses add
    /// up to one, t^-1/2.
    pub shifts: Vec<Shift>,
}

impl Form {
    /// Its frequency, Hz.
    pub fn hz(&self) -> f64 {
        self.square.sqrt() / (2.0 * std::f64::consts::PI)
    }
}

/// The slowest forms of a structure, the slowest first.
#[derive(Clone, Debug)]
pub struct Forms {
    pub forms: Vec<Form>,
    /// Whether the structure has no more of them.
    pub all: bool,
    /// Slower ones than the last of these that were counted and not found: none, unless the
    /// search has failed.
    pub missed: usize,
}

impl Forms {
    /// The mass that all of them move together along an axis, t.
    pub fn moved(&self, mass: &[f64], axis: usize) -> f64 {
        let takes = |f: &Form| -> f64 { f.shifts.iter().zip(mass).map(|(s, m)| s[axis] * m).sum() };
        self.forms.iter().map(takes).map(|g| g * g).sum()
    }
}

/// Nothing that can move has a mass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoMass;

/// How much of `1/w²` the error of a form may be.
const EXACT: f64 = 1e-11;
/// Two `w²` as near as this, by their share, are one frequency.
const SAME: f64 = 1e-6;
/// Between the last form given and the next one there is a gap of at least this share: there the
/// forms are counted.
const GAP: f64 = 1e-4;
/// The forms looked for beyond those asked for: the next one is needed to see the gap.
const BEYOND: usize = 4;
/// The most starts, the most steps of one, and the most turns for a number of its matrix.
const STARTS: usize = 12;
const STEPS: usize = 400;
const TURNS: usize = 40;

impl Structure<'_> {
    /// The `count` slowest forms with the masses `mass` at the joints, t, or a few more so that
    /// none of one frequency with the last is left out; all there are where there are fewer.
    pub fn forms(&self, mass: &[f64], count: usize) -> Result<Forms, NoMass> {
        let body = Body::new(self, mass);
        let all = body.at.len();
        if all == 0 {
            return Err(NoMass);
        }
        let mut known: Vec<Own> = Vec::new();
        let mut want = (count + BEYOND).min(all);
        // Until they are counted one of them may be missing.
        let mut missed = 1;
        for start in 0..STARTS {
            let more = body.grow(&known, want.saturating_sub(known.len()).max(1), start);
            known.extend(more);
            known.sort_by(|a, b| b.value.total_cmp(&a.value));
            let Some((n, under)) = cut(&known, count.min(all), all) else {
                // The group goes on beyond what is known.
                want = (known.len() + BEYOND).min(all);
                missed = 1;
                continue;
            };
            missed = body.slower(under).abs_diff(n);
            if missed == 0 {
                known.truncate(n);
                break;
            }
            // As many more as are missing.
            want = (known.len() + missed).min(all);
        }
        Ok(Forms {
            all: known.len() == all,
            missed,
            forms: body.forms(known, mass),
        })
    }
}

/// One of the largest own values of `M½ K⁻¹ M½`, `1/w²`, and its vector of length one.
struct Own {
    value: f64,
    y: Vec<f64>,
}

/// How many of the first forms to give, `count` or more, and a `w²` between the last of them and
/// the next one, or beyond the last one of `all`; none when the next one is not known.
fn cut(known: &[Own], count: usize, all: usize) -> Option<(usize, f64)> {
    let square = |i: usize| 1.0 / known[i].value;
    let mut n = count;
    while n < known.len() {
        let (last, next) = (square(n - 1), square(n));
        if next - last >= GAP * next {
            return Some((n, last + (next - last) / 2.0));
        }
        n += 1;
    }
    (known.len() == all).then(|| (all, square(all - 1) * 2.0))
}

/// The masses of a structure and its answer to them.
struct Body<'a> {
    structure: &'a Structure<'a>,
    mass: &'a [f64],
    /// The freedoms that have a mass: the joint, which of its shifts, the root of the mass.
    at: Vec<(usize, usize, f64)>,
}

impl<'a> Body<'a> {
    fn new(structure: &'a Structure<'a>, mass: &'a [f64]) -> Body<'a> {
        let free = |j: usize, c: usize| structure.number(j, c).is_some();
        let heavy = mass.iter().enumerate().filter(|(_, m)| **m > 0.0);
        let at = heavy.flat_map(|(j, m)| {
            let root = m.sqrt();
            (0..3)
                .filter(move |c| free(j, *c))
                .map(move |c| (j, c, root))
        });
        Body {
            at: at.collect(),
            structure,
            mass,
        }
    }

    /// How the joints move under the forces `M½ y`: `K⁻¹ M½ y`.
    fn moves(&self, y: &[f64]) -> Vec<Shift> {
        let mut loads = vec![[0.0; FREE]; self.mass.len()];
        for ((j, c, root), y) in self.at.iter().zip(y) {
            loads[*j][*c] = root * y;
        }
        self.structure.answer(&loads)
    }

    /// `M½ K⁻¹ M½ y`.
    fn image(&self, y: &[f64]) -> Vec<f64> {
        let shifts = self.moves(y);
        let of = |(j, c, root): &(usize, usize, f64)| root * shifts[*j][*c];
        self.at.iter().map(of).collect()
    }

    /// How many forms are slower than `square`. Where that is one of them itself, a little less.
    fn slower(&self, square: f64) -> usize {
        let mut under = square;
        for _ in 0..STARTS {
            let less: Vec<f64> = self.mass.iter().map(|m| m * under).collect();
            match self.structure.below_zero(&less) {
                Ok(n) => return n,
                Err(Loose { .. }) => under *= 1.0 - GAP / 16.0,
            }
        }
        0
    }

    /// The steps of Lanczos from one start square to all of `known`: at least the first `want` of
    /// the largest own values there, or all there are.
    fn grow(&self, known: &[Own], want: usize, start: usize) -> Vec<Own> {
        let n = self.at.len();
        let room = n - known.len().min(n);
        let square_to = |w: &mut [f64], mine: &[Vec<f64>]| {
            for _ in 0..2 {
                for q in known.iter().map(|k| &k.y).chain(mine) {
                    let part = product(w, q);
                    take(w, q, part);
                }
            }
        };
        let mut mine: Vec<Vec<f64>> = Vec::new();
        let (mut along, mut across): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
        // Once through the structure: what it hardly answers to is small then.
        let mut w = self.image(&noise(n, start));
        square_to(&mut w, &mine);
        let mut size = length(&w);
        let mut values = Values::default();
        let mut held = 0;
        let most = room.min(STEPS);
        while mine.len() < most && size > 0.0 {
            let q: Vec<f64> = w.iter().map(|v| v / size).collect();
            mine.push(q);
            let last = &mine[mine.len() - 1];
            w = self.image(last);
            along.push(product(&w, last));
            square_to(&mut w, &mine);
            size = length(&w);
            // Nothing is left that the steps have not been through.
            let whole = along.iter().fold(0.0f64, |m, v| m.max(*v));
            if size <= whole * f64::EPSILON * 16.0 || mine.len() == room {
                size = 0.0;
            }
            let steps = mine.len();
            let look = size == 0.0 || steps == most || (steps >= want && steps.is_multiple_of(4));
            if look {
                values = Values::of(&along, &across);
                let good = |i: &usize| size * values.last[*i].abs() <= EXACT * values.at[*i];
                held = (0..steps).take_while(good).count();
                if held >= want.min(steps) {
                    break;
                }
            }
            across.push(size);
        }
        self.vectors(&mine, &values, held)
    }

    fn vectors(&self, mine: &[Vec<f64>], values: &Values, count: usize) -> Vec<Own> {
        let one = |i: usize| {
            let mut y = vec![0.0; self.at.len()];
            for (q, share) in mine.iter().zip(&values.vectors) {
                for (y, q) in y.iter_mut().zip(q) {
                    *y += share[i] * q;
                }
            }
            let size = length(&y);
            y.iter_mut().for_each(|v| *v /= size);
            Own {
                value: values.at[i],
                y,
            }
        };
        (0..count).map(one).collect()
    }

    /// The forms of the own values.
    fn forms(&self, known: Vec<Own>, mass: &[f64]) -> Vec<Form> {
        let mut out: Vec<Form> = known
            .iter()
            .map(|k| {
                // Through the structure once more: the turns of the joints come with it.
                let mut shifts = self.moves(&k.y);
                let size = moved(&shifts, &shifts, mass).sqrt();
                shifts.iter_mut().flatten().for_each(|v| *v /= size);
                Form {
                    square: 1.0 / k.value,
                    shifts,
                }
            })
            .collect();
        let mut from = 0;
        while from < out.len() {
            let mut to = from + 1;
            while to < out.len() && out[to].square - out[to - 1].square <= SAME * out[to].square {
                to += 1;
            }
            along_the_axes(&mut out[from..to], mass);
            from = to;
        }
        out.iter_mut().for_each(upright);
        out
    }
}

/// The sum of the masses times what two forms move them by.
fn moved(a: &[Shift], b: &[Shift], mass: &[f64]) -> f64 {
    let one = |((a, b), m): ((&Shift, &Shift), &f64)| m * (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]);
    a.iter().zip(b).zip(mass).map(one).sum()
}

/// Mixes forms of one frequency so that the first takes all the mass they move along X, the next
/// one all that is left along Y, the third up.
fn along_the_axes(forms: &mut [Form], mass: &[f64]) {
    let mut first = 0;
    for axis in 0..3 {
        let forms = &mut forms[first..];
        if forms.len() < 2 {
            return;
        }
        let takes = |f: &Form| -> f64 { f.shifts.iter().zip(mass).map(|(s, m)| s[axis] * m).sum() };
        let parts: Vec<f64> = forms.iter().map(takes).collect();
        let size = length(&parts);
        let all: f64 = mass.iter().sum();
        if size * size <= SAME * all {
            continue;
        }
        // A mirror that turns their parts into one alone, the first.
        let mut mirror = parts;
        mirror[0] += if mirror[0] < 0.0 { -size } else { size };
        let square = product(&mirror, &mirror);
        for j in 0..mass.len() {
            for c in 0..FREE {
                let row: f64 = forms
                    .iter()
                    .zip(&mirror)
                    .map(|(f, m)| f.shifts[j][c] * m)
                    .sum();
                for (f, m) in forms.iter_mut().zip(&mirror) {
                    f.shifts[j][c] -= 2.0 * row / square * m;
                }
            }
        }
        first += 1;
    }
}

/// Gives a form the sign that puts its largest shift above zero: of as large ones the first.
fn upright(form: &mut Form) {
    let shifts = || form.shifts.iter().flat_map(|s| &s[..3]);
    let most = shifts().fold(0.0f64, |m, v| m.max(v.abs()));
    let first = shifts().find(|v| v.abs() >= most * (1.0 - SAME));
    if first.is_some_and(|v| *v < 0.0) {
        form.shifts.iter_mut().flatten().for_each(|v| *v = -*v);
    }
}

fn product(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn length(a: &[f64]) -> f64 {
    product(a, a).sqrt()
}

fn take(from: &mut [f64], what: &[f64], times: f64) {
    for (v, q) in from.iter_mut().zip(what) {
        *v -= times * q;
    }
}

/// Numbers from -1 to 1 without any order, others for every start.
fn noise(n: usize, start: usize) -> Vec<f64> {
    let mut state = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(start as u64 + 1);
    let mut next = || {
        // The steps of the generator SplitMix64.
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 12) as f64 / (1u64 << 51) as f64 - 1.0
    };
    (0..n).map(|_| next()).collect()
}

/// The own values of a symmetric matrix with numbers on its diagonal and beside it alone, the
/// largest first.
#[derive(Default)]
struct Values {
    at: Vec<f64>,
    /// By the rows of the matrix, then by its own values.
    vectors: Vec<Vec<f64>>,
    /// The last of these rows: beyond all bounds where the turns have not settled.
    last: Vec<f64>,
}

impl Values {
    /// By turns of two rows and two columns at a time: the shift of Wilkinson, from the last
    /// number up.
    fn of(along: &[f64], across: &[f64]) -> Values {
        let n = along.len();
        let mut d = along.to_vec();
        let mut e: Vec<f64> = across.iter().take(n.saturating_sub(1)).copied().collect();
        e.push(0.0);
        // Rows of `turned` are own vectors in the making.
        let mut turned = vec![vec![0.0; n]; n];
        for (i, row) in turned.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        let mut end = n;
        // Two or three turns a number are enough.
        let mut left = TURNS * n;
        while end > 1 && left > 0 {
            let small = |i: usize, d: &[f64], e: &[f64]| {
                e[i].abs() <= f64::EPSILON * (d[i].abs() + d[i + 1].abs())
            };
            if small(end - 2, &d, &e) {
                e[end - 2] = 0.0;
                end -= 1;
                continue;
            }
            left -= 1;
            // The part of the matrix that hangs together with the last number.
            let mut from = end - 2;
            while from > 0 && !small(from - 1, &d, &e) {
                from -= 1;
            }
            let half = (d[end - 2] - d[end - 1]) / 2.0;
            let beside = e[end - 2];
            let far = (half * half + beside * beside).sqrt();
            let shift = d[end - 1] - beside * beside / (half + if half < 0.0 { -far } else { far });
            let (mut x, mut z) = (d[from] - shift, e[from]);
            for k in from..end - 1 {
                let r = (x * x + z * z).sqrt();
                let (c, s) = if r == 0.0 { (1.0, 0.0) } else { (x / r, z / r) };
                if k > from {
                    e[k - 1] = r;
                }
                let (a, b, g) = (d[k], d[k + 1], e[k]);
                d[k] = c * c * a + 2.0 * c * s * g + s * s * b;
                d[k + 1] = s * s * a - 2.0 * c * s * g + c * c * b;
                e[k] = c * s * (b - a) + (c * c - s * s) * g;
                if k + 2 < end {
                    x = e[k];
                    z = s * e[k + 1];
                    e[k + 1] *= c;
                }
                let (one, two) = turned.split_at_mut(k + 1);
                for (p, q) in one[k].iter_mut().zip(two[0].iter_mut()) {
                    (*p, *q) = (c * *p + s * *q, c * *q - s * *p);
                }
            }
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| d[*b].total_cmp(&d[*a]).then(a.cmp(b)));
        let row = |r: usize| order.iter().map(|i| turned[*i][r]).collect::<Vec<f64>>();
        Values {
            at: order.iter().map(|i| d[*i]).collect(),
            last: match end {
                0 => Vec::new(),
                1 => row(n - 1),
                _ => vec![f64::INFINITY; n],
            },
            vectors: (0..n).map(row).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chain of `n` numbers 2 with -1 between them has the own values 2 - 2 cos(k pi/(n+1)).
    #[test]
    fn the_own_values_of_a_chain() {
        let n = 40;
        let v = Values::of(&vec![2.0; n], &vec![-1.0; n - 1]);
        for (k, got) in v.at.iter().enumerate() {
            let turn = std::f64::consts::PI * (n - k) as f64 / (n + 1) as f64;
            let want = 2.0 - 2.0 * libm::cos(turn);
            assert!((got - want).abs() < 1e-13, "{k}: {got} {want}");
        }
        // Each vector is one of them: the matrix times it is it times the value.
        for i in 0..n {
            let at = |r: usize| v.vectors[r][i];
            for r in 0..n {
                let before = if r > 0 { at(r - 1) } else { 0.0 };
                let after = if r + 1 < n { at(r + 1) } else { 0.0 };
                let left = 2.0 * at(r) - before - after - v.at[i] * at(r);
                assert!(left.abs() < 1e-13, "{i}, {r}: {left}");
            }
        }
        assert_eq!(v.last, v.vectors[n - 1]);
    }

    #[test]
    fn numbers_alone_stand_in_their_order() {
        let v = Values::of(&[1.0, 5.0, 3.0], &[0.0, 0.0]);
        assert_eq!(v.at, [5.0, 3.0, 1.0]);
        assert_eq!(Values::of(&[7.0], &[]).at, [7.0]);
    }

    /// What is no number does not hold the search up, and nothing is taken for an own value then.
    #[test]
    fn what_does_not_settle_is_not_taken() {
        let v = Values::of(&[f64::NAN, 1.0, 2.0], &[1.0, 1.0]);
        assert!(v.last.len() == 3 && v.last.iter().all(|x| x.is_infinite()));
    }

    #[test]
    fn noise_is_the_same_everywhere_and_has_no_order() {
        let a = noise(1000, 0);
        assert_eq!(a, noise(1000, 0));
        assert_ne!(a, noise(1000, 1));
        assert!(a.iter().all(|v| (-1.0..1.0).contains(v)));
        assert!((a.iter().sum::<f64>() / 1000.0).abs() < 0.05);
    }
}
