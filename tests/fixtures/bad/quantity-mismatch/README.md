# quantity-mismatch

`out/` is the release of `house-a` as `export.all` with `only: schedules` wrote it (PR 5.5), cut
down to the four schedules the check adds up, with one fault: in `out/schedules/concrete.csv` the
twelve columns have 6.236 cubic metres of concrete in place of 7.236. `out/manifest.json` is as
written but for its list of files; the lines of the schedules end here as all lines of the
repository do. The check `export` adds the rows up and finds 38.870 where the manifest says 39.870;
the pours, the shuttering and the house itself, measured another way, agree with the manifest:
exactly `quantity-mismatch`.
