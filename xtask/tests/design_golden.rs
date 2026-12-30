// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask design-golden` (PR 5.2), and whether its bars are enough for those who reckon
//! them another way.

use std::slice::from_ref;

use sikkatu_design::acts::{Acts, Run};
use sikkatu_design::aside::aside;
use sikkatu_design::caps::caps;
use sikkatu_model::design::Design;
use sikkatu_model::rebar::{BarSet, Position, Rebar, Role};
use sikkatu_model::{to_canonical, Code, Project, Real};
use sikkatu_verify::{verify_in, Beside, Scope};
use xtask::design::{designed, designed_of, differing, run, SAMPLES};

#[test]
fn the_bars_of_the_samples_match() {
    let root = xtask::workspace_root();
    assert_eq!(differing(&root), Ok(Vec::new()));
    assert_eq!(run(&["--force".to_string()]), 2);
    assert_eq!(run(&[]), 0);
}

/// The check `design` shares no code with the choice: it finds nothing in the bars that were
/// chosen, and finds every one of the ways to spoil them.
#[test]
fn the_bars_of_the_samples_are_enough() {
    for name in SAMPLES {
        let all = designed(&xtask::workspace_root(), name).unwrap();
        let (p, forces, d) = (all.p, all.forces, all.design);
        let codes = |d: &Design, p: &Project| -> Vec<(Code, String)> {
            let beside = Beside {
                design: Some(d),
                forces: Some(&forces),
                ..Beside::default()
            };
            let found = verify_in(p, Some(Scope::Design), beside).unwrap().issues;
            let what = |i: &sikkatu_model::Issue| {
                let data = i.data.as_ref().unwrap();
                let word = data.get("check").or(data.get("rule"));
                word.and_then(|w| w.as_str()).unwrap_or("").to_string()
            };
            found.iter().map(|i| (i.code, what(i))).collect()
        };
        assert_eq!(codes(&d, &p), [], "{name}");
        assert!(d.summary.watch.is_empty(), "{name}: {:?}", d.summary.watch);

        // Stirrups three times as far apart, thinner bars at the bottom of every beam, the
        // bars of both directions at one height, a beam forgotten: each is found. So are nets
        // three times as sparse, thin ones, too little concrete under them, a floor forgotten.
        let [mut wide, mut thin, mut flat, mut bare] = [(); 4].map(|()| d.clone());
        let [mut sparse, mut weak, mut near, mut open] = [(); 4].map(|()| d.clone());
        for l in wide.lines.iter_mut().flat_map(|l| &mut l.spans) {
            l.ties.near_mm *= 3;
            l.ties.between_mm *= 3;
        }
        for l in &mut thin.lines {
            l.bottom_d_mm = 6;
        }
        for l in &mut flat.lines {
            (l.over_mm, l.under_mm) = (25, 25);
        }
        bare.lines.pop();
        for p in &mut sparse.plates {
            p.step_mm *= 3;
        }
        for p in &mut weak.plates {
            p.d_mm = 6;
        }
        for p in &mut near.plates {
            p.under_mm = Real(10.0);
        }
        open.plates.pop();
        let has = |d: &Design, code: Code, word: &str| {
            let found = codes(d, &p);
            assert!(
                found.iter().any(|(c, w)| *c == code && w == word),
                "{name}, {word}: {found:?}"
            );
        };
        has(&wide, Code::DetailingViolation, "step");
        has(&thin, Code::UtilOver, "strength");
        has(&thin, Code::DetailingViolation, "thin");
        has(&flat, Code::DetailingViolation, "joint");
        has(&bare, Code::DetailingViolation, "least");
        has(&sparse, Code::DetailingViolation, "far");
        has(&sparse, Code::UtilOver, "strength");
        has(&weak, Code::UtilOver, "strength");
        has(&near, Code::DetailingViolation, "cover");
        // The upper net pressed down onto the bars of the beams, and a net too thick for the
        // slab: concrete does not pass between it and the lower one.
        let [mut low, mut thick] = [(); 2].map(|()| d.clone());
        for p in low.plates.iter_mut().filter(|p| !p.raft) {
            p.over_mm = Real(p.over_mm.0 + 15.0);
        }
        for p in thick.plates.iter_mut().filter(|p| !p.raft) {
            p.d_mm = 25;
        }
        has(&low, Code::DetailingViolation, "joint");
        has(&thick, Code::DetailingViolation, "gap");
        has(&open, Code::DetailingViolation, "least");
        // A flight with a third of the bars along its bottom; a raft whose nets lie so deep in it
        // that its columns go through.
        let mut stair = d.clone();
        for f in &mut stair.flights {
            f.step_mm *= 3;
        }
        has(&stair, Code::UtilOver, "strength");
        let mut deep = d.clone();
        for p in deep.plates.iter_mut().filter(|p| p.raft) {
            p.under_mm = Real(260.0);
        }
        if deep != d {
            has(&deep, Code::UtilOver, "punch");
        }
        // A cap with a third of its bars, one with thin ones, bars that are held by too little
        // concrete, a cap forgotten; thick bars in a column its cap is too low for; piles let
        // stand where the frame does not hold them. A pile with no wires to press it is
        // stronger, one pressed too much holds nothing more.
        if d.caps.is_empty() {
            continue;
        }
        let [mut few, mut fine, mut shallow, mut without] = [(); 4].map(|()| d.clone());
        for c in &mut few.caps {
            c.n = c.n.map(|n| n.div_ceil(3).max(2));
        }
        for c in &mut fine.caps {
            c.d_mm = 6;
        }
        for c in &mut shallow.caps {
            c.up_mm += 30;
        }
        without.caps.pop();
        has(&few, Code::DetailingViolation, "least");
        has(&few, Code::DetailingViolation, "far");
        has(&fine, Code::DetailingViolation, "least");
        has(&shallow, Code::DetailingViolation, "cover");
        has(&without, Code::DetailingViolation, "least");
        let mut stout = d.clone();
        for c in &mut stout.columns {
            c.bars.d_mm = 40;
        }
        has(&stout, Code::DetailingViolation, "foot");
        let mut astray = d.clone();
        for c in &mut astray.caps {
            c.off_mm *= 5;
        }
        has(&astray, Code::DetailingViolation, "aside");
        let mut pressed = d.clone();
        for q in &mut pressed.piles {
            q.wires_mpa = Real(17.0);
        }
        has(&pressed, Code::UtilOver, "strength");
    }
}

/// The same house gets the same bars, to the last digit, each time they are chosen and laid.
#[test]
fn rebar_deterministic() {
    let root = xtask::workspace_root();
    for name in SAMPLES {
        let [a, b] = [(); 2].map(|()| designed(&root, name).unwrap());
        assert_eq!(a.design, b.design, "{name}");
        let [a, b] = [a, b].map(|d| to_canonical(&d.rebar).unwrap());
        assert!(a == b, "{name}: two lists of bars");
    }
}

/// The check `bars` shares no code with what laid the bars: it finds nothing in those of the
/// samples, and finds every one of the ways to spoil them.
#[test]
fn every_bar_of_the_samples_is_right() {
    for name in SAMPLES {
        let all = designed(&xtask::workspace_root(), name).unwrap();
        let (p, r) = (&all.p, &all.rebar);
        let rules = |r: &Rebar| -> Vec<String> {
            let beside = Beside {
                design: Some(&all.design),
                rebar: Some(r),
                forces: Some(&all.forces),
                ..Beside::default()
            };
            let found = verify_in(p, Some(Scope::Design), beside).unwrap();
            assert_eq!(found.checks_run, ["schema", "design", "bars"]);
            let rule = |i: &sikkatu_model::Issue| {
                assert_eq!(i.code, Code::DetailingViolation, "{i:?}");
                i.data.as_ref().unwrap()["rule"]
                    .as_str()
                    .unwrap()
                    .to_string()
            };
            found.issues.iter().map(rule).collect()
        };
        assert_eq!(rules(r), Vec::<String>::new(), "{name}");
        let has = |r: &Rebar, word: &str, what: &str| {
            let found = rules(r);
            let is = found.iter().any(|w| w == word);
            assert!(is, "{name}: {what}: {word} is not in {found:?}");
        };
        let of = |role: Role| r.sets.iter().position(|s| s.role == role).unwrap();
        // One set of a role is changed in a copy.
        let with = |role: Role, change: &dyn Fn(&mut BarSet)| {
            let mut r = r.clone();
            change(&mut r.sets[of(role)]);
            r
        };
        // And the bars of one position.
        let bent = |role: Role, change: &dyn Fn(&mut Position)| {
            let mut r = r.clone();
            let pos = r.sets[of(role)].pos as usize;
            change(&mut r.positions[pos - 1]);
            r
        };

        // The numbers of the file: one bar more in a position, one bar less to buy, a bar of
        // the shop cut into more than there is of it.
        let [mut more, mut less, mut cut] = [(); 3].map(|()| r.clone());
        more.positions[0].n += 1;
        less.summary.buy[0].n -= 1;
        cut.cuts[0].stock_mm -= 1000;
        for (r, what) in [(more, "more"), (less, "less"), (cut, "cut")] {
            has(&r, "list", what);
        }
        // Two bars of a part with one number.
        let one = with(Role::NetBottom, &|s| s.id = s.id.replace(".b1", ".b2"));
        has(&one, "list", "one number");
        // Stirrups bent round something thin.
        let tight = bent(Role::Tie, &|p| p.mandrel_mm = Some(Real(p.d_mm as f64)));
        has(&tight, "bend", "tight");
        // The lower net of a slab, or of the raft, let down onto the forms; the bars at the
        // bottom of a beam moved into the leg of its stirrups.
        let low = with(Role::NetBottom, &|s| s.at_mm[2].0 -= 30.0);
        has(&low, "outside", "low");
        let aside = with(Role::Bottom, &|s| {
            let across = [s.x[1].0.abs(), s.x[0].0.abs()];
            (0..2).for_each(|k| s.at_mm[k].0 += 15.0 * across[k]);
        });
        has(&aside, "through", "aside");
        // Two bars of a net side by side with 15 mm between them.
        let near = with(Role::NetBottom, &|s| {
            s.places_mm[1].0 = s.places_mm[0].0 + 25.0;
        });
        has(&near, "gap", "near");
        // A column whose bars end under the beams of its roof, and one whose bars hang over its
        // foundation; one without a bar in a corner.
        let shorter = bent(Role::Column, &|p| {
            // Its longest part lies along X; the free end of it is its top.
            let side = |w: &[[Real; 3]]| (w[1][0].0 - w[0][0].0).abs() > 1500.0;
            let long = p.axis_mm.windows(2).position(side).unwrap();
            let (top, on) = if long == 0 { (0, 1) } else { (long + 1, long) };
            let up = (p.axis_mm[top][0].0 - p.axis_mm[on][0].0).signum();
            p.axis_mm[top][0].0 -= 900.0 * up;
            p.length_mm -= 900;
        });
        has(&shorter, "short", "shorter");
        let mut hung = r.clone();
        for s in hung.sets.iter_mut().filter(|s| s.role == Role::Column) {
            s.at_mm[2].0 += 500.0;
        }
        has(&hung, "foot", "hung");
        let gone = with(Role::Column, &|s| s.places_mm.clear());
        has(&gone, "missing", "gone");
        has(&gone, "loose", "gone");
        // Every second stirrup of a beam and of a column forgotten, and of the bars of a net.
        let halved = |s: &mut BarSet| {
            let every = s.places_mm.iter().step_by(2);
            s.places_mm = every.copied().collect();
        };
        has(&with(Role::Tie, &halved), "step", "ties");
        has(&with(Role::ColumnTie, &halved), "step", "column ties");
        has(&with(Role::NetBottom, &halved), "far", "net");
        // Two bars that go on in place of each other pulled apart by 200 mm.
        if r.summary.laps > 0 {
            let reach = |s: &BarSet, k: usize| {
                let line = s.axis(r.position(s.pos).unwrap(), 0);
                let of = line.iter().map(|p| p[k]);
                [
                    of.clone().fold(f64::MAX, f64::min),
                    of.fold(f64::MIN, f64::max),
                ]
            };
            // Those of the raft.
            let nets = r.sets.iter().enumerate();
            let nets = nets.filter(|(_, s)| s.role == Role::NetBottom && s.part() == "ftg-1");
            let nets: Vec<(usize, &BarSet)> = nets.collect();
            let next = nets.iter().find_map(|(_, a)| {
                let k = usize::from(a.x[0].0.abs() < 0.5);
                let end = reach(a, k)[1];
                let on = |b: &BarSet| {
                    let [from, to] = reach(b, k);
                    let aside = (reach(a, 1 - k)[0] - reach(b, 1 - k)[0]).abs();
                    aside < 60.0 && from < end - 250.0 && end < to - 500.0
                };
                let found = nets.iter().find(|(_, b)| on(b) && b.id != a.id);
                found.map(|(j, _)| (*j, k))
            });
            let (j, k) = next.unwrap();
            let mut parted = r.clone();
            parted.sets[j].at_mm[k].0 += 200.0;
            has(&parted, "lap", "parted");
            // Every second bar of the net is lapped as far from its other end: turned as the bars
            // beside it lie, all of them are lapped in one place.
            let along = nets.iter().filter(|(_, s)| s.x[0].0.abs() > 0.5);
            let along: Vec<usize> = along.map(|(i, _)| *i).take(4).collect();
            let mut alike = r.clone();
            for (own, beside) in [(0, 2), (1, 3)] {
                let (own, beside) = (&r.sets[along[own]], &mut alike.sets[along[beside]]);
                (beside.x, beside.at_mm[0]) = (own.x, own.at_mm[0]);
            }
            has(&alike, "lap", "in one place");
        }
    }
}

/// A stair that stands nearer to a beam beside it than bars have room for: the strip of the floor
/// between that beam and the opening is 50 to 250 mm wide. The bars round the edge of the opening
/// end in the beam and not behind it, and along the edge lie as many as have a place.
#[test]
fn a_narrow_strip_beside_a_stair_has_its_bars() {
    let root = xtask::workspace_root();
    // The opening begins 750 mm from the face of the beam on its left.
    for strip in [50, 100, 150, 200, 250] {
        let nearer = |p: &mut Project| {
            let r = &mut p.arch.stairs[0].rect;
            for q in [&mut r.min, &mut r.max] {
                q.0 .0 -= 750 - strip;
            }
        };
        let p = xtask::solve::loaded_as(&root, "house-a", nearer).unwrap();
        let all = designed_of(p, "house-a").unwrap();
        let beside = Beside {
            design: Some(&all.design),
            rebar: Some(&all.rebar),
            forces: Some(&all.forces),
            ..Beside::default()
        };
        let found = verify_in(&all.p, Some(Scope::Design), beside)
            .unwrap()
            .issues;
        assert!(found.is_empty(), "{strip}: {found:?}");
    }
}

/// The outside walls of `house-a` are panels of a factory: the landing of its stair stands on two
/// posts on ledges of the grade beam (PR 5.4). The check that shares no code with what chose and
/// laid their bars finds nothing, and finds every one of the ways to spoil them.
#[test]
fn a_landing_stands_on_posts_with_their_bars() {
    let root = xtask::workspace_root();
    let panels = |p: &mut Project| {
        let of = p
            .lib
            .materials
            .iter_mut()
            .find(|m| m.id.as_str() == "mat-3");
        of.unwrap().kind = sikkatu_model::MaterialKind::Panel;
    };
    let p = xtask::solve::loaded_as(&root, "house-a", panels).unwrap();
    let all = designed_of(p, "house-a").unwrap();
    let of = all.design.flights[0].posts.as_ref().unwrap();
    assert_eq!((of.side_mm, of.ledges), (200, 2));
    // 10.2 kN of people come to the edge of the landing and 27 of concrete, half of it to a post,
    // and 1.5 the post weighs itself; with 1.2 and 1.1 to them.
    assert!((22.0..26.0).contains(&of.kn.0), "{of:?}");
    assert!(
        of.used.0 < 0.5 && of.edge_used.0 < 1.0 && of.ledge_used.0 < 0.5,
        "{of:?}"
    );
    let own = (&all.p, &all.design, &all.forces);
    type Whole<'a> = (&'a Project, &'a Design, &'a sikkatu_model::results::Forces);
    let found = |(p, design, forces): Whole, r: &Rebar| -> Vec<(String, String)> {
        let beside = Beside {
            design: Some(design),
            rebar: Some(r),
            forces: Some(forces),
            ..Beside::default()
        };
        let found = verify_in(p, Some(Scope::Design), beside).unwrap().issues;
        let one = |i: &sikkatu_model::Issue| {
            let data = i.data.as_ref().unwrap();
            let word = data.get("check").or(data.get("rule"));
            (
                i.ids[0].to_string(),
                word.unwrap().as_str().unwrap().to_string(),
            )
        };
        found.iter().map(one).collect()
    };
    let r = &all.rebar;
    assert_eq!(found(own, r), []);
    let has = |of: Whole, r: &Rebar, id: &str, word: &str| {
        let all = found(of, r);
        let is = all.iter().any(|(i, w)| i == id && w == word);
        assert!(is, "{id} {word} is not in {all:?}");
    };
    let sets = |role: Role| {
        let all = r.sets.iter().enumerate();
        all.filter(move |(_, s)| s.role == role).map(|(i, _)| i)
    };
    let with = |role: Role, change: &dyn Fn(&mut BarSet)| {
        let mut out = r.clone();
        change(&mut out.sets[sets(role).next().unwrap()]);
        out
    };
    // One of the two bars of a post is left out, and all of them end under the landing.
    let less = with(Role::Post, &|s| s.places_mm.truncate(1));
    has(own, &less, "str-1", "missing");
    let mut low = r.clone();
    for i in sets(Role::Post) {
        low.sets[i].at_mm[2].0 -= 250.0;
    }
    has(own, &low, "str-1", "missing");
    // Two of three stirrups are left out.
    let fewer = |s: &mut BarSet| {
        let every = s.places_mm.iter().step_by(3);
        s.places_mm = every.copied().collect();
    };
    has(own, &with(Role::PostTie, &fewer), "str-1", "step");
    // The bars along the edge of the landing: those across all of it are too few there. And those
    // round a post in its ledge.
    let none = |s: &mut BarSet| s.places_mm.clear();
    let mut bare = r.clone();
    for i in sets(Role::Edge) {
        if r.sets[i].part() == "str-1" {
            none(&mut bare.sets[i]);
        }
    }
    has(own, &bare, "str-1", "strength");
    has(own, &with(Role::Ledge, &none), "ftg-28", "missing");
    // Thin bars in the posts and along the edge; and twenty times as many people on the stair.
    let mut thin = r.clone();
    for role in [Role::Post, Role::Edge] {
        for i in sets(role) {
            let pos = thin.sets[i].pos as usize;
            thin.positions[pos - 1].d_mm = 6;
        }
    }
    has(own, &thin, "str-1", "thin");
    let mut heavy = all.p.clone();
    for l in heavy.loads.cases.iter_mut().flat_map(|c| &mut c.loads) {
        if let sikkatu_model::Load::Point { from, kn, .. } = l {
            if from.as_deref() == Some("str-1") {
                kn.0 *= 20.0;
            }
        }
    }
    let norms = sikkatu_norms::package(heavy.meta.norm_package.as_str()).unwrap();
    let forces = sikkatu_solve::analyse(&heavy, norms).unwrap().forces;
    let mut design = all.design.clone();
    design.scheme_hash = sikkatu_model::results::scheme_hash(&heavy, norms.hash()).unwrap();
    let mut bars = r.clone();
    bars.design = sikkatu_model::content_hash(&design).unwrap();
    let heavy = (&heavy, &design, &forces);
    has(heavy, &bars, "str-1", "strength");
    has(heavy, &bars, "str-1", "shear");
    has(heavy, &bars, "ftg-28", "strength");
}

/// The bars of `house-a` under the frame of its roof (PR 5.4), whose feet on the outer walls push
/// out with 8 kN each as those of rafters that lean do: those that were chosen for it are enough
/// and no stud meets a bar. Those chosen without the roof are not enough for it, and stirrups moved
/// into a stud are found.
#[test]
fn bars_hold_what_the_roof_brings() {
    let root = xtask::workspace_root();
    let (p, mut frame) = xtask::rafters::framed(&root, "steel").unwrap();
    let p = xtask::solve::with_loads(p, "house-a").unwrap();
    // Its weight does it, so it is there with every other load.
    for (foot, f) in frame.feet.iter().zip(&mut frame.brings.cases[0]) {
        f[1] += match foot.at[1] {
            4000 => -8.0,
            11_200 => 8.0,
            _ => 0.0,
        };
    }
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str()).unwrap();
    let forces = sikkatu_solve::analyse(&p, norms).unwrap().forces;
    let brought = sikkatu_solve::brought(&p, norms, &frame, &forces);
    let brought = brought.unwrap().unwrap();
    let hash = sikkatu_model::results::scheme_hash(&p, norms.hash()).unwrap();
    let made = |roof: Option<sikkatu_design::Over>| {
        let asks = sikkatu_design::Asks {
            forces: &forces,
            analysis: "solve-1",
            scheme_hash: &hash,
            roof,
        };
        sikkatu_design::reinforce(&p, asks, norms, None).unwrap()
    };
    let over = sikkatu_design::Over {
        frame: &frame,
        brought: &brought,
    };
    let ((plain, _), (held, bars)) = (made(None), made(Some(over)));
    let found = |d: &Design, r: Option<&Rebar>| -> Vec<(String, String)> {
        let beside = Beside {
            design: Some(d),
            rebar: r,
            forces: Some(&forces),
            brought: Some(&brought),
            rafters: Some(&frame),
            ..Beside::default()
        };
        let found = verify_in(&p, Some(Scope::Design), beside).unwrap().issues;
        let one = |i: &sikkatu_model::Issue| {
            let data = i.data.as_ref();
            let word = data.and_then(|d| d.get("check").or(d.get("rule")));
            let word = word.and_then(|w| w.as_str()).unwrap_or(i.code.as_str());
            let id = i.ids.first().map(|i| i.to_string());
            (id.unwrap_or_default(), word.to_string())
        };
        found.iter().map(one).collect()
    };
    assert_eq!(found(&held, Some(&bars)), []);
    // It says which roof it is for: the one without it is for another house.
    let stale = [(String::new(), "stale-design".to_string())];
    assert_eq!(found(&plain, None), stale);
    let mut without = plain;
    without.roof.clone_from(&held.roof);
    let weak = found(&without, None);
    assert!(weak.iter().any(|(_, w)| w == "strength"), "{weak:?}");
    // The bars at the top of the beams, and their stirrups, are moved aside until one meets a stud.
    for (role, along) in [(Role::Top, false), (Role::Tie, true)] {
        let mut meets = Vec::new();
        for by in [10.0, 20.0, 30.0, 40.0, 50.0, 60.0] {
            let mut moved = bars.clone();
            for s in moved.sets.iter_mut().filter(|s| s.role == role) {
                let way = match along {
                    true => [s.along[0].0, s.along[1].0],
                    false => [s.x[1].0, s.x[0].0],
                };
                (0..2).for_each(|k| s.at_mm[k].0 += by * way[k]);
            }
            meets.extend(found(&held, Some(&moved)));
        }
        let studs = meets.iter().filter(|(_, w)| w == "stud").count();
        assert!(studs > 0, "{role:?}: {meets:?}");
    }
}

/// What the piles of a cap bring to the frame when they stand aside: the foot of its column is
/// turned by no more than the load by its distance, the beams beside it take a part of that, and
/// all the piles gone one way bring as many roots more as there are of them.
#[test]
fn a_cap_turns_the_frame() {
    let all = designed(&xtask::workspace_root(), "house-a").unwrap();
    let (p, forces) = (all.p, all.forces);
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str()).unwrap();
    let acts = Acts::new(&p, &forces, norms, None).unwrap();
    let caps = caps(&p, &forces, &acts.ends, |_| Ok("B25")).unwrap();
    assert_eq!(caps.len(), 12);
    // The most a place of a part gets, in the plane along X and along Y.
    let most = |now: &Run, was: &Run, at: usize| -> [f64; 2] {
        let of = now.places[at].strength.iter();
        of.zip(&was.places[at].strength)
            .fold([0.0; 2], |a: [f64; 2], (now, was)| {
                [
                    a[0].max(now.side[1] - was.side[1]),
                    a[1].max(now.m[1] - was.m[1]),
                ]
            })
    };
    for cap in &caps {
        let strayed = |one_way: bool| aside(&p, &acts, from_ref(cap), norms, 1.0, &[one_way]);
        let (own, all) = (strayed(false), strayed(true));
        let roots = (cap.piles.len() as f64).sqrt();
        let under = |c: usize| cap.piles.iter().map(|q| q.up[c]).sum::<f64>();
        let load = (0..acts.ends.strength.len()).map(under);
        let turns = load.fold(0.0, f64::max) * cap.room(norms.details().cover.ground);
        assert!(turns > 0.0);
        let column = p.structure.columns[cap.post].id.as_str();
        let mut beams = 0.0;
        for ((was, own), all) in acts.runs.iter().zip(&own.runs).zip(&all.runs) {
            let mut here = 0.0f64;
            for at in 0..was.places.len() {
                let (a, b) = (most(own, was, at), most(all, was, at));
                for k in [0usize, 1] {
                    assert!((b[k] - a[k] * roots).abs() <= 1e-6 * turns, "{}", was.id);
                    here = here.max(b[k]);
                }
            }
            if was.id == column {
                let foot = most(all, was, 0);
                assert!(
                    foot.iter()
                        .all(|v| *v > 0.1 * turns && *v <= turns * 1.000_001),
                    "{column}: {foot:?} of {turns}"
                );
            } else {
                beams += here;
            }
        }
        assert!(beams > 0.1 * turns && beams < 2.0 * turns, "{column}");
    }
}

/// A house whose piles did not go down where they were drawn: each as far aside as the design
/// lets it be, each its own way. The house is analysed again as it stands, and the bars chosen
/// for the house on paper are enough: nothing has to be changed. When all of them stray to one
/// side no beam is asked for more than it can hand over to its neighbours.
#[test]
fn piles_may_stand_aside() {
    let all = designed(&xtask::workspace_root(), "house-a").unwrap();
    let (p, mut d) = (all.p, all.design);
    let off = d.summary.piles_off_mm.unwrap();
    assert!(off >= 75, "{off}");
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str()).unwrap();
    // The ways of the piles: all of them one of four, then each its own.
    for round in 0..8usize {
        let mut q = p.clone();
        for (i, x) in q.structure.piles.iter_mut().enumerate() {
            let way = if round < 4 {
                round
            } else {
                (i * i + round * i) % 4
            };
            let (dx, dy) = [(off, 0), (-off, 0), (0, off), (0, -off)][way];
            (x.x_mm.0, x.y_mm.0) = (x.x_mm.0 + dx, x.y_mm.0 + dy);
        }
        let forces = sikkatu_solve::analyse(&q, norms).unwrap().forces;
        d.scheme_hash = sikkatu_model::results::scheme_hash(&q, norms.hash()).unwrap();
        let beside = Beside {
            design: Some(&d),
            forces: Some(&forces),
            ..Beside::default()
        };
        let mut found = verify_in(&q, Some(Scope::Design), beside).unwrap().issues;
        // What the design says is used of its parts it says of the house on paper.
        let said = |i: &sikkatu_model::Issue| i.data.as_ref().is_some_and(|d| d["rule"] == "said");
        found.retain(|i| !said(i));
        let used = |i: &sikkatu_model::Issue| i.data.as_ref()?.get("used")?.as_f64();
        let most = if round < 4 { 1.3 } else { 1.0 };
        for i in &found {
            assert!(used(i).is_some_and(|u| u <= most), "{round}: {i:?}");
        }
    }
}

/// What makes the bars easy to tie and hard to spoil, in the files of both samples: few
/// diameters no eye takes for one another, bars only of these, a second row and the other
/// direction where they pass each other, shear stronger than bending, strength left after every
/// mistake.
#[test]
fn the_rules_of_the_bars_hold() {
    let own = sikkatu_design::practice::practice();
    for name in SAMPLES {
        let file = xtask::workspace_root().join(format!("tests/design/{name}.design.json"));
        let d: Design = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let set = &d.steel.diameters_mm;
        assert!(!set.is_empty() && set.len() <= own.main.kinds, "{set:?}");
        assert!(set[0] >= own.main.least_mm, "{set:?}");
        let apart = |w: &[i64]| w[1] - w[0] >= own.main.apart_mm;
        assert!(set.windows(2).all(apart), "{set:?}");

        let mut used = std::collections::BTreeSet::new();
        for c in &d.columns {
            assert!(c.used.0 <= 1.0 && c.shear.0 <= 1.0, "{name}: {}", c.id);
            assert_eq!(c.bars.n % 4, 0, "the same bars at every side");
            used.insert(c.bars.d_mm);
        }
        for l in &d.lines {
            let more = l.supports.iter().filter_map(|s| s.more);
            let more: Vec<_> = more.chain(l.spans.iter().filter_map(|s| s.more)).collect();
            used.extend([l.top_d_mm, l.bottom_d_mm]);
            used.extend(more.iter().map(|m| m.d_mm));
            assert_eq!(l.supports.len(), l.spans.len() + 1);
            // Two bars go on over every column, at the bottom and at the top: no less of the steel
            // of a span than a quarter and of that over a support than a sixth, by which a beam
            // hangs on when what is under it is lost (ACI 318, 9.7.7; PR 5.4).
            let steel = |n: u32, d: i64| f64::from(n) * (d * d) as f64;
            let part = |d: i64, more: Option<sikkatu_model::design::MoreBars>| {
                let two = steel(2, d);
                two / (two + more.map_or(0.0, |m| steel(m.n, m.d_mm)))
            };
            for s in &l.spans {
                assert!(part(l.bottom_d_mm, s.more) >= 0.25, "{name}: {}", s.id);
            }
            for s in &l.supports {
                assert!(part(l.top_d_mm, s.more) >= 1.0 / 6.0, "{name}: {s:?}");
            }
            for s in &l.spans {
                let faces = s.top.iter().chain([&s.bottom]).flatten();
                let fits =
                    |f: &sikkatu_model::design::FaceUsed| f.used.0 <= 1.0 && f.crack.0 <= 1.0;
                assert!(faces.clone().all(fits), "{name}: {}", s.id);
                // Up to so many times the load the beam bends before it is sheared. Its stirrups
                // hold what twists it as well, up to a half of what they can, and that is counted once.
                let bends = s
                    .bends_at
                    .map_or(own.beam.warns, |b| b.0.min(own.beam.warns));
                assert!(s.ties.used.0 * bends <= 1.5, "{name}: {}", s.id);
            }
        }
        assert_eq!(used.into_iter().collect::<Vec<_>>(), *set, "{name}");
        // Over the ground and in it: at the top the bars along X lie over those along Y, and
        // between the two rows of a face there is room for a bar that crosses there. At the
        // bottom those along X go over the beams that are as high as they are.
        for grade in [false, true] {
            let of = |x: bool| {
                let here = d.lines.iter().filter(move |l| l.along_x == x);
                here.filter(move |l| l.spans[0].id.starts_with("ftg") == grade)
            };
            for x in of(true) {
                for y in of(false) {
                    let apart = y.over_mm - x.over_mm;
                    assert!(apart > 0 && x.under_mm >= y.under_mm, "{name}");
                    assert!(x.row_mm.min(y.row_mm) >= 2 * apart, "{name}");
                }
            }
        }

        // The nets: of the diameters and the steps there are, of one kind but for a raft, every
        // slab of the house in one of them and none in two.
        let net = &own.net;
        let mut slabs = Vec::new();
        for p in &d.plates {
            assert!(net.steps_mm.contains(&p.step_mm), "{name}: {}", p.step_mm);
            assert!(p.d_mm >= net.least_mm, "{name}: {}", p.d_mm);
            for s in &p.slabs {
                let all = s.bottom.iter().chain(&s.top);
                assert!(all.clone().all(|u| u.used.0 <= 1.0 && u.crack.0 <= 1.0));
                assert!(s.shear.0 <= 1.0 && s.punched.iter().all(|x| x.used.0 <= 1.0));
                assert_eq!(s.punched.len(), if p.raft { 2 } else { 0 });
                slabs.push(s.id.as_str());
            }
        }
        slabs.sort_unstable();
        assert!(slabs.windows(2).all(|w| w[0] != w[1]) && !slabs.is_empty());
        let of_floors = d.summary.nets.iter().filter(|n| !n.raft).count();
        assert!(of_floors <= 1 && d.summary.nets.len() <= 2, "{name}");
        // A house on a raft has no other floor on the ground.
        assert_eq!(d.ground.is_some(), !d.plates.iter().any(|p| p.raft));
        for f in &d.flights {
            assert!(f.used.0 <= 1.0 && f.crack.0 <= 1.0, "{name}: {}", f.id);
        }
        // The caps: on as many piles the same bars, under one mark; every pile holds by its
        // concrete alone.
        let mut kinds = std::collections::BTreeMap::new();
        for c in &d.caps {
            let of = [c.used, c.crack, c.shear, c.punch, c.foot];
            assert!(of.iter().all(|u| u.0 <= 1.0), "{name}: {}", c.id);
            let bars = |x: bool| if x == c.lower_x { c.n[0] } else { c.n[1] };
            let built = (c.d_mm, [bars(true), bars(false)], c.rings, c.mark);
            assert_eq!(
                *kinds.entry(c.piles).or_insert(built),
                built,
                "{name}: {}",
                c.id
            );
        }
        assert_eq!(kinds.len(), d.summary.caps.len());
        assert_eq!(
            d.summary.piles_off_mm,
            d.caps.iter().map(|c| c.off_mm).min()
        );
        assert!(!d.piles.is_empty() && d.piles.iter().all(|q| q.used.0 <= 1.0));

        let left = d.columns.iter().flat_map(|c| c.left.values());
        let spans = d.lines.iter().flat_map(|l| &l.spans);
        let left = left.chain(spans.flat_map(|s| s.left.values()));
        let slabs = d.plates.iter().flat_map(|p| &p.slabs);
        let left = left.chain(slabs.flat_map(|s| s.left.values()));
        let left = left.chain(d.flights.iter().flat_map(|f| f.left.values()));
        let left = left.chain(d.caps.iter().flat_map(|c| c.left.values()));
        assert!(
            left.clone().count() > 100 && left.clone().all(|v| v.0 >= 1.0),
            "{name}"
        );
        let least = left.map(|v| v.0).fold(f64::INFINITY, f64::min);
        assert_eq!(d.summary.forgives.unwrap().carries.0, least, "{name}");
    }
}
