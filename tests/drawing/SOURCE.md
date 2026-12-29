# The drawings of a house

Who: written with sikkatu in PR 6.4
Date: 2026-12-29
Source: GOST 21.501-2018, 5.3.1 and 5.3.2 (which sizes a plan has); the sums below, by hand.

`dim01.project.json` is a house of two rooms anyone can add up: axes at 0, 4000 and 8000 one way and
at 0 and 6000 the other, outside walls of 200 mm and on the middle axis a partition of 100, each with
its axis in the middle. In the lower wall there is a window of 1200 at 1500 from the corner and a door
of 1000 at 5000; in the left one, which goes from the upper corner down, a window of 1500 at 2000 from
that corner, so from 2500 to 4000 up from the lower one; in the partition a door of 900 at 2000 from
below. The plan has to have (test `a_small_house_has_the_sizes_added_up_by_hand`):

- below, nearest to the wall: 100 to the axis, 1500 to the window, 1200 of the window, 1300 to the
  partition on its axis, 1000 to the door, 1000 of the door, 2000 to the last axis, 100 to the face:
  8200 together;
- under it the axes, 4000 and 4000, and then the whole house, 8000 + 100 + 100 = 8200;
- on the left 100, 2500, 1500, 6000 - 4000 = 2000 and 100; the axes, 6000; the whole, 6200;
- nothing above and on the right, where the walls have no openings;
- each room between its walls: 4000 - 100 - 50 = 3850 by 6000 - 200 = 5800, that is 22.33 m2, and
  44.66 m2 together; the longer size once, both rooms have it;
- the door between them: 2000 - 100 = 1900 from the wall, 900, and 6000 - 2900 - 100 = 3000.

`narrow/project.json` is a plan `plan.generate` made from a random brief on an empty plot: small rooms
along narrow halls, doors near the corners, windows onto a terrace. On the first paper that has room
for the house a size stands in the way of another one, so its plan goes on a larger one.

`house-a.tsv`, `house-b.tsv` and `narrow.tsv` are the drawings of the two samples and of that house as
`cargo xtask export-check --update` wrote them: for each sheet its paper, its scale, how many things
and how many sizes are on it, and the first of its SHA-256.
