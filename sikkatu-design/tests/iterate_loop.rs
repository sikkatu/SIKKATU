// SPDX-License-Identifier: AGPL-3.0-or-later
//! The cycle of design on houses of a few numbers, where what it has to come to is plain
//! (PR 5.3): when it ends, that nothing is larger in vain, that what a person has fixed stays,
//! and what is said when a fixed size is too small.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use sikkatu_design::iterate::{cycle, lacking, Grown, Held, Judged, Lack, Reason, Sizes, Trials};

/// A size of the house below: what may be larger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Slab,
    Beam,
    /// A column along X and along Y.
    Wide,
    Deep,
}
use Key::*;

/// How many steps larger each part is.
#[derive(Clone, Copy, Debug, Default)]
struct Has {
    slab: u32,
    beam: u32,
    wide: u32,
    deep: u32,
}

/// A house that finds something wrong by its sizes. `fixed` are the parts a person has fixed.
struct House<F> {
    fixed: Vec<Key>,
    wrong: F,
    price: fn(Has) -> f64,
    threads: usize,
    tries: AtomicUsize,
    /// No more tries than this.
    stop: usize,
}

fn house<F: Fn(Has) -> Vec<&'static str> + Sync>(fixed: &[Key], wrong: F) -> House<F> {
    House {
        fixed: fixed.to_vec(),
        wrong,
        price: |x| f64::from(3 * x.slab + 2 * x.beam + x.wide + x.deep),
        threads: 1,
        tries: AtomicUsize::new(0),
        stop: usize::MAX,
    }
}

impl<F: Fn(Has) -> Vec<&'static str> + Sync> House<F> {
    /// The sizes of a try: what the program lets grow, and what is fixed.
    fn has(&self, s: &Sizes<Key>) -> Has {
        let mut out = Has::default();
        let mut set = |k: Key, steps: u32| match k {
            Slab => out.slab = steps,
            Beam => out.beam = steps,
            Wide => out.wide = steps,
            Deep => out.deep = steps,
        };
        let held = |k: Key| self.fixed.iter().zip(&s.held).find(|(f, _)| **f == k);
        for k in [Slab, Beam, Wide, Deep] {
            let own = s.grown.get(&k).copied().unwrap_or(0);
            match held(k).map(|h| h.1) {
                None | Some(Held::Free) => set(k, own),
                Some(Held::Said) => {}
                Some(Held::More { steps, .. }) => set(k, *steps),
            }
        }
        out
    }
}

impl<F: Fn(Has) -> Vec<&'static str> + Sync> Trials for House<F> {
    type Key = Key;
    type Made = Has;
    type Stop = &'static str;

    fn judge(&self, s: &Sizes<Key>) -> Result<(Judged, Has), &'static str> {
        if self.tries.fetch_add(1, Ordering::Relaxed) >= self.stop {
            return Err("stopped");
        }
        let has = self.has(s);
        let wrong = (self.wrong)(has).into_iter();
        let mut wrong: BTreeSet<(String, String)> =
            wrong.map(|id| ("weak".into(), id.into())).collect();
        let judged = Judged {
            refused: wrong.iter().any(|w| w.1 == "none"),
            // No bars: a word and no finding.
            bare: wrong.remove(&("weak".into(), "bars".into())),
            wrong,
            warnings: 0,
            price: (self.price)(has),
        };
        Ok((judged, has))
    }

    fn ways(&self, s: &Sizes<Key>, judged: &Judged, _: &Has, again: usize) -> Vec<Grown<Key>> {
        assert!((1..4).contains(&again), "{again}");
        // One step, then three, then seven.
        let more = |keys: &[Key]| -> Option<Grown<Key>> {
            let mut out = s.grown.clone();
            for k in keys {
                let held = self.fixed.iter().position(|f| f == k);
                if held.is_none_or(|i| s.held[i] == Held::Free) {
                    let own = out.entry(*k).or_default();
                    *own = 2 * *own + 1;
                }
            }
            (out != s.grown).then_some(out)
        };
        let names: BTreeSet<&str> = judged.wrong.iter().map(|w| w.1.as_str()).collect();
        let mut ways = Vec::new();
        if names.contains("column") {
            ways.extend([more(&[Wide]), more(&[Deep])]);
        }
        if names.contains("slab") {
            ways.extend([more(&[Slab]), more(&[Beam])]);
        }
        if names.contains("beam") {
            ways.push(more(&[Beam]));
        }
        ways.into_iter().flatten().collect()
    }

    fn at_once(&self) -> usize {
        self.threads
    }
}

/// `id` while `bad`.
fn when(bad: bool, id: &'static str) -> Vec<&'static str> {
    if bad {
        vec![id]
    } else {
        Vec::new()
    }
}

#[test]
fn iterate_loop_ends_with_the_first_house_that_passes() {
    // A column too narrow along Y: the second way of the first turn mends it.
    let h = house(&[], |x| when(x.deep < 1, "column"));
    let c = cycle(&h, Vec::new(), 6).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((c.reason, c.turns.len()), (Reason::Converged, 2));
    assert_eq!(c.sizes.grown, Grown::from([(Deep, 1)]));
    assert_eq!((c.turns[1].ways, c.made.deep), (2, 1));
    // A house with nothing wrong stays as the rules make it, in one turn.
    let h = house(&[], |_| Vec::new());
    let c = cycle(&h, Vec::new(), 6).unwrap();
    assert_eq!((c.turns.len(), c.sizes.grown.len()), (1, 0));
    assert_eq!(h.tries.load(Ordering::Relaxed), 1);
}

#[test]
fn iterate_loop_takes_the_cheaper_way_and_nothing_in_vain() {
    // Five steps of the slab or one of the beam: the beam costs less.
    let wrong = |x: Has| when(x.slab < 5 && x.beam < 1, "slab");
    let c = cycle(&house(&[], wrong), Vec::new(), 6).unwrap();
    assert_eq!(c.sizes.grown, Grown::from([(Beam, 1)]));
    // Steps grow 1, 3, 7, and go back to the least that is enough.
    for need in 1..=7 {
        let c = cycle(&house(&[], |x| when(x.beam < need, "beam")), Vec::new(), 6).unwrap();
        assert_eq!(c.reason, Reason::Converged);
        assert_eq!(c.sizes.grown, Grown::from([(Beam, need)]), "{need}");
        assert_eq!(c.turns.last().unwrap().sizes, c.sizes);
    }
    // What grew before and is needed no more goes back altogether.
    let wrong = |x: Has| match (x.beam, x.wide) {
        (0, _) => vec!["slab"],
        (b, 0) if b < 3 => vec!["column"],
        _ => Vec::new(),
    };
    let c = cycle(&house(&[], wrong), Vec::new(), 6).unwrap();
    assert_eq!(c.reason, Reason::Converged);
    let less = |k: Key| {
        let mut has = c.made;
        match k {
            Beam => has.beam -= 1,
            Wide => has.wide -= 1,
            Slab => has.slab -= 1,
            Deep => has.deep -= 1,
        }
        wrong(has)
    };
    assert!(c.sizes.grown.keys().all(|k| !less(*k).is_empty()));
}

#[test]
fn iterate_loop_does_not_pay_for_a_smaller_size() {
    // Two steps are enough and three are cheaper: with less concrete there is far more steel.
    let mut h = house(&[], |x| when(x.beam < 2, "beam"));
    h.price = |x| if x.beam == 2 { 50.0 } else { 10.0 };
    let c = cycle(&h, Vec::new(), 6).unwrap();
    assert_eq!(c.sizes.grown, Grown::from([(Beam, 3)]));
    assert_eq!((c.reason, c.judged.price), (Reason::Converged, 10.0));
}

#[test]
fn iterate_loop_knows_when_to_give_up() {
    // The same is found whatever is larger.
    let h = house(&[], |_| vec!["beam", "slab"]);
    let c = cycle(&h, Vec::new(), 6).unwrap();
    assert_eq!((c.reason, c.turns.len()), (Reason::LoopDetected, 4));
    assert!(
        c.sizes.grown.is_empty(),
        "the least of houses that are alike"
    );
    // Something else each time: the limit, and the best house on the way.
    let wrong = |x: Has| match x.beam {
        0 => vec!["beam", "slab", "column"],
        1 => vec!["beam"],
        3 => vec!["beam", "slab"],
        7 => vec!["beam", "column"],
        _ => vec!["beam", "pile"],
    };
    let h = house(&[Slab, Wide, Deep], wrong);
    let c = cycle(&h, vec![Held::Said; 3], 6).unwrap();
    assert_eq!((c.reason, c.turns.len()), (Reason::IterationLimit, 6));
    assert_eq!(c.sizes.grown, Grown::from([(Beam, 1)]));
    assert_eq!((c.judged.wrong.len(), c.made.beam), (1, 1));
    // Nothing that may grow mends it.
    let c = cycle(&house(&[], |_| vec!["stair"]), Vec::new(), 6).unwrap();
    assert_eq!((c.reason, c.turns.len()), (Reason::NoProposal, 1));
}

#[test]
fn iterate_loop_goes_on_from_a_house_there_is() {
    // Wider along X there is no house at all, one finding though it is; along Y two are left.
    let wrong = |x: Has| match (x.wide, x.deep) {
        (0, 0) => vec!["column", "slab", "beam"],
        (0, 1) => vec!["column", "beam"],
        (0, _) => Vec::new(),
        _ => vec!["none"],
    };
    let h = house(&[Slab, Beam], wrong);
    let c = cycle(&h, vec![Held::Said; 2], 6).unwrap();
    assert_eq!((c.reason, c.turns.len()), (Reason::Converged, 4));
    assert_eq!(c.sizes.grown, Grown::from([(Deep, 2)]));
}

#[test]
fn iterate_loop_goes_on_from_a_house_with_bars() {
    // Deeper beams cost less than a thicker slab and leave one finding, but no bars: what else is
    // wrong is not known. A thicker slab has bars, and two more findings that can be mended.
    let wrong = |x: Has| match x.slab {
        0 => vec!["slab", "bars"],
        _ => [when(x.wide < 1, "column"), when(x.beam < 1, "beam")].concat(),
    };
    let c = cycle(&house(&[], wrong), Vec::new(), 6).unwrap();
    assert_eq!((c.reason, c.turns.len()), (Reason::Converged, 4));
    assert_eq!(
        c.sizes.grown,
        Grown::from([(Slab, 1), (Beam, 1), (Wide, 1)])
    );
}

#[test]
fn iterate_loop_leaves_what_a_person_has_fixed() {
    // The slab is fixed: the beams grow for it.
    let wrong = |x: Has| when(x.slab < 2 && x.beam < 3, "slab");
    let h = house(&[Slab], wrong);
    let c = cycle(&h, vec![Held::Said], 6).unwrap();
    assert_eq!(c.reason, Reason::Converged);
    assert_eq!(
        (c.sizes.grown.clone(), c.made.slab),
        (Grown::from([(Beam, 3)]), 0)
    );
}

#[test]
fn iterate_loop_names_the_fixed_size_that_is_too_small_and_what_is_enough() {
    let more = |side, steps| Held::More { side, steps };
    // A thin slab, fixed: two steps more are enough, and with them the cycle ends.
    let h = house(&[Slab], |x| when(x.slab < 2, "slab"));
    let c = cycle(&h, vec![Held::Said], 6).unwrap();
    assert_ne!(c.reason, Reason::Converged);
    let (small, last) = lacking(&h, &[vec![18]], 6).unwrap().unwrap();
    let lack = |of, enough| Lack { of, enough };
    assert_eq!(small, [lack(0, more(0, 2))]);
    assert_eq!((last.reason, last.made.slab), (Reason::Converged, 2));
    assert_eq!(cycle(&h, vec![more(0, 2)], 6).unwrap().turns.len(), 1);
    // The slab is named, the beams are what is too low: whoever lets the slab go does not help.
    let h = house(&[Slab, Beam], |x| when(x.beam < 5, "slab"));
    let (small, _) = lacking(&h, &[vec![18], vec![12]], 6).unwrap().unwrap();
    assert_eq!(small, [lack(1, more(0, 5))]);
    // Neither alone: both; the column, fixed as well, is large enough as it is.
    let wrong = |x: Has| match (x.slab < 1, x.beam < 2) {
        (_, true) => vec!["beam"],
        (true, _) => vec!["slab"],
        _ => Vec::new(),
    };
    let wrong = |x: Has| {
        let mut out = wrong(x);
        out.extend(when(x.slab < 1, "slab"));
        out
    };
    let h = house(&[Slab, Wide, Beam], wrong);
    let room = [vec![18], vec![8], vec![12]];
    let (small, last) = lacking(&h, &room, 6).unwrap().unwrap();
    assert_eq!(small, [lack(0, more(0, 1)), lack(2, more(0, 2))]);
    assert_eq!(last.reason, Reason::Converged);
    // It is not their fault.
    let h = house(&[Slab, Beam], |_| vec!["stair"]);
    assert!(lacking(&h, &[vec![18], vec![12]], 6).unwrap().is_none());
    // No number of its steps helps, what the program takes does.
    let h = house(&[Slab], |x| {
        when(x.slab < 3 && x.beam < 1 || x.slab == 0, "slab")
    });
    let (small, _) = lacking(&h, &[vec![2]], 6).unwrap().unwrap();
    assert_eq!(
        small,
        [lack(0, more(0, 1))],
        "with one step the beams mend the rest"
    );
}

#[test]
fn iterate_loop_is_the_same_on_any_number_of_threads() {
    let wrong = |x: Has| {
        let mut out = when(x.wide + 2 * x.deep < 5, "column");
        out.extend(when(x.slab + x.beam < 4, "slab"));
        out
    };
    let run = |threads: usize| {
        let mut h = house(&[], wrong);
        h.threads = threads;
        let c = cycle(&h, Vec::new(), 9).unwrap();
        let turns: Vec<_> = c.turns.into_iter().map(|t| (t.sizes, t.judged)).collect();
        (c.reason, turns)
    };
    let one = run(1);
    assert_eq!(one.0, Reason::Converged);
    assert_eq!(one, run(2));
    assert_eq!(one, run(8));
}

#[test]
fn iterate_loop_stops_when_it_is_told_to() {
    for stop in 0..4 {
        let mut h = house(&[], |x| when(x.beam < 7, "beam"));
        h.stop = stop;
        assert_eq!(cycle(&h, Vec::new(), 6).err(), Some("stopped"), "{stop}");
    }
}
