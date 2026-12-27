//! Compact editable ribbons. All positions and control points are in model cm.
use super::*;
use authoring::{instance, Connection, Path, Source};

pub(super) fn assemble(settings: &Settings) -> Result<(Assembly, GenerationStats)> {
    let mut s = Source::empty();
    s.settings = settings.normalized()?;
    s.settings.difficulty = "normal".into();
    let target = [10000, 16000, 24000][settings.length as usize];
    let side = if settings.seed % 2 == 0 { -1 } else { 1 };
    let action = settings.categories.iter().any(|id| id == "action");
    let rails = settings.categories.iter().any(|id| id == "gimmick");
    let offset = side * (140 + (settings.seed % 181) as i64);
    let width = 200;
    let turn = if side == 1 {
        "banked_hairpin"
    } else {
        "banked_hairpin_left"
    };
    for i in 0..2 {
        let mut p = instance(&format!("grid-{i}"), "straight", width);
        p.position_cm[2] = i * 800;
        s.instances.push(p);
    }
    // Each banked return includes two eight-metre approach tangents.
    let end = if settings.circuit {
        (target - 5714) / 2
    } else {
        target - 800
    };
    let mut approach = instance("runway", "free_curve", width);
    approach.control_points = vec![[0, 0, 1600], [0, 0, 1750], [0, 0, end - 150], [0, 0, end]];
    s.instances.push(approach);
    if settings.circuit {
        let mut north = instance("north", turn, width);
        north.position_cm[2] = end;
        s.instances.push(north);
        let x = side * 800;
        let mut back = instance("esses", "free_curve", width);
        let h = if action { 55 } else { 0 };
        back.control_points = vec![
            [x, 0, end],
            [x, 0, end * 5 / 6],
            [x + offset, h, end * 2 / 3],
            [x + offset, h, end / 2],
            [x + offset, h, end / 3],
            [x, 0, end / 6],
            [x, 0, 0],
        ];
        s.instances.push(back);
        let mut south = instance("south", turn, width);
        south.rotation_mdeg[1] = 180000;
        south.position_cm[0] = x;
        s.instances.push(south);
    } else {
        let mut last = instance("finish", "straight", width);
        last.position_cm[2] = end;
        s.instances.push(last);
        let mut points = vec![[0, 0, 1600]];
        let n = (end - 1600) / 1800;
        for i in 1..=n {
            let z = 1600 + (end - 1600) * i / n;
            let middle = i > 1 && i < n;
            let x = if middle {
                offset * if i % 2 == 0 { 1 } else { -1 }
            } else {
                0
            };
            let h = if action && middle && i % 3 == 0 {
                65
            } else {
                0
            };
            let [a, b, c] = *points.last().unwrap();
            points.extend([[a, b, c + 600], [x, h, z - 600], [x, h, z]]);
        }
        s.instances[2].control_points = points;
    }
    let ids: Vec<_> = s.instances.iter().map(|i| i.id.clone()).collect();
    s.connections = ids
        .iter()
        .zip(ids.iter().cycle().skip(1))
        .take(ids.len() - usize::from(!settings.circuit))
        .map(|(a, b)| Connection {
            from: a.clone(),
            to: b.clone(),
        })
        .collect();
    s.paths.push(Path {
        id: "main".into(),
        pieces: ids,
    });
    if action {
        let grid = authoring::piece(&s.instances[1])?;
        s.actions.push(authoring::Action {
            id: "hop".into(),
            kind: "jump_panel".into(),
            piece: "grid-1".into(),
            sample: grid.path.len() * 3 / 4,
            height_cm: 60,
            panel_width_percent: 50,
            panel_alignment: authoring::PanelAlignment::Right,
            landing: None,
        });
    }
    if rails {
        for (n, (x, a, b)) in [(46, 1650, 2110), (-35, 2260, 2680)]
            .into_iter()
            .enumerate()
        {
            let line = crate::grind::GrindLine {
                id: format!("rc-{n}"),
                control_points: vec![[x, 21, a], [x, 21, b]],
                up: [0, 1000000, 0],
                capture_width_cm: 12,
                start_connections: vec![],
                end_connections: vec![],
            };
            for mut g in corner_shortcuts::rail_solids(&line) {
                g.id = format!("{}-{n}", g.id);
                s.structures.push(g);
            }
            s.grind_lines.push(line);
        }
    }
    cancellation::progress("finishing", 0, Some(1), "steps");
    let mut station = 0;
    for i in &s.instances {
        let p = authoring::piece(i)?;
        for (j, pair) in p.path.windows(2).enumerate() {
            station += distance(pair[0].position_cm, pair[1].position_cm);
            if station >= 1000 && pair[1].safe {
                s.checkpoints.push(authoring::Checkpoint {
                    piece: i.id.clone(),
                    sample: j + 1,
                });
                station = 0;
            }
        }
    }
    if !settings.circuit {
        let last = s.instances.last().unwrap();
        let sample = authoring::piece(last)?.path.len() - 1;
        if station < 350 {
            s.checkpoints.pop();
        }
        s.checkpoints.push(authoring::Checkpoint {
            piece: last.id.clone(),
            sample,
        });
    }
    let mut a = authoring::compile(&s)?;
    authoring::executable(&a)?;
    authoring::checkpoint_budget(&a)?;
    a.authoring = None;
    a.seed_source = Some(s);
    a.validate()?;
    Ok((
        a,
        GenerationStats {
            attempts: 1,
            ..Default::default()
        },
    ))
}
