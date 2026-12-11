# Geometry cases

Who: coder (Sikkatu), answers computed by hand
Date: 2026-12-11
Source: the 29 cases of the S-GEOM probe (spikes/geom/cases.json, run on x86_64 and on the tablet on 2026-11-30) and four cases added for PR 1.2 (L-04, tri-sharp, notch-sharp, pt-03); each case carries its hand computation in `note` where it is not obvious.

`results.json` next to this file is what `sikkatu-geom` computes for every case, written by
`SIKKATU_GEOM_WRITE=1 cargo test -p sikkatu-geom --test cases`; the test compares it byte for
byte, on x86_64 in CI and on aarch64 on the tablet.
