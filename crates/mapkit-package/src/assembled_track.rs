//! A generated course is tied to exact current source, assembly and content.
use crate::*;
use mapkit_core::{assembled_track as track, course::*};

pub fn course(document: &MapDocument, world: &str) -> Result<Course> {
    let a = document
        .assembled_track
        .as_ref()
        .ok_or_else(|| error("E_TRACK_REQUIRED", "assembled track required"))?;
    track::authoring::executable(a)?;
    let checkpoints = track::authoring::effective_checkpoints(a)
        .into_iter()
        .map(|(i, n)| {
            let sample = &a.pieces[i].path[n];
            Checkpoint::from_track_sample(sample,format!("assembled-road-{i}"))
        })
        .collect();
    let first = &a.pieces[a.routes[0].pieces[0]].path[0];
    Course::from_definition(
        CourseBody {
            route: assembly_route(a),
            map_id: document.map_id.clone(),
            display_name: if a.authoring.is_some() {
                format!(
                    "Authored track · {:.1} s estimate",
                    a.estimated_msec as f64 / 1000.0
                )
            } else {
                format!("Seed {} · {}", a.settings.seed, a.settings.length.label())
            },
            world_content_hash: world.into(),
            mode: if a.settings.circuit {
                Mode::Circuit
            } else {
                Mode::Sprint
            },
            start_mode: StartMode::Ground,
            start_direction: [first.forward[0], first.forward[2]],
            checkpoints,
        },
        &document.bounds,
    )
}
/// Explicit race-package export binds the composed track route to all current
/// terrain/assets. Existing independent or stale courses stay in the source.
/// This creates a definition, never player completion evidence.
pub(crate) fn bind_overlay_course(document:&mut MapDocument,files:&BTreeMap<String,Vec<u8>>)->Result<()> {
    if document.free_roam || document.assembled_track.as_ref().is_none_or(|a|!a.terrain_integration()) {return Ok(());}
    let world=super::content_hash(document,files)?;
    let current=course(document,&world)?;
    if !document.courses.iter().any(|c|c.course_id==current.course_id) {document.courses.push(current);}
    document.validate()
}
pub fn generate(settings: &track::Settings) -> Result<MapDocument> {
    mapkit_core::cancellation::progress("searching", 0, None, "pieces");
    let mut d = track::document(settings)?;
    mapkit_core::cancellation::progress("validating", 0, Some(3), "checks");
    let world = super::content_hash(&d, &BTreeMap::new())?;
    mapkit_core::cancellation::progress("validating", 1, Some(3), "checks");
    d.courses = vec![course(&d, &world)?];
    mapkit_core::cancellation::progress("validating", 2, Some(3), "checks");
    d.validate()?;
    mapkit_core::cancellation::progress("validating", 3, Some(3), "checks");
    Ok(d)
}
/// Rebind the generated course after an allowed metadata edit. Exact geometry
/// verification is still mandatory; this does not certify edited track sources.
pub fn reseal(document: &mut MapDocument) -> Result<()> {
    track::verify_document(document)?;
    // Composite courses bind all source payloads. Metadata edits preserve the
    // old hash (and therefore invalidate it); only explicit course publication
    // with the complete project may bind a new world hash.
    if document.assembled_track.as_ref().is_some_and(|a|a.terrain_integration()) {
        return document.validate();
    }
    let world = super::content_hash(document, &BTreeMap::new())?;
    if document
        .assembled_track
        .as_ref()
        .is_some_and(|a| !a.issues.is_empty())
    {
        document.courses.clear();
    } else {
        document.courses = vec![course(document, &world)?];
    }
    document.validate()
}
pub fn verify(document: &MapDocument, world: &str, candidate: &Course) -> Result<()> {
    document.validate()?;
    verify_course(document, world, candidate)
}
/// Association checks for an already deterministically verified immutable document.
/// This alone does not certify the document; `verify` remains the complete public check.
pub fn verify_course(document: &MapDocument, world: &str, candidate: &Course) -> Result<()> {
    document.assembled_track.as_ref().ok_or_else(||error("E_TRACK_REQUIRED","ordinary map course"))?;
    let generated=course(document,world)?;
    if generated.definition.geometry_hash()? != candidate.definition.geometry_hash()? {
        return Err(error("E_TRACK_REQUIRED","edited course requires its own completion and routing"));
    }
    candidate.validate(world, &document.bounds)?;
    let mut definition = candidate.clone();
    definition.validation = None;
    if !document.courses.iter().any(|saved| {
        let mut saved=saved.effective(); saved.validation=None; saved==definition
    }) {
        return Err(error(
            "E_TRACK_COURSE",
            "course does not match the assembled course",
        ));
    }
    Ok(())
}
pub fn save(settings: &track::Settings, path: &Path) -> Result<serde_json::Value> {
    let document = generate(settings)?;
    let generation_summary = track::generation_summary(document.assembled_track.as_ref().unwrap());
    let bytes = pack_bytes(document.clone(), BTreeMap::new())?;
    mapkit_core::cancellation::checkpoint()?;
    write_new(path, &bytes)?;
    Ok(
        serde_json::json!({"document":document,"generation_summary":generation_summary,"path":path,"package_sha256":sha256(&bytes),"package_bytes":bytes.len()}),
    )
}

/// Re-export a seed package whose generator fingerprint is stale: recompile its
/// stored `seed_source`, rebind the course and return the current document.
pub fn reseal_seed(document: &MapDocument) -> Result<MapDocument> {
    let mut d = track::reseal_seed_document(document)?;
    let world = super::content_hash(&d, &BTreeMap::new())?;
    d.courses = vec![course(&d, &world)?];
    d.validate()?;
    Ok(d)
}

pub fn compile_source(source: &track::authoring::Source) -> Result<MapDocument> {
    let mut d = track::document_from_assembly(track::authoring::compile(source)?)?;
    if d.assembled_track.as_ref().unwrap().issues.is_empty() {
        let world = super::content_hash(&d, &BTreeMap::new())?;
        d.courses = vec![course(&d, &world)?];
    }
    d.validate()?;
    Ok(d)
}

fn assembly_route(a: &track::Assembly) -> CourseRoute {
    let path=|r:&track::authoring::Route|r.pieces.iter().map(|i|RouteLeg{
        road:format!("assembled-road-{i}"),reverse:false
    }).collect();
    let source=a.authoring.as_ref().or(a.seed_source.as_ref());
    CourseRoute {main:path(&a.routes[0]),branches:a.routes.iter().skip(1).map(path).collect(),
        jumps:source.into_iter().flat_map(|s|&s.actions).map(|j|j.id.clone()).collect(),
        rails:source.into_iter().flat_map(|s|&s.grind_lines).map(|l|l.id.clone()).collect()}
}

/// Course selection is stricter than opening an editable document.
pub fn corridor(package:&Package,c:&Course)->Result<serde_json::Value>{
    let d=&package.document;
    let def=&c.definition;
    if d.free_roam || def.start_mode!=StartMode::Ground || def.effective_indices().len()<2 || def.map_id!=d.map_id {
        return Err(error("E_COURSE_ROUTE","Select a named, track-only ground course"));
    }
    if let Some(a)=&d.assembled_track {
        if def.route.main.first().is_some_and(|l|l.road.starts_with("assembled-road-")) {
            if a.routes.is_empty() || !a.issues.is_empty() || def.route!=assembly_route(a)
                || a.pieces.iter().any(|p| !track::rc_preset(&p.id))
                || a.authoring.as_ref().or(a.seed_source.as_ref()).is_some_and(|s|!s.jump_shortcuts.is_empty() || s.actions.iter().any(|i|i.kind!="jump_panel")) {
                return Err(error("E_COURSE_ROUTE","Select a supported RC assembly"));
            }
            verify_course(d,&def.world_content_hash,c)?;
            let paths:Vec<Vec<_>>=a.routes.iter().map(|r|r.pieces.iter().flat_map(|&i|{
                a.pieces[i].path.windows(2).map(move |w|(w[0].position_cm,w[1].position_cm,2*w[0].lateral_cm.min(w[1].lateral_cm),format!("assembled-road-{i}")))
            }).collect()).collect();
            return Ok(serde_json::json!({"paths":paths,"assembled":true,"rails":def.route.rails,"jumps":def.route.jumps}));
        }
    }
    let mut cache=BTreeMap::new();
    let mut samples=0;
    mapkit_core::course::road_corridor(d,def,|xy| {
        let cell=d.cell_at(xy).ok_or_else(||error("E_COURSE_ROUTE","road outside map"))?;
        if let std::collections::btree_map::Entry::Vacant(entry)=cache.entry(cell) {
            let grid=package.generation_heightgrid(cell)?;
            let heights_cm=d.ground_corner_heights(cell,grid.as_ref())?;
            samples+=heights_cm.len();
            if samples>1_000_000 {return Err(error("E_BUDGET","route height samples"));}
            let spacing=d.heightmap(cell).map_or(d.cell_size_cm,|h|h.spacing_cm);
            entry.insert((d.cell_bounds(cell)?,spacing as i64,HeightGrid{side:(d.cell_size_cm/spacing+1) as usize,heights_cm}));
        }
        let (area,spacing,grid)=&cache[&cell];
        Ok(mapkit_core::terrain_height(area,*spacing,grid.side,Some(grid),d.terrain_base_cm,xy))
    })
}
