# Answers of a model kept as they came

Answers of the owner's model (MiMo-V2.6-Pro, profile `think`) to `brief.parse` that a
test of `sikkatu-brief` applies as they are, each for a reading the program must take
right whatever the model did.

- `b20-living-rooms.json` (PR 3.12): the description of the owner
  (`tests/briefs/b20.txt`) as his model read it with the template brief-parse version 9
  in the live dialogue of 19 December: his "3 living rooms" (in Russian, rooms to sleep
  in) as three living rooms. The test `bedrooms_taken_for_living_rooms_are_bedrooms`
  applies it: three bedrooms with their bathrooms, the second light the living room's.
- `b20-window-pairs.json` (PR 3.12): the same description as his model read it with the
  template brief-parse version 10 in the live dialogue that reached the variants: the
  bathroom with the window "of one of the rooms" and "the other room" with its window,
  without a part for "the plain bathroom". The test
  `the_other_room_is_not_the_pair_of_one_of_them` applies it: the two windows in
  different pairs of a bedroom and its bathroom.
