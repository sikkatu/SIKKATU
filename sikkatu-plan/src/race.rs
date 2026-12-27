// SPDX-License-Identifier: AGPL-3.0-or-later
//! Works that do not know of each other, as many at once as the device has cores (PR 3.19).
//! What comes of them does not turn on the number of the cores or on which work ends first:
//! of works that all go to the end the answer has all, and where the first few successes are
//! enough, they are the first ones in the order of the works.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Runs the works `0..n` and gives their ends in their order. `good` tells a success; when
/// `most` works before a work have succeeded it is not wanted any more: it does not start,
/// and a running one learns it from the function it is given and may stop. Its end is
/// `None` then, and so nothing but the ends of works that ran whole comes out.
pub fn race<R: Send>(
    n: usize,
    most: usize,
    work: impl Fn(usize, &(dyn Fn() -> bool + Sync)) -> R + Sync,
    good: impl Fn(&R) -> bool + Sync,
) -> Vec<Option<R>> {
    let lang = sikkatu_model::lang::current();
    let next = AtomicUsize::new(0);
    let ends: Vec<Mutex<Option<R>>> = (0..n).map(|_| Mutex::new(None)).collect();
    let won: Vec<AtomicBool> = (0..n).map(|_| AtomicBool::new(false)).collect();
    let unwanted = |k: usize| {
        let before = won[..k].iter().filter(|w| w.load(Ordering::Relaxed));
        before.count() >= most
    };
    let run = || {
        let _lang = sikkatu_model::lang::Scope::enter(lang);
        loop {
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= n || unwanted(k) {
                break;
            }
            let end = work(k, &|| unwanted(k));
            if unwanted(k) {
                break;
            }
            won[k].store(good(&end), Ordering::Relaxed);
            *ends[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(end);
        }
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|s| {
        for _ in 1..cores.min(n) {
            s.spawn(run);
        }
        run();
    });
    ends.into_iter()
        .map(|e| e.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_first_successes_in_order_whichever_ends_first() {
        for _ in 0..20 {
            // The later a work the sooner it ends; 3, 5 and 8 succeed.
            let ends = race(
                10,
                2,
                |k, _| {
                    std::thread::sleep(Duration::from_micros(200 * (10 - k as u64)));
                    k
                },
                |k| [3, 5, 8].contains(k),
            );
            let good: Vec<usize> = ends
                .iter()
                .flatten()
                .copied()
                .filter(|k| [3, 5, 8].contains(k))
                .take(2)
                .collect();
            assert_eq!(good, [3, 5]);
            // Every work before the second success ran whole.
            assert!(ends[..=5].iter().all(Option::is_some));
        }
    }

    #[test]
    fn all_of_them_when_none_succeeds() {
        let ends = race(7, 1, |k, _| k * k, |_| false);
        assert_eq!(ends, (0..7).map(|k| Some(k * k)).collect::<Vec<_>>());
        assert!(race(0, 1, |k, _| k, |_| true).is_empty());
    }

    /// The language of the caller is that of the works.
    #[test]
    fn the_works_speak_the_language_of_the_caller() {
        use sikkatu_model::lang::{current, Scope};
        let _lang = Scope::enter(sikkatu_model::Lang::Th);
        let ends = race(4, 9, |_, _| current(), |_| true);
        assert!(ends.into_iter().all(|l| l == Some(sikkatu_model::Lang::Th)));
    }
}
