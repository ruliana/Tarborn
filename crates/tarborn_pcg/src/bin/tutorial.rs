//! Checks the hand-made tutorial stage, and draws it:
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin tutorial             # check every piece with the bots
//! cargo run --release -p tarborn_pcg --bin tutorial -- map      # the whole stage as text
//! cargo run --release -p tarborn_pcg --bin tutorial -- map 03   # one piece (by id prefix)
//! cargo run --release -p tarborn_pcg --bin tutorial -- svg out.svg   # the stage as a picture
//! ```
//!
//! For each piece the planner bot starts just inside the way in and looks
//! for a way to just inside the way out. Every piece must be passable, and
//! passable only with the moves it teaches: for each move in a piece's
//! `needs`, a bot that may not use that move must fail. The pieces that need
//! enemies are checked the same way with the pacifist bot.

use std::fmt::Write as _;

use glam::Vec2;
use tarborn_pcg::tutorial::{Skill, Span, Tutorial};
use tarborn_pcg::{BeatParams, ChunkParams, Planner, PlannerParams, assets_dir};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let assets = assets_dir();
    // TARBORN_TUTORIAL_DIR tries pieces from another folder.
    let dir = std::env::var("TARBORN_TUTORIAL_DIR")
        .map_or_else(|_| assets.join("tutorial"), std::path::PathBuf::from);
    let tutorial = match Tutorial::load(&dir, &ChunkParams::default()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    match args.first().map(String::as_str) {
        Some("map") => map(&tutorial, args.get(1)),
        Some("ladder") => ladder(&tutorial, args.get(1)),
        Some("trace") => trace(&tutorial, args.get(1), args.get(2)),
        Some("svg") => svg(
            &tutorial,
            args.get(1).map_or("tutorial.svg", String::as_str),
        ),
        _ => {
            if !check(&tutorial, args.first()) {
                std::process::exit(1);
            }
        }
    }
}

/// Runs the bots on every piece (or the one whose id starts with `only`).
/// The moves taught so far are what a piece is checked with: it must be
/// passable with them, and, if it teaches a move, not without that move.
fn check(tutorial: &Tutorial, only: Option<&String>) -> bool {
    let params = PlannerParams::load(&assets_dir().join("pcg/planner.ron")).unwrap_or_default();
    let beats = BeatParams::load(&assets_dir().join("pcg/beats.ron")).unwrap_or_default();
    let stage = tutorial.chunk.sealed(1.0);
    let spans: Vec<(usize, &Span)> = tutorial
        .spans
        .iter()
        .enumerate()
        .filter(|(_, s)| only.is_none_or(|o| s.id.starts_with(o.as_str())))
        .collect();
    // Each piece is its own search: run them side by side.
    let reports: Vec<(String, bool)> = std::thread::scope(|scope| {
        let handles: Vec<_> = spans
            .iter()
            .map(|&(index, span)| {
                let (params, beats, stage) = (&params, &beats, &stage);
                scope.spawn(move || {
                    let known: Vec<Skill> = tutorial.spans[..=index]
                        .iter()
                        .flat_map(|s| s.skills.clone())
                        .collect();
                    let before: Vec<Skill> = known
                        .iter()
                        .copied()
                        .filter(|k| !span.skills.contains(k))
                        .collect();
                    let planner_for = |skills: &[Skill]| {
                        let mut p = params.clone();
                        p.macros = Skill::macros(skills, &params.macros);
                        // Without Enemies among the skills, the bot may not
                        // use one.
                        Planner::new(p, beats.clone()).with_pacifist(!skills.contains(&Skill::Enemies))
                    };
                    let mut ok = true;
                    let mut line = format!("{:<20} {}", span.id, span.teaches);
                    let planner = planner_for(&known);
                    let settled = planner.settle(&stage.sim_at(span.start));
                    let plan = planner.plan(&settled, planner.goal(span.finish));
                    match plan.quickest() {
                        Some(s) => {
                            let kinds: Vec<String> =
                                s.beat_kinds().iter().map(|k| format!("{k:?}")).collect();
                            let _ = write!(
                                line,
                                "\n    ✓ passes in {:.1} s with {known:?}; holds up on {:.0}% of enemy changes; beats {}",
                                s.ticks as f32 / 120.0,
                                s.pass_rate * 100.0,
                                kinds.join(" ")
                            );
                            if !s.passes(params) {
                                ok = false;
                                let _ = write!(line, "\n    ✗ too fragile against enemy changes");
                            }
                        }
                        None => {
                            ok = false;
                            let _ = write!(
                                line,
                                "\n    ✗ can't be passed with {known:?} (closest {:.1} m)",
                                plan.closest
                            );
                        }
                    }
                    if span.required {
                        let planner = planner_for(&before);
                        let settled = planner.settle(&stage.sim_at(span.start));
                        if planner
                            .search(&settled, planner.goal(span.finish), Default::default())
                            .reached()
                        {
                            ok = false;
                            let _ = write!(line, "\n    ✗ passes without {:?}", span.skills);
                        } else {
                            let _ = write!(line, "\n    ✓ can't be passed without {:?}", span.skills);
                        }
                    }
                    (line, ok)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("search"))
            .collect()
    });
    for (line, _) in &reports {
        println!("{line}");
    }
    reports.iter().all(|(_, ok)| *ok)
}

fn map(tutorial: &Tutorial, only: Option<&String>) {
    let chunk = &tutorial.chunk;
    let (mut min, mut max) = chunk.bounds;
    if let Some(span) =
        only.and_then(|o| tutorial.spans.iter().find(|s| s.id.starts_with(o.as_str())))
    {
        (min, max) = span.bounds;
    }
    let step = Vec2::new(0.5, 1.0);
    let level = chunk.level();
    let hazards: Vec<_> = chunk
        .hazards
        .iter()
        .map(tarborn_pcg::Shape::solid)
        .collect();
    let mut y = max.y - step.y * 0.5;
    while y > min.y {
        let mut line = String::new();
        let mut x = min.x + step.x * 0.5;
        while x < max.x {
            let p = Vec2::new(x, y);
            let notice = tutorial
                .notices
                .iter()
                .find(|(_, n)| (n.at + Vec2::Y - p).abs().max_element() < 0.6);
            let c = if let Some((number, _)) = notice {
                char::from_digit(*number as u32 % 36, 36).unwrap_or('?')
            } else if tutorial
                .spans
                .iter()
                .any(|s| (p - s.start).abs().max_element() < 0.5)
            {
                '>'
            } else if chunk
                .enemies
                .iter()
                .any(|e| (e.at - p).abs().max_element() < 0.8)
            {
                'e'
            } else if hazards.iter().any(|s| s.penetration(p, 0.0).is_some()) {
                '^'
            } else if level.solids.iter().any(|s| s.penetration(p, 0.0).is_some()) {
                '#'
            } else {
                ' '
            };
            line.push(c);
            x += step.x;
        }
        println!("{}", line.trim_end());
        y -= step.y;
    }
}

/// The stage as an SVG, one row per piece, for looking at the shapes.
fn svg(tutorial: &Tutorial, path: &str) {
    let chunk = &tutorial.chunk;
    let (min, max) = chunk.bounds;
    let scale = 12.0;
    let mut out = String::new();
    let (w, h) = ((max.x - min.x) * scale, (max.y - min.y) * scale);
    let _ = writeln!(
        out,
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'><rect width='100%' height='100%' fill='#e8e4dc'/>"
    );
    let pt = |p: Vec2| format!("{:.1},{:.1}", (p.x - min.x) * scale, (max.y - p.y) * scale);
    let poly = |out: &mut String, shape: &tarborn_pcg::Shape, fill: &str| {
        let s = shape.solid();
        let pts: Vec<String> = s.vertices.iter().map(|v| pt(*v)).collect();
        let _ = writeln!(
            out,
            "<polygon points='{}' fill='{fill}' stroke='{fill}' stroke-width='0.6'/>",
            pts.join(" ")
        );
    };
    for s in &chunk.solids {
        poly(&mut out, s, "#1b1b1f");
    }
    for s in &chunk.hazards {
        poly(&mut out, s, "#d33");
    }
    for e in &chunk.enemies {
        let _ = writeln!(
            out,
            "<circle cx='{}' cy='{}' r='{}' fill='#e7a'/>",
            pt(e.at).split(',').next().unwrap_or("0"),
            pt(e.at).split(',').nth(1).unwrap_or("0"),
            0.8 * scale
        );
    }
    for (n, notice) in &tutorial.notices {
        let at = pt(notice.at + Vec2::Y * 1.2);
        let _ = writeln!(
            out,
            "<text x='{}' y='{}' font-size='16' fill='#16a'>{n}</text>",
            at.split(',').next().unwrap_or("0"),
            at.split(',').nth(1).unwrap_or("0")
        );
    }
    for span in &tutorial.spans {
        let a = pt(Vec2::new(span.bounds.0.x, span.bounds.1.y));
        let _ = writeln!(
            out,
            "<text x='{}' y='{}' font-size='11' fill='#555'>{}</text>",
            a.split(',').next().unwrap_or("0"),
            a.split(',')
                .nth(1)
                .unwrap_or("0")
                .parse::<f32>()
                .unwrap_or(0.0)
                + 12.0,
            span.id
        );
    }
    let _ = writeln!(out, "</svg>");
    std::fs::write(path, out).expect("write svg");
    println!("wrote {path}");
}

/// Prints where the bot's quickest way through a piece goes, every quarter
/// second, when it may use only the skills taught so far (or, with a third
/// argument, only the skills before the piece's own).
fn trace(tutorial: &Tutorial, only: Option<&String>, before: Option<&String>) {
    let params = PlannerParams::load(&assets_dir().join("pcg/planner.ron")).unwrap_or_default();
    let beats = BeatParams::load(&assets_dir().join("pcg/beats.ron")).unwrap_or_default();
    let stage = tutorial.chunk.sealed(1.0);
    let Some((index, span)) = tutorial
        .spans
        .iter()
        .enumerate()
        .find(|(_, s)| only.is_some_and(|o| s.id.starts_with(o.as_str())))
    else {
        eprintln!("no such piece");
        return;
    };
    let mut known: Vec<Skill> = tutorial.spans[..=index]
        .iter()
        .flat_map(|s| s.skills.clone())
        .collect();
    if before.is_some() {
        known.retain(|k| !span.skills.contains(k));
    }
    let mut p = params.clone();
    p.macros = Skill::macros(&known, &params.macros);
    let planner = Planner::new(p, beats.clone()).with_pacifist(!known.contains(&Skill::Enemies));
    let start = planner.settle(&stage.sim_at(span.start));
    let plan = planner.search(&start, planner.goal(span.finish), Default::default());
    let Some(solution) = plan.quickest() else {
        println!(
            "no way through with {known:?} (closest {:.1} m)",
            plan.closest
        );
        return;
    };
    let mut sim = start.clone();
    let mut last = tarborn_pcg::Buttons::NONE;
    for tick in 0..solution.ticks {
        let now = solution.tape.buttons_at(tick);
        sim.step(tarborn_pcg::tape::intent(now, last));
        last = now;
        if tick % 30 == 0 {
            let c = sim.blob.center();
            println!(
                "{:5.2} s  at ({:6.1}, {:5.1})  speed {:4.1}  {}{}{}",
                tick as f32 / 120.0,
                c.x - span.entry.x,
                c.y - span.entry.y,
                sim.blob.velocity().length(),
                if now.jump { "J" } else { "." },
                if now.grip { "G" } else { "." },
                if now.dir.x > 0.0 {
                    ">"
                } else if now.dir.x < 0.0 {
                    "<"
                } else {
                    "."
                },
            );
        }
    }
}

/// For each piece, which sets of moves can pass it: the quickest way to
/// find how hard an obstacle really is.
fn ladder(tutorial: &Tutorial, only: Option<&String>) {
    let mut params = PlannerParams::load(&assets_dir().join("pcg/planner.ron")).unwrap_or_default();
    // Quick, not thorough: a "no" here means no way was found fast.
    params.iterations = 80;
    params.tick_budget = 900;
    let beats = BeatParams::load(&assets_dir().join("pcg/beats.ron")).unwrap_or_default();
    let stage = tutorial.chunk.sealed(1.0);
    let sets: [(&str, &[Skill]); 5] = [
        ("roll", &[Skill::Roll]),
        ("+jump", &[Skill::Roll, Skill::Jump]),
        ("+hold", &[Skill::Roll, Skill::Jump, Skill::HeldJump]),
        (
            "+grip",
            &[Skill::Roll, Skill::Jump, Skill::HeldJump, Skill::Grip],
        ),
        (
            "+burst",
            &[
                Skill::Roll,
                Skill::Jump,
                Skill::HeldJump,
                Skill::Grip,
                Skill::Burst,
            ],
        ),
    ];
    // Every piece and set of moves is its own search: run them side by side.
    let spans: Vec<_> = tutorial
        .spans
        .iter()
        .filter(|s| only.is_none_or(|o| s.id.starts_with(o.as_str())))
        .collect();
    let results: Vec<Vec<bool>> = std::thread::scope(|scope| {
        let handles: Vec<_> = spans
            .iter()
            .map(|span| {
                let (params, beats, stage) = (&params, &beats, &stage);
                scope.spawn(move || {
                    sets.iter()
                        .map(|(_, skills)| {
                            let mut p = params.clone();
                            p.macros = Skill::macros(skills, &params.macros);
                            let planner = Planner::new(p, beats.clone()).with_pacifist(true);
                            let settled = planner.settle(&stage.sim_at(span.start));
                            planner
                                .search(&settled, planner.goal(span.finish), Default::default())
                                .reached()
                        })
                        .collect()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("search"))
            .collect()
    });
    for (span, reached) in spans.iter().zip(results) {
        let mut line = format!("{:<18}", span.id);
        for ((name, _), yes) in sets.iter().zip(reached) {
            let _ = write!(line, "  {name}: {}", if yes { "yes" } else { "no " });
        }
        println!("{line}");
    }
}
