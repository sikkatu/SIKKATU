# Seismicity from the Thai standard

Who: written with sikkatu in PR 4.1; no engineer has signed them yet
Date: 2026-12-23
Source: DPT 1301/1302-61 (2018), the standard for earthquake-resistant buildings of the Department of Public Works and Town and Country Planning: table 1.4-1 (Ss and S1 by district; Kapong 0.253 and 0.117), tables 1.4-2 and 1.4-3 (Fa, Fv), formulas 1.4-1 to 1.4-4. Ss and S1 of Mueang Chiang Mai and Mae Ai: the notification of the Ministry of Interior in the Royal Gazette (document 17186605). The scale of points: SP 14.13330.2018, clauses 5.5 and 5.6.

The expected values are worked out by hand: Fa by straight lines between the columns,
SDS = 2/3 Fa Ss, A = SDS * 9.80665 / 2.5, points = 7 + log2(A / 1.0) rounded to the
nearest whole number, a half up (Kapong 6.667 and 7.080, Chiang Mai 8.489, Mae Ai 8.593).
Turning spectra into points is a rule of Sikkatu, not of either standard.
