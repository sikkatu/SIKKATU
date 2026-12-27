// SPDX-License-Identifier: AGPL-3.0-or-later
//! The cycle of design (PR 5.3): a house is analysed and its bars are chosen; where a part has
//! no room for the bars it needs, or a check finds it too weak, it is made larger, and the whole
//! house is reckoned anew, until nothing is found.
//!
//! What a house is and how it is reckoned stays outside ([`Trials`]); here is the way from one
//! try to the next ([`cycle`]):
//!
//! * a try that does not pass has a few ways on, a column wider along X or along Y, a thicker
//!   slab or deeper beams under it: each is reckoned, and the one goes on that leaves the least
//!   wrong, then the fewest warnings, then the cheapest; one no bars were found for, whose
//!   other faults are not known, only where there are none but such;
//! * once a house passes nothing in it may be larger in vain: each size goes back as far as the
//!   house still passes and costs no more;
//! * it ends too after `most` tries, when the same is found for the fourth time, and when there
//!   is no way on.
//!
//! What a person has fixed stays as it is. When the cycle does not end because of it,
//! [`lacking`] finds which of the fixed sizes it is, letting them go one by one, and the least
//! size that is enough.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use sikkatu_model::lang;

/// By how many steps each size is larger than the rules make it.
pub type Grown<K> = BTreeMap<K, u32>;

/// A size a person has fixed, in a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    /// As the person has said it.
    Said,
    /// The program chooses it.
    Free,
    /// So many steps more than the person has said; a part with two sides may grow along
    /// either.
    More { side: usize, steps: u32 },
}

/// The sizes of one try.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sizes<K: Ord> {
    pub grown: Grown<K>,
    /// Those a person has fixed, in their order.
    pub held: Vec<Held>,
}

/// What a try comes to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Judged {
    /// There is no such house at all: worse than any that has something wrong.
    pub refused: bool,
    /// No bars were found for it, so what else is wrong with it is not known: worse than any
    /// with bars.
    pub bare: bool,
    /// What is wrong with the house, the code of a finding and its part; nothing when it
    /// passes.
    pub wrong: BTreeSet<(String, String)>,
    pub warnings: usize,
    /// What it costs, to choose between houses that are right.
    pub price: f64,
}

impl Judged {
    pub fn passes(&self) -> bool {
        !self.refused && self.wrong.is_empty()
    }

    fn better(&self, than: &Judged) -> bool {
        let key = |j: &Judged| (j.refused, j.bare, j.wrong.len(), j.warnings);
        let price = self.price.total_cmp(&than.price);
        key(self).cmp(&key(than)).then(price).is_lt()
    }
}

/// How a house is tried.
pub trait Trials: Sync {
    /// What may grow. The first of them are the first to go back.
    type Key: Ord + Clone + Send + Sync;
    /// The house of a try.
    type Made: Send;
    /// Why no try is made any more.
    type Stop: Send;

    fn judge(&self, sizes: &Sizes<Self::Key>) -> Result<(Judged, Self::Made), Self::Stop>;

    /// The ways on from a try that does not pass; none when nothing that is wrong can be
    /// mended by a size. `again` is how many times the same was found, this one among them.
    fn ways(
        &self,
        sizes: &Sizes<Self::Key>,
        judged: &Judged,
        made: &Self::Made,
        again: usize,
    ) -> Vec<Grown<Self::Key>>;

    /// How many tries may run at once.
    fn at_once(&self) -> usize {
        1
    }
}

/// Why the cycle ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    Converged,
    IterationLimit,
    /// The same is found again and again: larger sizes do not help.
    LoopDetected,
    /// Nothing that is wrong can be mended by a size that may grow.
    NoProposal,
}

/// One turn of the cycle.
#[derive(Clone, Debug)]
pub struct Turn<K: Ord> {
    pub sizes: Sizes<K>,
    pub judged: Judged,
    /// How many ways were tried to come here.
    pub ways: usize,
}

/// The way to a house and the house itself.
pub struct Cycle<T: Trials> {
    pub reason: Reason,
    pub turns: Vec<Turn<T::Key>>,
    /// The best house on the way: one that passes, its sizes no larger than they have to be,
    /// when there is any.
    pub sizes: Sizes<T::Key>,
    pub judged: Judged,
    pub made: T::Made,
}

/// The same finding so many times ends the cycle.
const AGAIN: usize = 4;
/// Smaller sizes may cost so many times as much: with less concrete there is more steel.
const NO_MORE: f64 = 1.01;

/// Several tries, some of them at once, in their order; the first stop there is.
#[allow(clippy::type_complexity)]
fn judged<T: Trials>(t: &T, of: &[Sizes<T::Key>]) -> Result<Vec<(Judged, T::Made)>, T::Stop> {
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<Result<(Judged, T::Made), T::Stop>>>> =
        of.iter().map(|_| Mutex::new(None)).collect();
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let (Some(sizes), Some(to)) = (of.get(i), out.get(i)) else {
            return;
        };
        let found = t.judge(sizes);
        if let Ok(mut to) = to.lock() {
            *to = Some(found);
        }
    };
    // The language of the texts is that of a thread.
    let language = lang::current();
    std::thread::scope(|s| {
        for _ in 1..t.at_once().min(of.len()) {
            s.spawn(|| lang::with(language, work));
        }
        work();
    });
    let found = out
        .into_iter()
        .filter_map(|m| m.into_inner().ok().flatten());
    found.collect()
}

/// The cycle from the sizes of the rules, with what a person has fixed as `held` says, in
/// `most` tries of a whole house.
pub fn cycle<T: Trials>(t: &T, held: Vec<Held>, most: usize) -> Result<Cycle<T>, T::Stop> {
    let mut sizes = Sizes {
        grown: Grown::new(),
        held,
    };
    let (mut now, mut made) = t.judge(&sizes)?;
    let mut turns = vec![Turn {
        sizes: sizes.clone(),
        judged: now.clone(),
        ways: 1,
    }];
    // What was tried, and whether it passed.
    let mut known: BTreeMap<Grown<T::Key>, bool> = BTreeMap::new();
    known.insert(sizes.grown.clone(), now.passes());
    // The best house so far, when it is not the last one.
    let mut best: Option<(Sizes<T::Key>, Judged, T::Made)> = None;
    let reason = loop {
        if now.passes() {
            break Reason::Converged;
        }
        let same = turns.iter().filter(|x| x.judged.wrong == now.wrong);
        let again = same.count();
        if again >= AGAIN {
            break Reason::LoopDetected;
        }
        if turns.len() >= most {
            break Reason::IterationLimit;
        }
        let ways: Vec<Sizes<T::Key>> = t
            .ways(&sizes, &now, &made, again)
            .into_iter()
            .map(|grown| Sizes {
                grown,
                held: sizes.held.clone(),
            })
            .collect();
        if ways.is_empty() {
            break Reason::NoProposal;
        }
        let tried = judged(t, &ways)?;
        for (w, (j, _)) in ways.iter().zip(&tried) {
            known.insert(w.grown.clone(), j.passes());
        }
        let n = ways.len();
        let of = ways.into_iter().zip(tried);
        let first = of.reduce(|a, b| if b.1 .0.better(&a.1 .0) { b } else { a });
        let Some((next, (judged, house))) = first else {
            break Reason::NoProposal;
        };
        turns.push(Turn {
            sizes: next.clone(),
            judged: judged.clone(),
            ways: n,
        });
        let was = (
            std::mem::replace(&mut sizes, next),
            std::mem::replace(&mut now, judged),
            std::mem::replace(&mut made, house),
        );
        if best.as_ref().is_none_or(|b| was.1.better(&b.1)) {
            best = Some(was);
        }
    };
    if reason != Reason::Converged {
        if let Some(b) = best.filter(|b| b.1.better(&now)) {
            (sizes, now, made) = b;
        }
        return Ok(Cycle {
            reason,
            turns,
            sizes,
            judged: now,
            made,
        });
    }
    // Nothing is larger in vain.
    for key in sizes.grown.clone().into_keys() {
        let (mut fails, mut passes) = (0, sizes.grown[&key]);
        while fails < passes {
            let steps = (fails + passes) / 2;
            let mut less = sizes.clone();
            match steps {
                0 => less.grown.remove(&key),
                _ => less.grown.insert(key.clone(), steps),
            };
            let right = match known.get(&less.grown) {
                Some(false) => false,
                _ => {
                    let (j, house) = t.judge(&less)?;
                    let right = j.passes() && j.price <= now.price * NO_MORE;
                    known.insert(less.grown.clone(), right);
                    if right {
                        (sizes, now, made) = (less, j, house);
                    }
                    right
                }
            };
            match right {
                true => passes = steps,
                false => fails = steps + 1,
            }
        }
    }
    if turns.last().is_some_and(|x| x.sizes != sizes) {
        turns.push(Turn {
            sizes: sizes.clone(),
            judged: now.clone(),
            ways: 0,
        });
    }
    Ok(Cycle {
        reason,
        turns,
        sizes,
        judged: now,
        made,
    })
}

/// A size a person has fixed that is too small.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lack {
    /// Which of the fixed sizes.
    pub of: usize,
    /// What is enough: so many steps more; what the program chooses where no number of steps
    /// helps.
    pub enough: Held,
}

/// Which of the sizes a person has fixed the cycle does not end for, and what is enough for each;
/// nothing when it does not end without them either. `room` says of each how many steps it may
/// grow along each of its sides. With them the house that has those sizes.
///
/// They are let go one by one, and the cheapest house tells whose size it is; where none alone
/// helps, all of them. Then the least number of steps is looked for with which the house still
/// passes, the others as large as that house has them; last the cycle has to end with the sizes
/// that were found.
#[allow(clippy::type_complexity)]
pub fn lacking<T: Trials>(
    t: &T,
    room: &[Vec<u32>],
    most: usize,
) -> Result<Option<(Vec<Lack>, Cycle<T>)>, T::Stop> {
    let said = vec![Held::Said; room.len()];
    let mut freed: Option<(Vec<usize>, Cycle<T>)> = None;
    for i in 0..room.len() {
        let mut held = said.clone();
        held[i] = Held::Free;
        let c = cycle(t, held, most)?;
        let cheaper = |f: &(Vec<usize>, Cycle<T>)| c.judged.price < f.1.judged.price;
        if c.reason == Reason::Converged && freed.as_ref().is_none_or(cheaper) {
            freed = Some((vec![i], c));
        }
    }
    if freed.is_none() && room.len() > 1 {
        let c = cycle(t, vec![Held::Free; room.len()], most)?;
        if c.reason == Reason::Converged {
            freed = Some(((0..room.len()).collect(), c));
        }
    }
    let Some((of, free)) = freed else {
        return Ok(None);
    };
    let mut sizes = free.sizes.clone();
    for &i in &of {
        // Beside the others it may be large enough as it is.
        if of.len() > 1 {
            let mut with = sizes.clone();
            with.held[i] = Held::Said;
            if t.judge(&with)?.0.passes() {
                sizes = with;
                continue;
            }
        }
        // Of several sides the one that needs the fewest steps.
        let mut least: Option<(u32, usize)> = None;
        for (side, top) in room[i].iter().enumerate() {
            let top = least.map_or(*top, |(steps, _)| (*top).min(steps.saturating_sub(1)));
            let passes = |steps: u32| {
                let mut with = sizes.clone();
                with.held[i] = Held::More { side, steps };
                t.judge(&with).map(|x| x.0.passes())
            };
            // Twice as far each time, then back to the least.
            let (mut fails, mut steps) = (0, 1.min(top));
            while steps > 0 && !passes(steps)? {
                fails = steps;
                steps = match steps == top {
                    true => 0,
                    false => (2 * steps).min(top),
                };
            }
            while steps > fails + 1 {
                let mid = (fails + steps) / 2;
                match passes(mid)? {
                    true => steps = mid,
                    false => fails = mid,
                }
            }
            if steps > 0 {
                least = Some((steps, side));
            }
        }
        sizes.held[i] = least.map_or(Held::Free, |(steps, side)| Held::More { side, steps });
    }
    // From the rules on, as it will be when the person takes these sizes.
    let mut last = cycle(t, sizes.held.clone(), most)?;
    if last.reason != Reason::Converged {
        of.iter().for_each(|i| sizes.held[*i] = Held::Free);
        last = free;
    }
    let small = of.into_iter().filter(|i| sizes.held[*i] != Held::Said);
    let lack = |of: usize| Lack {
        of,
        enough: sizes.held[of],
    };
    Ok(Some((small.map(lack).collect(), last)))
}
