use mapkit_core::*;

fn source(kind: RoadKind, points: Vec<Vertex>) -> MapDocument {
    let mut d: MapDocument =
        serde_json::from_str(include_str!("../../../examples/roads/document.json")).unwrap();
    d.roads.truncate(1);
    d.nodes.clear();
    d.buildings.clear();
    d.zones.clear();
    d.bounds = Bounds {
        min: [0, 0],
        max: [10000, 10000],
    };
    for (id, p) in [("a", points[0]), ("b", *points.last().unwrap())] {
        d.nodes.push(RoadNode {
            id: id.into(),
            position: p,
            level: 0,
        });
    }
    let n = points.len() - 1;
    d.roads[0] = Road { style_id: String::new(), sidewalk_style_id: String::new(), design: None,
        snow_retention_percent: 100,
        id: "road".into(),
        from: "a".into(),
        to: "b".into(),
        points,
        widths_cm: vec![400; n],
        surfaces: vec![Surface::Asphalt; n],
        kind,
        clearance_cm: matches!(kind, RoadKind::Tunnel | RoadKind::Underpass).then_some(300),
        sidewalk_cm: Some(80),
        markings: Some(RoadMarkings {
            color: None,
            lanes: 4,
            center_line: true,
            edge_lines: true,
            crosswalk_start: false,
            crosswalk_end: false,
            one_way: 0,
            stop_lines: false,
            lane_width_cm: 0, median_width_cm: 0, forward_lanes: 0,
        }),
    };
    d
}
fn generated(d: &MapDocument, cell: Cell) -> GeneratedOccupancy {
    generate_with_occupancy(
        GenerationInput {
            document: d,
            cell,
            heightgrid: None,
            max_triangles: 200000,
        },
        20000,
    )
    .unwrap()
}
fn contains(s: &OccupiedSolid, p: Vertex) -> bool {
    if let SolidShape::Convex(c) = &s.shape {
        c.planes()
            .all(|(n, v)| (0..3).map(|i| n[i] * (p[i] - v[i]) as i128).sum::<i128>() <= 0)
    } else {
        false
    }
}
#[test]
fn bridge_base_rail_posts_caps_and_spawn_exclusion_match_collision() {
    for kind in [RoadKind::Elevated, RoadKind::Bridge] {
        let d = source(kind, vec![[1000, 600, 2500], [9000, 600, 2500]]);
        let c = generated(&d, Cell { x: 0, y: 0 });
        for face in c.chunk.triangles.iter().filter(|t|t.spawnable && t.object_id=="road") {
            let [a,b,c]=face.vertices;
            assert!((b[0]-a[0]) as i128*(c[2]-a[2]) as i128-(b[2]-a[2]) as i128*(c[0]-a[0]) as i128>0,"road tops face upward through the shared Godot reflection");
        }
        let solids = &c.solids;
        assert!(solids.iter().any(|s| contains(s, [2500, 675, 2708])));
        assert!(solids.iter().any(|s| contains(s, [2500, 675, 2292])));
        assert!(
            solids.iter().any(|s| contains(s, [992, 675, 2500])),
            "closed dead end"
        );
        assert!(
            !solids.iter().any(|s| contains(s, [2500, 650, 2500])),
            "full carriageway remains open"
        );
        for x in (1100..3100).step_by(17) {
            for (edge, sign) in [(2300, -1), (2700, 1)] {
                for h in [2, 10, 26, 40, 47] {
                    assert!(solids.iter().any(|s| contains(s, [x, 600 + h, edge + sign])),
                        "continuous wheel and body contact at {x}/{edge}/{h}");
                    assert!(!solids.iter().any(|s| contains(s, [x, 600 + h, edge - sign])),
                        "furniture intrudes into carriageway at {x}/{edge}/{h}");
                }
            }
        }
        for convex in &c.chunk.asset_convexes {
            assert!(convex.shape.valid(1000000000));
        }
        assert!(c
            .chunk
            .triangles
            .iter()
            .filter(|t| t.object_id.contains(":safety:"))
            .all(|t| !t.spawnable));
        assert!(c
            .chunk
            .spawn(&SpawnRequest {
                position_cm: [2500, 2708],
                surface_id: "road:safety:metal".into()
            })
            .is_err());
        let cost = estimate_generation(&d, c.chunk.cell, 200000).unwrap();
        assert!(cost.asset_convexes >= c.chunk.asset_convexes.len() as u64);
        assert!(cost.occupied_solids >= solids.len() as u64);
        let key = archive_key(&"a".repeat(64), c.chunk.cell);
        let bytes = encode_archive(&c.chunk, &key, archive_limit(&cost)).unwrap();
        assert_eq!(
            decode_archive(&bytes, &key, c.chunk.cell, &cost).unwrap(),
            c.chunk
        );
    }
}
#[test]
fn junctions_bends_widths_slopes_and_input_order_preserve_open_passages() {
    for points in [
        vec![[1000, 600, 2500], [4800, 800, 2500], [4800, 1000, 8000]],
        vec![
            [1000, 600, 2500],
            [4300, 600, 2500],
            [5000, 600, 3200],
            [5700, 600, 3400],
            [8000, 600, 1800],
        ],
        vec![[1000, 600, 1000], [4800, 600, 4800], [7000, 600, 3000]],
    ] {
        let mut d = source(RoadKind::Bridge, points);
        let c = generated(&d, Cell { x: 0, y: 0 });
        assert!(c.chunk.asset_convexes.len() > 10);
        d.nodes.reverse();
        d.roads.reverse();
        assert_eq!(
            generated(&d, c.chunk.cell).chunk.hash().unwrap(),
            c.chunk.hash().unwrap()
        );
    }
    for arms in [3, 4] {
        let mut d = source(
            RoadKind::Elevated,
            vec![[1000, 600, 2500], [2500, 600, 2500]],
        );
        for (i, p) in [[4000, 600, 2500], [2500, 600, 4000], [2500, 600, 1000]]
            .into_iter()
            .take(arms - 1)
            .enumerate()
        {
            let id = format!("end{i}");
            d.nodes.push(RoadNode {
                id: id.clone(),
                position: p,
                level: 0,
            });
            let mut r = d.roads[0].clone();
            r.id = format!("arm{i}");
            r.from = "b".into();
            r.to = id;
            r.points = vec![[2500, 600, 2500], p];
            d.roads.push(r);
        }
        let c = generated(&d, Cell { x: 0, y: 0 });
        for p in [
            [2500, 640, 2500],
            [2250, 640, 2500],
            [2500, 640, 2750],
            [2750, 640, 2500],
        ] {
            assert!(
                !c.solids.iter().any(|s| contains(s, p)),
                "junction mouth blocked at {p:?}"
            );
        }
        let paint = d.road_paint(&d.bounds).unwrap();
        for path in paint.paths.values() {
            for s in path {
                assert!(
                    s.a[0] != 2500 || s.a[2] != 2500,
                    "no arbitrary through-junction stripe"
                );
            }
        }
    }
}
#[test]
fn adjacent_cells_share_unclipped_rail_heights_posts_and_paint_phase() {
    let d = source(
        RoadKind::Bridge,
        vec![[1000, 500, 2500], [9000, 1300, 2500]],
    );
    let a = generated(&d, Cell { x: 0, y: 0 });
    let b = generated(&d, Cell { x: 1, y: 0 });
    let common: Vec<_> = a.solids.iter().filter(|s| b.solids.contains(s)).collect();
    assert!(common.len() >= 4, "both parapets and rails retained whole");
    for solid in common {
        if solid.object_id.ends_with(":safety:base") {
            let z = if contains(solid, [5000, 910, 2710]) { 2710 } else { 2290 };
            for x in [4999, 5000, 5001] {
                assert!(contains(solid, [x, 910, z]), "solid barrier spans slope seam");
            }
        }
    }
    let pa = d.road_paint(&d.cell_bounds(a.chunk.cell).unwrap()).unwrap();
    let pb = d.road_paint(&d.cell_bounds(b.chunk.cell).unwrap()).unwrap();
    assert_eq!(
        pa.paths["road"][0].station_cm,
        pb.paths["road"][0].station_cm
    );
    assert_eq!(pa.paths["road"][0].period_cm, pb.paths["road"][0].period_cm);
}
#[test]
fn degree_two_paint_curves_join_and_distinct_levels_do_not_connect() {
    let mut d = source(RoadKind::Bridge, vec![[1000, 600, 2500], [2500, 600, 2500]]);
    d.nodes.push(RoadNode {
        id: "c".into(),
        position: [2500, 600, 4500],
        level: 0,
    });
    let mut r = d.roads[0].clone();
    r.id = "turn".into();
    r.from = "b".into();
    r.to = "c".into();
    r.points = vec![[2500, 600, 2500], [2500, 600, 4500]];
    d.roads.push(r);
    let paint = d.road_paint(&d.bounds).unwrap();
    assert!(paint.paths["road"].len() > 3);
    assert!(paint.paths["turn"].len() > 3);
    assert_eq!(
        paint.paths["road"].last().unwrap().b,
        paint.paths["turn"][0].a
    );
    let mut r = d.roads[0].clone();
    r.id = "above".into();
    r.from = "upper-a".into();
    r.to = "upper-b".into();
    r.points = vec![[2200, 1600, 1000], [2200, 1600, 4500]];
    for (id, p) in [(r.from.clone(), r.points[0]), (r.to.clone(), r.points[1])] {
        d.nodes.push(RoadNode {
            id,
            position: p,
            level: 1,
        });
    }
    d.roads.push(r);
    let c = generated(&d, Cell { x: 0, y: 0 });
    assert_eq!(
        c.chunk
            .spawn(&SpawnRequest {
                position_cm: [2200, 2500],
                surface_id: "above".into()
            })
            .unwrap()[1],
        1600
    );
    assert_eq!(d.connected_roads("b").unwrap(), ["road", "turn"]);
}

#[test]
fn malformed_paths_reserved_ids_cancel_and_budgets_fail_with_context() {
    let mut d = source(
        RoadKind::Bridge,
        vec![
            [1000, 600, 1000],
            [4000, 600, 4000],
            [1000, 600, 4000],
            [4000, 600, 1000],
        ],
    );
    let e = d.validate().unwrap_err();
    assert_eq!(e.code, "E_GEOMETRY");
    assert!(e.message.contains("road") && e.message.contains("2500"));
    d = source(RoadKind::Bridge, vec![[1000, 600, 2500], [9000, 600, 2500]]);
    let token = cancellation::CancellationToken::default();
    token.cancel();
    assert_eq!(
        token
            .run(|| generate(GenerationInput {
                document: &d,
                cell: Cell { x: 0, y: 0 },
                heightgrid: None,
                max_triangles: 10000
            }))
            .unwrap_err()
            .code,
        "E_CANCELLED"
    );
    assert_eq!(
        generate_with_occupancy(
            GenerationInput {
                document: &d,
                cell: Cell { x: 0, y: 0 },
                heightgrid: None,
                max_triangles: 200000
            },
            1
        )
        .unwrap_err()
        .code,
        "E_BUDGET"
    );
    d.placements.push(Placement {
        id: "road:safety:metal".into(),
        asset_id: "builtin:fence".into(),
        position: [500, 600, 500],
        quarter_turns: 0,
        yaw_offset_mdeg: 0,
    });
    assert_eq!(d.validate().unwrap_err().code, "E_ID");
    d.placements[0].id = "manual-fence".into();
    d.placements[0].position = [2500, 600, 2708];
    let e = d.validate().unwrap_err();
    assert!(e.message.contains("manual-fence") && e.message.contains("road"));
}

#[test]
fn rounded_paths_keep_usable_width_through_bends_and_width_transitions() {
    for (points, widths) in [
        (
            vec![[1000, 600, 2500], [4000, 600, 2500], [4000, 600, 6000]],
            vec![400, 400],
        ),
        (
            vec![[1000, 600, 2500], [4000, 600, 2500], [6500, 600, 5000]],
            vec![400, 600],
        ),
        (
            vec![
                [1000, 600, 2500],
                [3000, 600, 2500],
                [3800, 600, 3300],
                [4600, 600, 3300],
            ],
            vec![400, 400, 400],
        ),
    ] {
        let mut d = source(RoadKind::Bridge, points);
        d.roads[0].widths_cm = widths;
        let paint = d.road_paint(&d.bounds).unwrap();
        let mut chunks = std::collections::BTreeMap::new();
        for segment in &paint.paths["road"] {
            let dx = (segment.b[0] - segment.a[0]) as f64;
            let dz = (segment.b[2] - segment.a[2]) as f64;
            let length = libm::hypot(dx, dz);
            for t in [0.25, 0.5, 0.75] {
                for side in [-0.4, 0.0, 0.4] {
                    let p = [
                        libm::round(
                            segment.a[0] as f64 + dx * t - dz / length * segment.width_cm * side,
                        ) as i64,
                        libm::round(
                            segment.a[2] as f64 + dz * t + dx / length * segment.width_cm * side,
                        ) as i64,
                    ];
                    let cell = d.cell_at(p).unwrap();
                    let chunk = chunks.entry(cell).or_insert_with(|| generated(&d, cell));
                    assert!(
                        chunk
                            .chunk
                            .spawn(&SpawnRequest {
                                position_cm: p,
                                surface_id: "road".into()
                            })
                            .is_ok(),
                        "road at {p:?}: rounded lane lost deck support"
                    );
                }
            }
        }
    }
}

#[test]
fn acute_ground_approach_unions_and_quantized_tangencies_remain_simple() {
    for arms in [
        vec![
            ([-4000, 0], 550),
            ([3600, 0], 550),
            ([-200, -3400], 300),
            ([0, 1100], 280),
        ],
        vec![([0, -2000], 300), ([-4000, 1400], 300), ([-640, 0], 350)],
        vec![
            ([-2550, -150], 280),
            ([-550, 3250], 280),
            ([-650, -3600], 280),
            ([2200, 600], 280),
        ],
    ] {
        let center = [5000, 0, 5000];
        let mut d = source(
            RoadKind::Ground,
            vec![[5000 + arms[0].0[0], 0, 5000 + arms[0].0[1]], center],
        );
        d.roads[0].widths_cm = vec![arms[0].1];
        for (i, (offset, width)) in arms.iter().enumerate().skip(1) {
            let p = [center[0] + offset[0], 0, center[2] + offset[1]];
            let mut road = d.roads[0].clone();
            road.id = format!("branch{i}");
            road.from = "b".into();
            road.to = format!("end{i}");
            road.points = vec![center, p];
            road.widths_cm = vec![*width];
            d.nodes.push(RoadNode {
                id: road.to.clone(),
                position: p,
                level: 0,
            });
            d.roads.push(road);
        }
        let cell = d.cell_at([5000, 5000]).unwrap();
        let c = generated(&d, cell);
        assert!(!c.chunk.triangles.is_empty());
        assert!(d.road_paint(&d.cell_bounds(cell).unwrap()).unwrap().overflow.is_empty());
        d.roads.reverse();
        d.nodes.reverse();
        assert_eq!(
            c.chunk.hash().unwrap(),
            generated(&d, cell).chunk.hash().unwrap()
        );
    }
}

#[test]
fn narrow_ground_retrace_generates_a_supported_terminal_surface() {
    let mut d = source(RoadKind::Ground, vec![[4650, 0, 4910], [5000, 0, 5000], [4201, 0, 4796]]);
    d.roads[0].widths_cm = vec![20; 2];
    d.roads[0].sidewalk_cm = Some(0);
    d.roads[0].markings = None;
    for position_cm in [[5000, 5000], [4700, 4923], [4300, 4821]] {
        let c = generated(&d, d.cell_at(position_cm).unwrap());
        assert!(c.chunk.spawn(&SpawnRequest { position_cm, surface_id: "road".into() }).is_ok(), "missing road at {position_cm:?}");
    }
}

#[test]
fn interior_parapet_cost_and_prepared_occupancy_match_the_mesh() {
    let mut d = source(RoadKind::Elevated, vec![[1000, 500, 1000], [6000, 900, 6000]]);
    d.cell_size_cm = 10000;
    d.roads[0].sidewalk_cm = None;
    d.placements.push(Placement { id: "shelter".into(), asset_id: "builtin:bus_shelter".into(),
        position: [2802, 0, 3198], quarter_turns: 0, yaw_offset_mdeg: 45000 });
    let cell = Cell { x: 0, y: 0 };
    let prepared = PreparedMap::new(d.clone()).unwrap();
    let cost = prepared.estimate(cell, 200000).unwrap();
    let result = prepared.generate_with_occupancy(cell, None, 200000, Some(20000)).unwrap();
    let direct = generated(&d, cell);
    assert_eq!(result.chunk, direct.chunk);
    assert_eq!(result.solids, direct.solids);
    let faces = result.chunk.triangles.len() as u64;
    assert!(faces <= cost.triangles && cost.triangles < 2 * faces, "{faces} actual vs {cost:?}");
}

#[test]
fn diagonal_shelter_safety_uses_its_placed_yaw_collision() {
    let mut d = source(RoadKind::Bridge,vec![[1000,0,1000],[6000,0,6000]]);
    d.roads[0].sidewalk_cm=None;
    d.placements.push(Placement { id:"shelter".into(),asset_id:"builtin:bus_shelter".into(),
        position:[2802,0,3198],quarter_turns:0,yaw_offset_mdeg:45000 });
    // The rotated narrow shelter is 55 cm clear of the deck; a cardinal
    // surrogate incorrectly extends into its rails.
    generated(&d,Cell{x:0,y:0});
    d.placements[0].position=[2832,0,3168];
    let error=generate(GenerationInput{document:&d,cell:Cell{x:0,y:0},heightgrid:None,max_triangles:200000}).unwrap_err();
    assert_eq!(error.code,"E_GEOMETRY");
    assert!(error.message.contains("shelter"),"{}",error.message);
}

#[test]
fn dense_terrain_does_not_spend_sidewalk_work_on_other_index_leaf_members() {
    let mut d = source(RoadKind::Ground, vec![[500,0,0],[600,0,6400],[500,0,12800]]);
    d.bounds.max = [25600,25600];
    d.cell_size_cm = 25600;
    let template = d.roads[0].clone();
    d.roads.clear();
    d.nodes.clear();
    for i in 0..16 {
        let mut road = template.clone();
        road.id = format!("street-{i:02}");
        road.from = format!("a-{i}");
        road.to = format!("b-{i}");
        for p in &mut road.points {p[0] = (p[0] + i * 780) * 2; p[2] *= 2;}
        road.widths_cm.fill(400);
        road.sidewalk_cm = Some(120);
        road.markings = None;
        d.nodes.extend([
            RoadNode{id:road.from.clone(),position:road.points[0],level:0},
            RoadNode{id:road.to.clone(),position:*road.points.last().unwrap(),level:0},
        ]);
        d.roads.push(road);
    }
    let cell = Cell{x:0,y:0};
    d.heightmaps.push(Heightmap{cell,path:"terrain.png".into(),spacing_cm:200,offset_cm:0,step_cm:1,source_accuracy_cm:None});
    let grid = HeightGrid{side:129,heights_cm:vec![0;129*129]};
    let make = || generate(GenerationInput{document:&d,cell,heightgrid:Some(&grid),max_triangles:500_000});
    let (reference, _) = profile::Profile::Authoring.run(make);
    let reference = reference.unwrap();
    let runtime = make().expect("distant aprons must not consume the runtime subdivision budget");
    assert_eq!(runtime.hash().unwrap(),reference.hash().unwrap());
    for i in 0..16 {
        let id = format!("street-{i:02}:sidewalk");
        assert!(runtime.spawn(&SpawnRequest{position_cm:[(500+i*780+140)*2,400],surface_id:id}).is_ok());
    }
    let limited = GenerationInput{document:&d,cell,heightgrid:Some(&grid),max_triangles:100};
    assert_eq!(generate(limited).unwrap_err().code,"E_BUDGET");
}
