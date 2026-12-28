# Packs read from the manuals of Midea

Who: PR 8.3, the maintainers of SIKKATU
Date: 2026-12-28
Source: the engineering data books named below, as the maker and his dealers publish them; their addresses are in `data/mep/vendor_docs.json`

The documents belong to their maker and are not in the repository: a pack has only the numbers, each
with the page and the table it is from.

| Document | Edition | Pages | SHA-256 |
| --- | --- | --- | --- |
| Wall Mounted, 2nd Generation DC Series VRF Indoor Units | 201806 | 20 | `dd5a083ebcfd6e7a7a45909ae8e92b690fd8af6264a82000e607c2b6d07547ed` |
| Four-way Cassette, 2nd Generation DC Series VRF Indoor Units | 201803 | 25 | `82d321364c903fa1afe2e3c1ee0dcfcd8648c540d607d1afbf25bbfccc48d312` |
| Compact Four-way Cassette, 2nd Generation DC Series VRF Indoor Units | Ver. 2020-10 | 16 | `d9e2e6a6bdf3840c6197c8187d36f6da854a53f8050c80e41cfde4046af2eff3` |
| Medium Static Pressure Duct, 2nd Generation DC Series VRF Indoor Units | 201711 | 28 | `489080cf55e61ec5ea88b62dfafe040baec282a243e00cf65004e3017fa8d1d6` |
| High Temperature Hydro Module for V6R: Engineering Data | Ver. 2020-03 | 53 | `21ee3d16edeb3667abf035895006c5a666eb6f04ab92d8812a645be5d80cc690` |
| V6-i Series VRF, side discharge, 7-12 HP, two pipes: Engineering Data | Ver. 2021-03 | 118 | `f82010adb55e04383ebc75b7bf3f09a78ffd382014d7a48db9286c631e711eb9` |
| V6R Series VRF, heat recovery, 8-54 HP: Engineering Data | Ver. 2021-08 | 178 | `72e9421ef40f125a797b28771fbafdc63425dada28127b125da1459326d206ae` |

How they were made: `cargo xtask vendor-check --from DIR`, with the documents in DIR, reads them
as `vendor.ingest` does. The program takes every number from the page itself; what a table is about
and what its rows and columns are is said twice, by the words of the program and by a reader who
was asked the same questions as the language model (`*.hand.json`, no number is in them). What the
two did not say alike was looked up on the page; nothing was left open.

How they were checked, with other programs than the one that made them:

- Every row of the capacity tables of the outdoor units, 2,646 rows with 34,884 numbers, was looked
  for on the pages as Poppler reads them: 2,240 rows stand there as they are in the pack. In 406 rows
  of nine pages the columns are too narrow and the last figure of a number has slipped onto the
  row below, where it cannot be seen in print; 388 of them were put together again from the
  places of the letters (pdfplumber) and are the same. The remaining 18 stand where two blocks of a
  table meet; they were read letter by letter.
- The other edition of the manual for the same units (`V6R-XMi`), another file with other pages, has
  the same 34,884 numbers in these tables.
- Two numbers of the manual stand half a row too low, one on another, and leave their own cell
  empty: 15.46 kW (12 HP, 60 %, 14 °C, 23.3/16 °C) and 24.62 kW (14 HP, 80 %, 14 °C,
  23.3/16 °C). They are in their cells here.
- The numbers of all other tables were found on their pages in the same way.
- The lines of the two charts of capacity against the length of pipes (figures 2-9.1 and 2-9.2) are
  taken from the drawing itself. At both ends of a line the same factor is printed, and the ends of
  those that stop at the slanting edge lie on it: 27.69 m of pipe at 27.72 m of height.
- The space round an outdoor unit is only drawn (figures 2-4.1 and 2-4.2); a person put it in.

Of the V6-i manual the pack has one thing less than the document: table 3-3.5 gives a second set
of main pipes for lengths of 90 m and more, and a pack has no place for it. The pack is here for
the refrigerant in a metre of pipe, which the two manuals print alike.
