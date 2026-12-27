use mapkit_core::*;
use mapkit_package::*;
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
};
fn document() -> MapDocument {
    serde_json::from_str(include_str!("../../../examples/minimal/document.json")).unwrap()
}
fn package(d: MapDocument) -> Vec<u8> {
    pack_bytes(d, BTreeMap::new()).unwrap()
}
fn rewrite(bytes: &[u8], edit: impl FnOnce(&mut Vec<(String, Vec<u8>)>)) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut entries = vec![];
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).unwrap();
        let mut b = vec![];
        f.read_to_end(&mut b).unwrap();
        entries.push((f.name().into(), b));
    }
    edit(&mut entries);
    let mut writer = zip::ZipWriter::new(Cursor::new(vec![]));
    for (p, b) in entries {
        writer
            .start_file(p, zip::write::FileOptions::default())
            .unwrap();
        writer.write_all(&b).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
fn rejected(bytes: &[u8], code: &str) {
    assert_eq!(read_bytes(bytes).err().unwrap().code, code);
}
#[test]
fn stored_draft_keeps_the_authoring_checkpoint_budget() {
    let mut source=mapkit_core::assembled_track::authoring::shortcut_source();
    // Repeated source gates make this an editable draft, not a drivable course.
    // The source budget is 128; the effective driving course is bounded to 64.
    let gate=source.checkpoints[0].clone();
    source.checkpoints=vec![gate.clone();128];
    let draft=mapkit_package::assembled_track::compile_source(&source).unwrap();
    assert!(draft.courses.is_empty());
    let saved=canonical(&draft).unwrap();
    let loaded: MapDocument=serde_json::from_slice(&saved).unwrap();
    loaded.validate().unwrap();
    assert_eq!(loaded.assembled_track.as_ref().unwrap().authoring.as_ref().unwrap().checkpoints.len(),128);
    assert_eq!(pack_bytes(draft.clone(),BTreeMap::new()).unwrap_err().code,"E_TRACK_DRAFT");
    source.checkpoints.push(gate.clone());
    assert_eq!(mapkit_core::assembled_track::authoring::compile(&source).unwrap_err().code,"E_TRACK_BUDGET");
    let mut oversized=draft;
    oversized.assembled_track.as_mut().unwrap().authoring.as_mut().unwrap().checkpoints.push(gate);
    assert!(oversized.validate().is_err());
}
#[test]
fn stored_loop_frames_allow_sampled_tangents() {
    let settings=mapkit_core::assembled_track::Settings {seed:7,circuit:false,..Default::default()};
    let d=mapkit_package::assembled_track::generate(&settings).unwrap();
    d.validate().unwrap();
}
#[test]
fn stored_track_is_independent_of_generator_but_not_geometry_or_hashes() {
    let d=mapkit_package::assembled_track::compile_source(&mapkit_core::assembled_track::authoring::shortcut_source()).unwrap();
    let original=pack_bytes(d.clone(),BTreeMap::new()).unwrap();
    let stale=rewrite(&original,|entries| {
        let mut saved=d.clone();
        let a=saved.assembled_track.as_mut().unwrap();
        a.generator_fingerprint="previous-build".into();
        a.catalogue_fingerprint="previous-catalogue".into();
        // A bounded interior shape from a previous generator is legitimate.
        a.pieces[0].path[1].position_cm[0]+=1;
        saved.courses.clear();
        let mut manifest:PackageManifest=serde_json::from_slice(&entries[0].1).unwrap();
        let document=canonical(&saved).unwrap();
        let mut identity=serde_json::to_value(&saved).unwrap();
        for key in ["provenance","attributions","courses"] {identity.as_object_mut().unwrap().remove(key);}
        manifest.world_content_hash=sha256(&canonical(&(identity,BTreeMap::<String,String>::new())).unwrap());
        let record=manifest.files.iter_mut().find(|f|f.path=="document.json").unwrap();
        record.size=document.len() as u64;record.sha256=sha256(&document);
        entries.iter_mut().find(|e|e.0=="document.json").unwrap().1=document;
        entries[0].1=canonical(&manifest).unwrap();
    });
    let loaded=read_bytes(&stale).unwrap();
    assert_eq!(loaded.document.assembled_track.as_ref().unwrap().generator_fingerprint,"previous-build");
    assert!(pack_bytes(loaded.document.clone(),BTreeMap::new()).is_err(),"export still requires compilation equality");
    let mut shared_course = d.courses[0].clone();
    shared_course.definition.world_content_hash = loaded.inspection.world_content_hash.clone();
    shared_course.course_id = sha256(&canonical(&shared_course.definition).unwrap());
    let shared = read_bytes(&sharing::course_bytes(&loaded, shared_course, None, None).unwrap()).unwrap();
    assert_eq!(shared.document.assembled_track, loaded.document.assembled_track, "sharing preserves validated stored geometry without recompilation");
    assert_eq!(shared.inspection.world_content_hash, loaded.inspection.world_content_hash);
    assert!(read_bytes(&rewrite(&stale,|entries|entries[1].1.push(b' '))).is_err());
    for kind in 0..5 {
        let mut bad=d.clone();let a=bad.assembled_track.as_mut().unwrap();
        match kind {
            0=>a.pieces[0].path[0].position_cm[0]=i64::MAX,
            1=>a.routes[0].pieces[0]=usize::MAX,
            2=>a.pieces[0].path.clear(),
            3=>a.pieces[0].path[0].forward=[0;3],
            _=>a.authoring.as_mut().unwrap().checkpoints[0].sample=usize::MAX,
        }
        assert!(bad.validate().is_err(),"unsafe saved geometry {kind}");
    }
}
#[test]
fn memap_declares_the_required_mapkit_reader_before_document_decode() {
    let bytes = package(document());
    let current = read_bytes(&bytes).unwrap();
    assert_eq!(current.manifest.format_version, mapkit_core::PACKAGE_VERSION);
    let outdated = rewrite(&bytes, |entries| {
        let (_, manifest) = entries.iter_mut().find(|(name, _)| name == "manifest.json").unwrap();
        let mut value: serde_json::Value = serde_json::from_slice(manifest).unwrap();
        value["format_version"] = 2.into();
        *manifest = canonical(&value).unwrap();
        let (_, document) = entries.iter_mut().find(|(name, _)| name == "document.json").unwrap();
        document.clear();
        document.extend_from_slice(b"not JSON");
    });
    let error = read_bytes(&outdated).err().unwrap();
    assert_eq!(error.code, "E_VERSION");
    assert!(error.message.contains("requires MapKit reader contract 2"));
}
#[test]
fn reproducible_third_party_roundtrip() {
    let first = package(document());
    let p = read_bytes(&first).unwrap();
    assert_eq!(p.document.provenance.fingerprint, "untrusted-and-accepted");
    assert_eq!(first, pack_bytes(p.document, p.files).unwrap());
}
#[test]
fn file_budget_and_restore_preserve_source_and_existing_destination() {
    let root = std::env::temp_dir().join(format!("mapkit-restore-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let _scratch = Scratch(root.clone());
    let bytes = package(document());
    let source = root.join("source.memap");
    std::fs::write(&source, &bytes).unwrap();
    let cost = inspect_read_cost(&bytes).unwrap();
    assert!(read_with_budget(&source, bytes.len() as u64 - 1).is_err());
    assert_eq!(read_with_budget(&source, cost.validation_peak_bytes - 1).err().unwrap().code, "E_MEMORY_BUDGET");
    let validated = read_with_budget(&source, cost.validation_peak_bytes).unwrap();
    let restored = root.join("restored");
    unpack(&validated, &restored).unwrap();
    let (document, files) = read_project(&restored).unwrap();
    assert_eq!(pack_bytes(document, files).unwrap(), bytes);
    let marker = restored.join("user-file.txt");
    std::fs::write(&marker, b"preserve").unwrap();
    assert!(unpack(&validated, &restored).is_err());
    assert_eq!(std::fs::read(marker).unwrap(), b"preserve");
    assert_eq!(std::fs::read(source).unwrap(), bytes);
}
#[test]
fn provenance_does_not_change_world_or_generated_hash() {
    let a = read_bytes(&package(document())).unwrap();
    let mut d = document();
    d.provenance.tool_id = "unknown-tool".into();
    d.provenance.last_edited = "2026-09-08T00:00:00Z".into();
    let b = read_bytes(&package(d)).unwrap();
    assert_ne!(a.inspection.package_sha256, b.inspection.package_sha256);
    assert_eq!(
        a.inspection.world_content_hash,
        b.inspection.world_content_hash
    );
    assert_eq!(
        a.generate(Cell { x: 0, y: 0 }, 500_000).unwrap(),
        b.generate(Cell { x: 0, y: 0 }, 500_000).unwrap()
    );
}
#[test]
fn object_and_cell_order_independent() {
    let mut d = document();
    let a = read_bytes(&package(d.clone())).unwrap();
    d.nodes.reverse();
    d.roads.reverse();
    d.buildings.reverse();
    d.zones.reverse();
    let b = read_bytes(&package(d)).unwrap();
    assert_eq!(a.inspection.package_sha256, b.inspection.package_sha256);
    for c in a.document.cells().into_iter().rev() {
        assert_eq!(
            a.generate(c, 500_000).unwrap().hash().unwrap(),
            b.generate(c, 500_000).unwrap().hash().unwrap()
        );
    }
}
#[test]
fn spawn_uses_explicit_surface_and_never_rooftop() {
    let p = read_bytes(&package(document())).unwrap();
    let c = p.generate(Cell { x: 0, y: 0 }, 500_000).unwrap();
    let ground = c
        .spawn(&SpawnRequest {
            position_cm: [25600, 25600],
            surface_id: "ground-road".into(),
        })
        .unwrap();
    let bridge = c
        .spawn(&SpawnRequest {
            position_cm: [25600, 25600],
            surface_id: "bridge-road".into(),
        })
        .unwrap();
    assert_eq!(ground[1], 0);
    assert_eq!(bridge[1], 700);
    assert!(c
        .spawn(&SpawnRequest {
            position_cm: [31000, 31000],
            surface_id: "building-1".into()
        })
        .is_err());
}
#[test]
fn geometry_clipped_and_vegetation_owned_once() {
    let p = read_bytes(&package(document())).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for cell in p.document.cells() {
        let c = p.generate(cell, 500_000).unwrap();
        let bounds = p.document.cell_bounds(cell).unwrap();
        for t in c.triangles {
            assert!(t.vertices.iter().all(|p| bounds.contains([p[0], p[2]])));
        }
        for o in c.objects {
            assert!(ids.insert(o.id));
        }
    }
    assert!(!ids.is_empty());
}
#[test]
fn rejects_duplicate_traversal_and_case_collisions() {
    let b = package(document());
    for name in [
        "../escape",
        "/absolute",
        "a\\b",
        "a/../b",
        "C:/x",
        "NUL.png",
        "assets/a.",
    ] {
        rejected(&rewrite(&b, |e| e.push((name.into(), vec![]))), "E_PATH");
    }
    rejected(&rewrite(&b, |e| e.push(e[1].clone())), "E_PATH");
    rejected(
        &rewrite(&b, |e| e.push(("DOCUMENT.JSON".into(), vec![]))),
        "E_PATH",
    );
}
#[test]
fn rejects_corruption_unlisted_files_and_manifest_order() {
    let b = package(document());
    rejected(&rewrite(&b, |e| e[1].1.push(b' ')), "E_HASH");
    rejected(
        &rewrite(&b, |e| e.push(("extra.json".into(), b"{}".to_vec()))),
        "E_REFERENCE",
    );
    rejected(&rewrite(&b, |e| e.swap(0, 1)), "E_MANIFEST");
    rejected(
        &rewrite(&b, |e| {
            e.pop();
        }),
        "E_REFERENCE",
    );
}
#[test]
fn rejects_duplicate_json_keys() {
    let b = package(document());
    rejected(
        &rewrite(&b, |e| {
            let s = String::from_utf8(e[0].1.clone()).unwrap();
            e[0].1 = s
                .replacen(
                    "\"format\":\"memap\"",
                    "\"format\":\"memap\",\"format\":\"memap\"",
                    1,
                )
                .into_bytes();
        }),
        "E_JSON",
    );
}
#[test]
fn rejects_invalid_graph_polygon_and_extreme_values_without_panic() {
    let mut d = document();
    d.roads[0].from = "missing".into();
    assert!(d.validate().is_err());
    let mut d = document();
    d.buildings[0].footprint = vec![[0, 0], [100, 100], [0, 100], [100, 0]];
    assert!(d.validate().is_err());
    let mut d = document();
    d.bounds.min[0] = i64::MIN;
    assert!(d.validate().is_err());
    let mut d = document();
    d.nodes[0].id = d.nodes[1].id.clone();
    assert_eq!(d.validate().unwrap_err().code, "E_ID");
}
#[test]
fn clipping_preserves_shared_road_edge_heights() {
    let mut d = document();
    d.roads[0].points[1][1] = 231;
    d.roads[0].points[2][1] = 500;
    d.nodes
        .iter_mut()
        .find(|n| n.id == "east")
        .unwrap()
        .position[1] = 500;
    let p = read_bytes(&package(d)).unwrap();
    let edge = |c: Cell| {
        p.generate(c, 500_000)
            .unwrap()
            .triangles
            .into_iter()
            .filter(|t| t.object_id == "ground-road")
            .flat_map(|t| t.vertices)
            .filter(|v| v[0] == 51200)
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(edge(Cell { x: 0, y: 0 }), edge(Cell { x: 1, y: 0 }));
}
#[test]
fn budget_and_map_edge_window() {
    let p = read_bytes(&package(document())).unwrap();
    assert_eq!(
        p.generate(Cell { x: 0, y: 0 }, 1).unwrap_err().code,
        "E_BUDGET"
    );
    assert_eq!(p.document.window([0, 0]).len(), 4);
    assert!(p.generate(Cell { x: 2, y: 0 }, 500_000).is_err());
}
fn height_png(value: u16) -> Vec<u8> {
    let mut bytes = vec![];
    {
        let mut enc = png::Encoder::new(&mut bytes, 257, 257);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Sixteen);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&value.to_be_bytes().repeat(257 * 257))
            .unwrap();
    }
    bytes
}
#[test]
fn heightmap_boundary_checks_and_decode() {
    let mut d = document();
    d.heightmaps.push(Heightmap {
        cell: Cell { x: 0, y: 0 },
        path: "terrain/0-0.png".into(),
        spacing_cm: 200,
        offset_cm: 0,
        step_cm: 1,
        source_accuracy_cm: Some(3000),
    });
    let files = BTreeMap::from([("terrain/0-0.png".into(), height_png(1))]);
    assert_eq!(pack_bytes(d.clone(), files).unwrap_err().code, "E_SEAM");
    let b = pack_bytes(
        d,
        BTreeMap::from([("terrain/0-0.png".into(), height_png(0))]),
    )
    .unwrap();
    let p = read_bytes(&b).unwrap();
    let cost = p.document.estimate(Cell { x: 0, y: 0 }, 500_000).unwrap();
    let occupied = p.generate_with_occupancy(Cell { x: 0, y: 0 }, 500_000, cost.occupied_solids as usize).unwrap();
    assert_eq!(occupied.chunk, p.generate(Cell { x: 0, y: 0 }, 500_000).unwrap());
    assert_eq!(occupied.solids.iter().filter(|s| !s.object_id.contains(":safety:")).count(), 2);
    assert!(occupied.solids.iter().any(|s| s.object_id.contains(":safety:")));
    assert_eq!(p.generate_with_occupancy(Cell { x: 0, y: 0 }, 500_000, 1).unwrap_err().code, "E_BUDGET");
    assert_eq!(p.generate_with_occupancy(Cell { x: 0, y: 0 }, 500_000, MAX_OCCUPIED_SOLIDS + 1).unwrap_err().code, "E_BUDGET");
    assert!(
        p.generate(Cell { x: 0, y: 0 }, 500_000)
            .unwrap()
            .triangles
            .len()
            > 131000
    );
}
#[test]
fn release_gate_precedes_transfer() {
    let a = GameReleaseIdentity {
        game_release_id: "game-1".into(),
        execution_contract_hash: "a".repeat(64),
    };
    let mut b = a.clone();
    assert!(a.admits(&b).is_ok());
    b.game_release_id = "game-2".into();
    assert_eq!(a.admits(&b).unwrap_err().code, "E_RELEASE");
}
#[test]
fn external_asset_uri_is_rejected() {
    let json = br#"{"asset":{"version":"2.0"},"buffers":[{"uri":"https://example.com/x"}]}"#;
    let mut data = json.to_vec();
    while !data.len().is_multiple_of(4) {
        data.push(b' ');
    }
    let mut bytes = b"glTF".to_vec();
    bytes.extend(2u32.to_le_bytes());
    bytes.extend(((20 + data.len()) as u32).to_le_bytes());
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(b"JSON");
    bytes.extend(data);
    let mut d = document();
    d.assets.push(Asset { distant_path: None, convex_collision: vec![], material: None,
        id: "custom".into(),
        path: "assets/custom.glb".into(),
        attribution: Attribution {
            source: "test".into(),
            license: "MIT".into(),
            notice: "".into(),
        },
        collision: vec![],
    });
    assert_eq!(
        pack_bytes(d, BTreeMap::from([("assets/custom.glb".into(), bytes)]))
            .unwrap_err()
            .code,
        "E_ASSET"
    );
}

#[test]
fn validation_budget_rejects_before_inflating_payloads() {
    let bytes = package(document());
    let cost = inspect_read_cost(&bytes).unwrap();
    let accepted = read_bytes_with_budget(&bytes, cost.validation_peak_bytes).unwrap();
    assert_eq!(
        accepted.inspection.retained_memory_bytes,
        cost.retained_memory_bytes
    );
    assert_eq!(
        accepted.inspection.world_content_hash,
        read_bytes(&bytes).unwrap().inspection.world_content_hash
    );
    assert_eq!(
        read_bytes_with_budget(&bytes, cost.validation_peak_bytes - 1)
            .err()
            .unwrap()
            .code,
        "E_MEMORY_BUDGET"
    );
    let mut corrupt = bytes.clone();
    let position = {
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let entry = zip.by_index(1).unwrap();
        entry.data_start() as usize
    };
    corrupt[position] ^= 0xff;
    // A damaged stream gets no discount over the intact package.
    let damaged = inspect_read_cost(&corrupt).unwrap();
    assert!(damaged.validation_peak_bytes >= cost.validation_peak_bytes && damaged.retained_memory_bytes == cost.retained_memory_bytes);
    assert_eq!(
        read_bytes_with_budget(&corrupt, damaged.validation_peak_bytes - 1)
            .err()
            .unwrap()
            .code,
        "E_MEMORY_BUDGET"
    );
    assert_ne!(
        read_bytes_with_budget(&corrupt, damaged.validation_peak_bytes)
            .err()
            .unwrap()
            .code,
        "E_MEMORY_BUDGET"
    );
}

fn slope_png(cell_x: usize, cell_y: usize, break_west: bool) -> Vec<u8> {
    let mut bytes = vec![];
    let mut samples = Vec::new();
    for y in 0..257 {
        for x in 0..257 {
            let height = (cell_x * 256
                + x
                + cell_y * 256
                + y
                + usize::from(break_west && x == 0 && y == 127)) as u16;
            samples.extend_from_slice(&height.to_be_bytes());
        }
    }
    {
        let mut encoder = png::Encoder::new(&mut bytes, 257, 257);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&samples)
            .unwrap();
    }
    bytes
}
#[test]
fn boundary_only_validation_preserves_both_seam_directions() {
    let mut d = document();
    let mut files = BTreeMap::new();
    for y in 0..2 {
        for x in 0..2 {
            let path = format!("terrain/{x}-{y}.png");
            d.heightmaps.push(Heightmap {
                cell: Cell { x, y },
                path: path.clone(),
                spacing_cm: 200,
                offset_cm: 0,
                step_cm: 1,
                source_accuracy_cm: None,
            });
            files.insert(path, slope_png(x as usize, y as usize, false));
        }
    }
    d.heightmaps.reverse();
    let bytes = pack_bytes(d.clone(), files.clone()).unwrap();
    let cost = inspect_read_cost(&bytes).unwrap();
    assert!(read_bytes_with_budget(&bytes, cost.validation_peak_bytes).is_ok());
    files.insert("terrain/1-0.png".into(), slope_png(1, 0, true));
    assert_eq!(pack_bytes(d, files).err().unwrap().code, "E_SEAM");
}

#[test]
fn current_recipe_is_strict_and_manifest_bound() {
    let d: MapDocument=serde_json::from_str(include_str!("../../../examples/roads/document.json")).unwrap();
    let bytes=package(d); let p=read_bytes(&bytes).unwrap();
    assert_eq!(p.manifest.recipe_version,1);
    assert_eq!(bytes,pack_bytes(p.document.clone(),p.files.clone()).unwrap());
    let bad=rewrite(&bytes,|entries| {
        let (_,b)=entries.iter_mut().find(|(name,_)|name=="manifest.json").unwrap();
        let mut m:serde_json::Value=serde_json::from_slice(b).unwrap();m["recipe_version"]=2.into();*b=canonical(&m).unwrap();
    });
    rejected(&bad,"E_VERSION");
}

#[test]
fn recipe_three_roundtrips_extensions_and_solid_content() {
    let d:MapDocument=serde_json::from_str(include_str!("../../../examples/placement/document.json")).unwrap();
    let bytes=package(d);let p=read_bytes(&bytes).unwrap();
    assert_eq!(p.manifest.recipe_version,1);
    assert_eq!(bytes,pack_bytes(p.document.clone(),p.files.clone()).unwrap());
    assert!(!p.document.repetitions.is_empty());
    let generated=p.generate(Cell{x:0,y:0},500_000).unwrap();
    assert!(!generated.building_prisms.is_empty());
    let mut changed=p.document.clone();changed.provenance.tool_id="another-tool".into();
    let other=read_bytes(&package(changed)).unwrap();
    assert_eq!(p.inspection.world_content_hash,other.inspection.world_content_hash);
    assert_eq!(generated.hash().unwrap(),other.generate(Cell{x:0,y:0},500_000).unwrap().hash().unwrap());
}

#[test]
fn recipe_five_courtyard_roundtrip_preserves_holes_and_content_identity() {
    let d: MapDocument=serde_json::from_str(include_str!("../../../examples/courtyard/document.json")).unwrap();
    let bytes=package(d.clone());let p=read_bytes(&bytes).unwrap();
    assert_eq!(p.document.buildings[0].holes,d.buildings[0].holes);
    assert_eq!(p.manifest.recipe_version,1);
    assert_eq!(bytes,pack_bytes(p.document.clone(),p.files.clone()).unwrap());
    let mut filled=d.clone();filled.buildings[0].holes.clear();let solid=read_bytes(&package(filled)).unwrap();
    assert_ne!(p.inspection.world_content_hash,solid.inspection.world_content_hash);
    assert_ne!(p.generate(Cell{x:0,y:0},500_000).unwrap().hash().unwrap(),solid.generate(Cell{x:0,y:0},500_000).unwrap().hash().unwrap());
}

#[test]
fn sharing_roundtrip_keeps_selected_course_evidence_preview_and_driving_identity() {
    use mapkit_core::course::*;
    let original=package(document());
    let p=read_bytes(&original).unwrap();
    let mut course=Course::from_definition(CourseBody { route: Default::default(),map_id:p.document.map_id.clone(),display_name:"Shared circuit".into(),
        world_content_hash:p.inspection.world_content_hash.clone(),mode:Mode::Sprint,start_mode:StartMode::Ground,
        start_direction:[1,0],checkpoints:vec![[1000,0,1000],[10000,0,1000]].into_iter().map(|position_cm|Checkpoint {
            position_cm,radius_cm:100,shape:CheckpointShape::Sphere,placement_mode:PlacementMode::Free,surface_id:String::new()
        }).collect()},&p.document.bounds).unwrap();
    let evidence=b"synthetic opaque completion evidence".to_vec();
    let hash=sha256(&evidence);
    course.validation=Some(ValidationReference {sha256:hash.clone(),bytes:evidence.len() as u32,
        world_content_hash:p.inspection.world_content_hash.clone(),geometry_hash:course.definition.geometry_hash().unwrap(),
        path:format!("course-validation/{hash}.mevalidation")});
    let preview=preview::overview(&p,&course).unwrap();
    let exported=sharing::course_bytes(&p,course.clone(),Some(evidence.clone()),Some(preview.clone())).unwrap();
    let shared=read_bytes(&exported).unwrap();
    assert_eq!(shared.manifest.format_version,1);
    assert_eq!(shared.document.courses,vec![course.clone()]);
    assert_eq!(shared.files[&course.validation.as_ref().unwrap().path],evidence);
    assert_eq!(shared.files[preview::PATH],preview);
    assert_eq!(shared.inspection.world_content_hash,p.inspection.world_content_hash);
    assert_eq!(shared.generate(Cell{x:0,y:0},500_000).unwrap(),p.generate(Cell{x:0,y:0},500_000).unwrap());
    assert_ne!(shared.inspection.package_sha256,p.inspection.package_sha256);
    assert_eq!(sharing::course_bytes(&shared,course.clone(),None,None).unwrap(),exported);
    assert_eq!(pack_bytes(shared.document.clone(),shared.files.clone()).unwrap(),exported);
    assert!(sharing::course_bytes(&p,course.clone(),None,None).is_err(),"evidence is never fabricated");
    assert!(sharing::course_bytes(&p,course,Some(b"corrupt".to_vec()),None).is_err());
    let corrupt=rewrite(&exported,|entries| entries.iter_mut().find(|(path,_)|path==preview::PATH).unwrap().1[40]^=1);
    assert_eq!(read_bytes(&corrupt).err().unwrap().code,"E_HASH");
    let malformed=rewrite(&exported,|entries| {
        let mut manifest:serde_json::Value=serde_json::from_slice(&entries[0].1).unwrap();
        manifest["preview"]["path"]="../preview.png".into(); entries[0].1=canonical(&manifest).unwrap();
    });
    assert_eq!(read_bytes(&malformed).err().unwrap().code,"E_PREVIEW");
    let token=mapkit_core::cancellation::CancellationToken::default();token.cancel();
    assert_eq!(token.run(||sharing::course_bytes(&p,shared.document.courses[0].clone(),None,None)).unwrap_err().code,"E_CANCELLED");
}
#[test]
fn optional_preview_limits_and_unpacked_project_roundtrip() {
    fn bitmap(width:u32,height:u32)->Vec<u8> {
        let mut bytes=vec![];
        {let mut encoder=png::Encoder::new(&mut bytes,width,height);encoder.set_color(png::ColorType::Rgb);
        encoder.write_header().unwrap().write_image_data(&vec![12;width as usize*height as usize*3]).unwrap();}
        bytes
    }
    assert!(preview::inspect(&bitmap(512,512)).is_ok());
    assert_eq!(preview::inspect(&bitmap(513,1)).unwrap_err().code,"E_LIMIT");
    assert_eq!(preview::inspect(&vec![0;preview::MAX_BYTES as usize+1]).unwrap_err().code,"E_LIMIT");
    let bytes=pack_bytes(document(),BTreeMap::from([(preview::PATH.into(),bitmap(8,8))])).unwrap();
    let original=read_bytes(&package(document())).unwrap();
    let with_preview=read_bytes(&bytes).unwrap();
    assert_eq!(with_preview.inspection.world_content_hash,original.inspection.world_content_hash);
    let dir=std::env::temp_dir().join(format!("mapkit-preview-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    unpack(&with_preview,&dir).unwrap();
    let (d,f)=read_project(&dir).unwrap();assert_eq!(pack_bytes(d,f).unwrap(),bytes);
    std::fs::remove_dir_all(dir).unwrap();
    let extra=BTreeMap::from([("../preview.png".into(),bitmap(8,8))]);
    assert!(pack_bytes(document(),extra).is_err());
}

#[test]
fn sharing_edited_embedded_course_cannot_claim_assembled_route_validation() {
    let d=mapkit_package::assembled_track::compile_source(&mapkit_core::assembled_track::authoring::shortcut_source()).unwrap();
    let p=read_bytes(&pack_bytes(d,BTreeMap::new()).unwrap()).unwrap();
    let mut definition=p.document.courses[0].definition.clone();
    definition.checkpoints[0].radius_cm+=1;
    let course=mapkit_core::course::Course::from_definition(definition,&p.document.bounds).unwrap();
    let bytes=sharing::course_bytes(&p,course.clone(),None,None).unwrap();
    let shared=read_bytes(&bytes).unwrap();
    assert_eq!(mapkit_package::assembled_track::verify_course(&shared.document,&shared.inspection.world_content_hash,&course).unwrap_err().code,"E_TRACK_REQUIRED");
}
