# Houses with little room for their bars

Who: made with sikkatu in PR 5.6, from random briefs that ask for a house shaped like a U
Date: 2026-12-29
Source: `plan.generate` and `struct.derive` over random briefs on an empty plot; no house of
anybody. They are the ones of some two hundred where the check of the bars (`detailing-violation`)
had found that a bar goes through another one, comes out of the concrete or is held too little,
and that are now without a finding.

## Files

Every file is a `project.json` with a plan and a frame, before its loads.

- `k01.json`: the lower bars of a high beam cross those of the second row over the supports of the
  lower beams that go into it.
- `k02.json`: the upper net of a slab turns down in the beam at its edge; the shorter one of two
  lengths a bar can be cut to is held too little there.
- `k03.json`: bars lapped beside bars that are lapped a little farther on, beside which there are
  more: over half of them in one place.
- `k04.json`: a bar more between those of the net ends in the concrete near a stair, and would come
  out into it.
- `k05.json`: a bar of a raft goes past an inner corner of it, moved nearer to that edge than there
  has to be concrete.
- `k06.json`: a post of a landing stands with its bars in the line of the stirrups of the beam
  under it.
- `k07.json`: two bars along the edge of a landing between the bars across it and the posts.
- `k08.json`: a beam under a terrace ends at a higher one, whose underside is over the second row
  of its bars.
