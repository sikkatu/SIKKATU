// SPDX-License-Identifier: AGPL-3.0-or-later
//! The marks of the parts of a house (PR 5.2): parts that are built alike have one number, so
//! that a drawing shows each of them once and a builder ties the next one as he tied the last.
//!
//! What is alike is alike to the millimetre: the concrete and the bars. The numbers go in the
//! order of the parts in the model, from one, for each sort of part by itself; the letters
//! before them depend on the language (`marks` in `data/texts_*.json`).

/// The marks of parts by what they are built of.
pub fn marks<T: PartialEq>(parts: impl IntoIterator<Item = T>) -> Vec<u32> {
    let mut kinds: Vec<T> = Vec::new();
    let mut out = Vec::new();
    for p in parts {
        let at = kinds.iter().position(|k| *k == p).unwrap_or_else(|| {
            kinds.push(p);
            kinds.len() - 1
        });
        out.push(at as u32 + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::marks;

    #[test]
    fn what_is_alike_has_one_mark() {
        assert_eq!(marks(["a", "b", "a", "c", "b"]), [1, 2, 1, 3, 2]);
        assert!(marks(Vec::<u8>::new()).is_empty());
    }
}
