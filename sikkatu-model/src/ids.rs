// SPDX-License-Identifier: AGPL-3.0-or-later
//! Identifiers and checked strings. An element id is `<prefix>-<number>` (`wal-12`);
//! the prefix names the kind of element, the number starts at 1 and is never reused
//! (counters live in `meta.next_id`). A reference field has the type of the id it
//! points to, so a reference with a wrong prefix does not load (`schema-invalid`) and
//! a reference to a missing element is found by `validate` (`ref-missing`).

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

/// Every element prefix of the model (section on the model, rule 3), in that order:
/// building, structure, library, loads, ground, the heavy things of the user, then the
/// building services of phase 8.
pub const PREFIXES: [&str; 26] = [
    "lvl", "grd", "spc", "wal", "opn", "slb", "col", "bem", "ftg", "pil", "mat", "sec", "lc", "bh",
    "wtp", "otp", "str", "rof", "cmb", "thg", "eqp", "net", "seg", "fit", "fxt", "mop",
];

/// The id prefixes of what is not an element: assumptions and open questions of the brief.
/// Their counters live in `meta.next_id` too.
pub const BRIEF_PREFIXES: [&str; 2] = ["as", "q"];

/// The counters of the marks of doors and of windows, in `meta.next_id` as well.
pub const MARK_COUNTERS: [&str; 2] = ["door", "window"];

/// Splits `wal-12` into `("wal", 12)`. The prefix is lowercase ASCII letters, the
/// number has no leading zero and is at least 1.
pub fn split_id(s: &str) -> Option<(&str, u64)> {
    let (prefix, number) = s.split_once('-')?;
    if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    if number.is_empty() || number.starts_with('0') || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    number.parse().ok().map(|n| (prefix, n))
}

/// Order of ids: by prefix, then by number (`wal-2` before `wal-10`); a string that is
/// not an id sorts by its text after all ids.
pub fn cmp_ids(a: &str, b: &str) -> Ordering {
    match (split_id(a), split_id(b)) {
        (Some((pa, na)), Some((pb, nb))) => pa.cmp(pb).then(na.cmp(&nb)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident, $prefix:literal) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub struct $name(String);

        impl $name {
            pub const PREFIX: &'static str = $prefix;

            /// The id with this number; numbers start at 1.
            pub fn new(number: u64) -> $name {
                assert!(number >= 1, "id numbers start at 1");
                $name(format!("{}-{}", $prefix, number))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn number(&self) -> u64 {
                split_id(&self.0).map_or(0, |(_, n)| n)
            }

            fn check(s: String) -> Result<$name, String> {
                match split_id(&s) {
                    Some((p, _)) if p == $prefix => Ok($name(s)),
                    _ => Err(format!("expected an id {}-N, got {:?}", $prefix, s)),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> Ordering {
                cmp_ids(&self.0, &other.0)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                $name::check(String::deserialize(d)?).map_err(de::Error::custom)
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({
                    "type": "string",
                    "pattern": concat!("^", $prefix, "-[1-9][0-9]*$")
                })
            }
        }
    };
}

id_type!(
    /// A level (storey), `lvl-N`.
    LvlId,
    "lvl"
);
id_type!(
    /// A grid axis, `grd-N`.
    GrdId,
    "grd"
);
id_type!(
    /// A space (room), `spc-N`; the brief program uses the same ids.
    SpcId,
    "spc"
);
id_type!(
    /// A wall, `wal-N`.
    WalId,
    "wal"
);
id_type!(
    /// A door or window opening, `opn-N`.
    OpnId,
    "opn"
);
id_type!(
    /// A slab, `slb-N`.
    SlbId,
    "slb"
);
id_type!(
    /// A column, `col-N`.
    ColId,
    "col"
);
id_type!(
    /// A beam, `bem-N`.
    BemId,
    "bem"
);
id_type!(
    /// A raft, pile cap or grade beam, `ftg-N`.
    FtgId,
    "ftg"
);
id_type!(
    /// A pile, `pil-N`.
    PilId,
    "pil"
);
id_type!(
    /// A material, `mat-N`.
    MatId,
    "mat"
);
id_type!(
    /// A cross-section, `sec-N`.
    SecId,
    "sec"
);
id_type!(
    /// A load case, `lc-N`.
    LcId,
    "lc"
);
id_type!(
    /// A combination of load cases, `cmb-N`; the norm package numbers them.
    CmbId,
    "cmb"
);
id_type!(
    /// A borehole, `bh-N`.
    BhId,
    "bh"
);
id_type!(
    /// A wall type, `wtp-N`.
    WtpId,
    "wtp"
);
id_type!(
    /// An opening type, `otp-N`.
    OtpId,
    "otp"
);
id_type!(
    /// A stair, `str-N`.
    StrId,
    "str"
);
id_type!(
    /// A roof, `rof-N`.
    RofId,
    "rof"
);
id_type!(
    /// An assumption of the brief, `as-N` (not an element: it lives inside `brief`).
    AsId,
    "as"
);
id_type!(
    /// An open question of the brief, `q-N` (not an element: it lives inside `brief`).
    QId,
    "q"
);

id_type!(
    /// A heavy thing of the user, `thg-N` (not an element: it lives inside
    /// `design_settings`).
    ThgId,
    "thg"
);

id_type!(
    /// A device of the building services, `eqp-N`.
    EqpId,
    "eqp"
);
id_type!(
    /// A net of pipes, ducts or lines, `net-N`.
    NetId,
    "net"
);
id_type!(
    /// A run of pipe or duct, `seg-N`.
    SegId,
    "seg"
);
id_type!(
    /// A fitting of a net, `fit-N`.
    FitId,
    "fit"
);
id_type!(
    /// An appliance that takes water or gives waste, `fxt-N`.
    FxtId,
    "fxt"
);
id_type!(
    /// An opening for the building services, `mop-N`.
    MopId,
    "mop"
);

macro_rules! checked_string {
    ($(#[$m:meta])* $name:ident, $check:expr, $what:literal, $schema:tt) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            /// Checks the text; the error says what was expected.
            pub fn parse(s: &str) -> Result<$name, String> {
                let ok: fn(&str) -> bool = $check;
                if ok(s) {
                    Ok($name(s.to_string()))
                } else {
                    Err(format!(concat!("expected ", $what, ", got {:?}"), s))
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                $name::parse(&String::deserialize(d)?).map_err(de::Error::custom)
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!($schema)
            }
        }
    };
}

fn hex_lower(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn digits(s: &str, n: usize) -> Option<u32> {
    (s.len() == n && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().unwrap_or(0))
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && hex_lower(p))
}

fn is_timestamp(s: &str) -> bool {
    // YYYY-MM-DDTHH:MM:SSZ, UTC, whole seconds.
    let b = s.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' {
        return false;
    }
    if b[16] != b':' || b[19] != b'Z' {
        return false;
    }
    let field = |from: usize, n: usize| digits(&s[from..from + n], n);
    matches!(
        (
            field(0, 4),
            field(5, 2),
            field(8, 2),
            field(11, 2),
            field(14, 2),
            field(17, 2)
        ),
        (
            Some(_),
            Some(1..=12),
            Some(1..=31),
            Some(0..=23),
            Some(0..=59),
            Some(0..=59)
        )
    )
}

fn is_semver(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_digit())
                && (p.len() == 1 || !p.starts_with('0'))
        })
}

checked_string!(
    /// A SHA-256 written as 64 lowercase hex digits, without a `sha256:` prefix.
    Sha256Hex,
    |s| s.len() == 64 && hex_lower(s),
    "64 lowercase hex digits",
    { "type": "string", "pattern": "^[0-9a-f]{64}$" }
);
checked_string!(
    /// A UUID in lowercase hex groups 8-4-4-4-12.
    Uuid,
    is_uuid,
    "a lowercase UUID",
    {
        "type": "string",
        "pattern": "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
    }
);
checked_string!(
    /// A UTC time in whole seconds, `2026-01-01T00:00:00Z`.
    Timestamp,
    is_timestamp,
    "a UTC time YYYY-MM-DDTHH:MM:SSZ",
    {
        "type": "string",
        "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$"
    }
);
checked_string!(
    /// A semantic version `MAJOR.MINOR.PATCH`.
    SchemaVersion,
    is_semver,
    "a version MAJOR.MINOR.PATCH",
    { "type": "string", "pattern": "^(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)$" }
);
checked_string!(
    /// The project title: at most 80 characters.
    Title,
    |s| s.chars().count() <= 80,
    "a title of at most 80 characters",
    { "type": "string", "maxLength": 80 }
);

impl SchemaVersion {
    /// The major number.
    pub fn major(&self) -> u64 {
        self.numbers().0
    }

    /// Major, minor and patch, to compare versions as numbers (1.10.0 is after 1.4.0).
    pub fn numbers(&self) -> (u64, u64, u64) {
        let mut n = self.0.split('.').map(|p| p.parse().unwrap_or(0));
        (
            n.next().unwrap_or(0),
            n.next().unwrap_or(0),
            n.next().unwrap_or(0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_split_and_sort() {
        assert_eq!(split_id("wal-12"), Some(("wal", 12)));
        for bad in ["wal-0", "wal-012", "Wal-1", "wal", "wal-", "-1", "wal-1x"] {
            assert_eq!(split_id(bad), None, "{bad}");
        }
        let mut v = vec!["wal-10", "col-3", "wal-2", "zzz", "wal-1"];
        v.sort_by(|a, b| cmp_ids(a, b));
        assert_eq!(v, ["col-3", "wal-1", "wal-2", "wal-10", "zzz"]);
    }

    #[test]
    fn typed_ids_check_their_prefix() {
        assert_eq!(
            serde_json::from_str::<WalId>("\"wal-3\"").unwrap(),
            WalId::new(3)
        );
        assert!(serde_json::from_str::<WalId>("\"col-3\"").is_err());
        assert!(serde_json::from_str::<WalId>("\"wal-03\"").is_err());
        assert!(WalId::new(2) < WalId::new(10));
    }

    #[test]
    fn checked_strings() {
        assert!(Timestamp::parse("2026-01-01T00:00:00Z").is_ok());
        assert!(Timestamp::parse("2026-13-01T00:00:00Z").is_err());
        assert!(Timestamp::parse("2026-01-01 00:00:00Z").is_err());
        assert!(Uuid::parse("00000000-0000-4000-8000-000000000001").is_ok());
        assert!(Uuid::parse("00000000-0000-4000-8000-00000000000G").is_err());
        assert!(SchemaVersion::parse("1.0.0").is_ok());
        assert!(SchemaVersion::parse("1.00.0").is_err());
        assert_eq!(SchemaVersion::parse("12.3.4").unwrap().major(), 12);
        assert!(
            SchemaVersion::parse("1.10.0").unwrap().numbers()
                > SchemaVersion::parse("1.4.0").unwrap().numbers()
        );
        assert!(Sha256Hex::parse(&"a".repeat(64)).is_ok());
        assert!(Sha256Hex::parse(&"A".repeat(64)).is_err());
        assert!(Title::parse(&"x".repeat(80)).is_ok());
        assert!(Title::parse(&"x".repeat(81)).is_err());
    }
}
