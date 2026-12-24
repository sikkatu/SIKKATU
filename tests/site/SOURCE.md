# Plots from a map

Who: written with sikkatu in PR 4.8; the numbers beside each contour are of two independent programs
Date: 2026-12-24
Source: contours made up in four public parks, so that no real plot stands in the repository; the corners in UTM metres and the direction of true north by PROJ 9.8.1 (through pyproj 3.8.0), the area by GEOS (through shapely 2.2.0)

## Files

- `g01.geojson`: Lumphini Park, Bangkok (UTM zone 47 N): an irregular plot of six points given
  clockwise, one of them on a straight side, so the plot has five corners. A collection of one
  feature, as geojson.io writes it. `g01.kml`: the same contour as Google Earth writes it; the
  user of the dialogue c07 brings it.
- `g02.geojson`: Gorky Park, Moscow (37 N): a rectangle of 25 by 40 m turned by 31.4 degrees, a
  multipolygon of one part with a name and a `crs` of longitude and latitude, as QGIS writes it.
- `g03.kml`: Ibirapuera Park, São Paulo (23 S, south of the equator): four corners with heights
  and fourteen digits of a degree, a point of the user beside the contour and the styles of
  Google Earth.
- `g04.kmz`: Parque México, Mexico City (14 N): the archive of Google My Maps with two contours, a
  house and the plot it stands on ("Terreno"), so the plot has to be named.
- `gNN.expected.json`: what the two programs say of the plot: the corners counter-clockwise in
  metres of UTM (east, north), the sides, the area and where true north lies from the north of the
  grid. The tests of `sikkatu-brief/tests/plot.rs` hold the plot in the project to them within
  0.06 m: seven digits of a degree are about a centimetre, and the corners of the project are
  whole millimetres on axes turned along the plot.
- `bad-multi.geojson`: a plot of two parts; `bad-hole.geojson`: a plot with a hole. Both are
  refused with the reason.
