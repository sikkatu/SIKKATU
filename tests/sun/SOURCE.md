# The sun in the rooms

Who: written with sikkatu in PR 3.19; the numbers are of an independent program
Date: 2026-12-24
Source: the place of the sun by the Solar Position Algorithm of NREL (pvlib 0.16.2), the shade of
the house on its own windows by GEOS (shapely 2.2.0) and numpy; nothing of sikkatu is used but
the files of the samples

## Files

- `hours.json`: `sun` is where the sun stands over Moscow, Sochi and Murmansk on the days the
  norm counts the hours on, so many minutes after the true noon: its azimuth from the north
  clockwise and its height over the horizon without refraction. `houses` are the samples
  `house-a` and `house-b` put in such a place, turned so that true north lies `north_deg` from
  the Y axis, and the longest stretch of sun in each room one lives in, minutes: the windows,
  their reveals, the outside walls and the roof as the module `sun` of `sikkatu-verify` describes
  them, a break of up to ten minutes left out, the first and the last hour of the day (an hour
  and a half north of 58 degrees) not counted.

The tests hold the place of the sun to these numbers within 0.15 degrees and the stretches
within 5 minutes: the program took the sun of 2026 with its real sunrise, sikkatu the mean one of
the day.
