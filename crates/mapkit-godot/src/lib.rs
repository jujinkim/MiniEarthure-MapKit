mod barrier_details;
mod appearance;
mod distant;
mod facade_fixtures;
mod lamp_map;
mod occupied;
mod packed;
mod presentation;
mod regional;
mod roof_fixtures;
mod road_style;
mod road_section;
mod source_preview;
mod walk_lanes;
mod work_token;
mod working;
use godot::prelude::*;
use mapkit_core::{canonical, Cell, GenerationInput, Profile, SpawnRequest, Warning};
use mapkit_package::{pack_bytes, read, read_bytes, read_project, write_new, Package};
use std::path::Path;
struct MapKitExtension;
#[gdextension]
unsafe impl ExtensionLibrary for MapKitExtension {}
#[derive(GodotClass)]
#[class(base=RefCounted)]
struct MapKitBridge {
    base: Base<RefCounted>,
    package: Option<Package>,
    // A successful geometry verification belongs only to this immutable open package.
    draft: Option<mapkit_core::MapDocument>,
    visual_margin_cm: i64,
    presentation: std::cell::RefCell<presentation::Cache>,
    /// Cost descriptors keyed by cell, triangle cap and profile (Authoring = true).
    prepared: std::cell::RefCell<std::collections::BTreeMap<(Cell, usize, bool), serde_json::Value>>,
    /// Set only by `open_project` (the user's own project): package calls then
    /// run under the Authoring profile and report `warnings`.
    authoring: bool,
}
#[godot_api]
impl IRefCounted for MapKitBridge {
    fn init(base: Base<RefCounted>) -> Self {
        Self {
            base,
            package: None,
            draft: None,
            visual_margin_cm: 0,
            prepared: Default::default(),
            presentation: Default::default(),
            authoring: false,
        }
    }
}
fn response(result: mapkit_core::Result<serde_json::Value>) -> GString {
    let value = match result {
        Ok(data) => serde_json::json!({"ok":true,"data":data}),
        Err(e) => serde_json::json!({"ok":false,"error":e}),
    };
    GString::from(serde_json::to_string(&value).unwrap().as_str())
}
/// `response` plus top-level `"warnings"` [{code, actual, limit, message,
/// runtime_rejects}], omitted when empty, so Runtime-shaped output is unchanged.
fn response_warned((result, warnings): (mapkit_core::Result<serde_json::Value>, Vec<Warning>)) -> GString {
    if warnings.is_empty() {
        return response(result);
    }
    let mut value = match result {
        Ok(data) => serde_json::json!({"ok":true,"data":data}),
        Err(e) => serde_json::json!({"ok":false,"error":e}),
    };
    value["warnings"] = serde_json::to_value(warnings).unwrap();
    GString::from(serde_json::to_string(&value).unwrap().as_str())
}
/// Editor entry point on the user's own data.
fn authoring<T>(work: impl FnOnce() -> mapkit_core::Result<T>) -> (mapkit_core::Result<T>, Vec<Warning>) {
    Profile::Authoring.run(work)
}
/// Body of `reseal_seed_track_document`, outside the Godot class for tests.
fn reseal_seed_track_json(text: &str) -> mapkit_core::Result<serde_json::Value> {
    let d = engine_document(text)?;
    Ok(serde_json::json!({"document":mapkit_package::assembled_track::reseal_seed(&d)?}))
}
fn engine_document(text: &str) -> mapkit_core::Result<mapkit_core::MapDocument> {
    serde_json::from_value(engine_value(text)?).map_err(|e|mapkit_core::error("E_JSON",e.to_string()))
}
fn engine_value(text: &str) -> mapkit_core::Result<serde_json::Value> {
    let mut value = mapkit_package::parse_resource_json(text.as_bytes())?;
    fn integers(v: &mut serde_json::Value) -> mapkit_core::Result<()> {
        match v {
            serde_json::Value::Number(n) if n.is_f64() => {
                let f = n.as_f64().unwrap();
                if f.fract() != 0.0 || f.abs() > 9_007_199_254_740_991.0 {
                    return Err(mapkit_core::error(
                        "E_JSON",
                        "engine map numbers must be exactly representable integers",
                    ));
                }
                *v = serde_json::Value::from(f as i64);
            }
            serde_json::Value::Array(a) => {
                for v in a {
                    integers(v)?;
                }
            }
            serde_json::Value::Object(o) => {
                for v in o.values_mut() {
                    integers(v)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    integers(&mut value)?;
    Ok(value)
}
#[godot_api]
impl MapKitBridge {
    /// `mapkit_core::BUILD_FINGERPRINT`: which MapKit sources this library was built from.
    #[func]
    fn build_fingerprint(&self) -> GString {
        GString::from(mapkit_core::BUILD_FINGERPRINT)
    }
    #[func]
    fn track_catalogue(&self) -> GString {
        response(Ok(mapkit_core::assembled_track::catalogue()))
    }
    #[func]
    fn track_seed_defaults(&self, seed: i64) -> GString {
        response(u64::try_from(seed).map_err(|_|mapkit_core::error("E_TRACK_SETTINGS","negative seed"))
            .and_then(mapkit_core::assembled_track::track_seed_defaults))
    }
    #[func]
    fn track_template_source(&self, id: GString) -> GString {
        response(mapkit_core::assembled_track::templates::source(&id.to_string())
            .map(|s|serde_json::to_value(s).unwrap()))
    }
    #[func]
    fn append_track_template(&self, source: GString, id: GString, anchor: GString, prefix: GString) -> GString {
        response((|| {
            let source=serde_json::from_value(engine_value(&source.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::templates::append(&source,&id.to_string(),&anchor.to_string(),&prefix.to_string())?).unwrap())
        })())
    }
    #[func]
    fn track_preview(&self, document:GString)->GString {
        response_warned(authoring(|| {
            let d=engine_document(&document.to_string())?;
            let chunk=mapkit_core::assembled_preview(&d)?;
            let mut meshes:std::collections::BTreeMap<String,Vec<mapkit_core::Vertex>>=std::collections::BTreeMap::new();
            for t in chunk.triangles {meshes.entry(t.object_id).or_default().extend(t.vertices);}
            Ok(serde_json::json!({"meshes":meshes,"gimmicks":chunk.gimmicks,"grind_lines":chunk.grind_lines.iter().map(|l|l.resolved_json()).collect::<Vec<_>>()}))
        }))
    }
    /// Draft-only bounded cell preview. It neither exports nor certifies the
    /// project, so an unfinished course can still be edited on actual terrain.
    #[func]
    fn source_preview(&self, document:GString, project:GString, x:i32, y:i32, #[opt(default = 500_000)] max_triangles:i64)->GString {
        response_warned(authoring(|| source_preview::cell(&document.to_string(),Path::new(&project.to_string()),Cell{x,y},max_triangles).map(|(_,chunk)|serde_json::to_value(chunk).unwrap())))
    }
    #[func]
    fn source_preview_packed(&self,document:GString,project:GString,x:i32,y:i32, #[opt(default = 500_000)] max_triangles:i64)->VarDictionary {
        packed::respond_warned(authoring(|| {
            let (d,mut c)=source_preview::cell(&document.to_string(),Path::new(&project.to_string()),Cell{x,y},max_triangles)?;
            // The reusable track preview owns its meshes and attached gizmos.
            c.triangles.retain(|t|!t.object_id.starts_with("assembled-"));c.gimmicks.clear();c.grind_lines.clear();
            let (files,cost)=source_preview::assets(&d,&c,Path::new(&project.to_string()))?;
            let signature=mapkit_core::sha256(&serde_json::to_vec(&(c.hash()?,mapkit_core::sha256(&mapkit_core::canonical(&d)?),&d.environment,&d.assets,files.iter().map(|(p,b)|(p,mapkit_core::sha256(b))).collect::<Vec<_>>())).unwrap());
            let mut data=presentation::decorate_document(&d,&files,packed::pack(c)?)?;
            data.set("preview_bytes",cost as i64);
            data.set("preview_signature",signature.as_str());
            Ok(data)
        }))
    }
    #[func]
    fn track_shortcut_source(&self)->GString {
        response(Ok(serde_json::to_value(mapkit_core::assembled_track::authoring::shortcut_source()).unwrap()))
    }
    #[func]
    fn track_authoring_source(&self, document:GString)->GString {
        response((|| {
            let d=engine_document(&document.to_string())?;
            Ok(serde_json::to_value(d.assembled_track.as_ref().map_or_else(mapkit_core::assembled_track::authoring::Source::empty,mapkit_core::assembled_track::authoring::from_assembly)).unwrap())
        })())
    }
    #[func]
    fn compile_track_source(&self, source:GString)->GString {
        response_warned(authoring(|| {
            let source=serde_json::from_value(engine_value(&source.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            let d=mapkit_package::assembled_track::compile_source(&source)?;
            Ok(serde_json::json!({"document":d}))
        }))
    }
    /// Read-only candidates and located diagnostics; the consumer owns explicit adoption.
    #[func]
    fn suggest_track_course(&self, source_json: GString) -> GString {
        response((|| {
            let source = serde_json::from_value(engine_value(&source_json.to_string())?)
                .map_err(|e| mapkit_core::error("E_TRACK_SOURCE", e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::course_suggestion::suggest(&source)?).unwrap())
        })())
    }
    #[func]
    fn suggest_road_course(&self, document: GString, request: GString) -> GString {
        response_warned(authoring(|| {
            let d = engine_document(&document.to_string())?;
            let request = serde_json::from_value(engine_value(&request.to_string())?)
                .map_err(|e| mapkit_core::error("E_ROAD_COURSE_REQUEST", e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::road_course::suggest(&d, &request)?).unwrap())
        }))
    }
    /// Graph nodes whose junctions the road planner cannot build (import admission).
    #[func]
    fn unbuildable_junctions(&self, document: GString) -> GString {
        response_warned(authoring(|| {
            let d = engine_document(&document.to_string())?;
            Ok(serde_json::json!({"nodes": mapkit_core::unbuildable_junctions(&d)?}))
        }))
    }
    #[func]
    fn seed_road_course(&self, document: GString, request: GString) -> GString {
        response_warned(authoring(|| {
            let d = engine_document(&document.to_string())?;
            let request = serde_json::from_value(engine_value(&request.to_string())?)
                .map_err(|e| mapkit_core::error("E_ROAD_COURSE_REQUEST", e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::road_course::seed(&d, &request)?).unwrap())
        }))
    }
    /// The same seeded race on the opened package's validated source document.
    #[func]
    fn seed_package_road_course(&self, request: GString) -> GString {
        response_warned(self.scoped(|| (|| {
            let package = self.package.as_ref().ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))?;
            let request = serde_json::from_value(engine_value(&request.to_string())?)
                .map_err(|e| mapkit_core::error("E_ROAD_COURSE_REQUEST", e.to_string()))?;
            Ok(serde_json::to_value(package.seed_road_course(&request)?).unwrap())
        })()))
    }
    #[func]
    fn apply_road_course_extras(&self, document: GString, extras: GString) -> GString {
        response_warned(authoring(|| {
            let d = engine_document(&document.to_string())?;
            let extras: mapkit_core::road_course::Extras = serde_json::from_value(engine_value(&extras.to_string())?)
                .map_err(|e| mapkit_core::error("E_ROAD_COURSE_REQUEST", e.to_string()))?;
            Ok(serde_json::json!({"document": mapkit_core::road_course::apply_extras(&d, &extras)?}))
        }))
    }
    #[func]
    fn apply_track_source(&self, document: GString, source: GString) -> GString {
        response_warned(authoring(|| {
            let document = engine_document(&document.to_string())?;
            let source = serde_json::from_value(engine_value(&source.to_string())?)
                .map_err(|e| mapkit_core::error("E_TRACK_SOURCE", e.to_string()))?;
            let d = mapkit_core::assembled_track::composite::apply_source(&document, &source)?;
            Ok(serde_json::json!({"document": d}))
        }))
    }
    #[func]
    fn apply_surface_attachments(&self, document:GString, attachments:GString)->GString {
        response_warned(authoring(|| {
            let d=engine_document(&document.to_string())?;
            let items=serde_json::from_value(engine_value(&attachments.to_string())?).map_err(|e|mapkit_core::error("E_SURFACE_ATTACHMENT",e.to_string()))?;
            let next=mapkit_core::assembled_track::surface::apply(&d,items)?;
            Ok(serde_json::json!({"document":next}))
        }))
    }
    #[func]
    fn preview_surface_attachment(&self, document:GString, attachment:GString)->GString {
        response_warned(authoring(|| {
            let d=engine_document(&document.to_string())?;
            let item=serde_json::from_value(engine_value(&attachment.to_string())?).map_err(|e|mapkit_core::error("E_SURFACE_ATTACHMENT",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::surface::products(&d,&[item])?).unwrap())
        }))
    }
    #[func]
    fn surface_reference(&self, document:GString, reference:GString)->GString {
        response_warned(authoring(|| {
            let d=engine_document(&document.to_string())?;
            let r=serde_json::from_value(engine_value(&reference.to_string())?).map_err(|e|mapkit_core::error("E_SURFACE_REFERENCE",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::surface::resolve(&d,&r)?).unwrap())
        }))
    }
    #[func]
    fn road_design(&self, road: GString) -> GString {
        response((|| {
            let r: mapkit_core::Road = serde_json::from_value(engine_value(&road.to_string())?)
                .map_err(|e| mapkit_core::error("E_ROAD_DESIGN",e.to_string()))?;
            let design=if let Some(design)=r.design.clone(){design}else{
                let mut design=mapkit_core::road_design::from_points(&r.points)?;
                if r.kind!=mapkit_core::RoadKind::Ground {design.terrain_policy=mapkit_core::road_design::TerrainPolicy::Elevated;}
                design
            };
            Ok(serde_json::to_value(design).unwrap())
        })())
    }
    #[func]
    fn edit_road_design(&self, document: GString, road_id: GString, design: GString, width_cm: i64) -> GString {
        response_warned(authoring(|| {
            let d=engine_document(&document.to_string())?;
            let design=serde_json::from_value(engine_value(&design.to_string())?).map_err(|e|mapkit_core::error("E_ROAD_DESIGN",e.to_string()))?;
            let next=mapkit_core::road_design::edit(&d,&road_id.to_string(),design,u32::try_from(width_cm).map_err(|_|mapkit_core::error("E_ROAD_DESIGN","invalid width"))?)?;
            Ok(serde_json::json!({"document":next}))
        }))
    }
    #[func]
    fn road_surface_path(&self, road: GString) -> GString {
        response((|| {
            let r=serde_json::from_value(engine_value(&road.to_string())?).map_err(|e|mapkit_core::error("E_ROAD_SURFACE",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::road_design::path(&r)?).unwrap())
        })())
    }
    #[func]
    fn snap_track_surface(&self, instance: GString, sample: GString) -> GString {
        response((|| {
            let i=serde_json::from_value(engine_value(&instance.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            let s=serde_json::from_value(engine_value(&sample.to_string())?).map_err(|e|mapkit_core::error("E_ROAD_SURFACE",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::authoring::snap_surface(&i,&s)?).unwrap())
        })())
    }
    #[func]
    fn track_instance(&self, instance:GString)->GString {
        response((|| {
            let i=serde_json::from_value(engine_value(&instance.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::authoring::piece(&i)?).unwrap())
        })())
    }
    #[func]
    fn track_attachment_lines(&self, instance:GString, attachment:GString)->GString {
        response((|| {
            let i=serde_json::from_value(engine_value(&instance.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            let a=serde_json::from_value(engine_value(&attachment.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::authoring::attachment_lines(&i,&a)?).unwrap())
        })())
    }
    #[func]
    fn snap_track_instance(&self, instance:GString, target:GString)->GString {
        response((|| {
            let i=serde_json::from_value(engine_value(&instance.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            let t=serde_json::from_value(engine_value(&target.to_string())?).map_err(|e|mapkit_core::error("E_TRACK_SOURCE",e.to_string()))?;
            Ok(serde_json::to_value(mapkit_core::assembled_track::authoring::snap(&i,&t)?).unwrap())
        })())
    }
    #[func]
    fn generate_track(&self, settings: GString, destination: GString) -> GString {
        response((|| {
            let settings=serde_json::from_value(engine_value(&settings.to_string())?)
                .map_err(|e|mapkit_core::error("E_TRACK_SETTINGS",e.to_string()))?;
            mapkit_package::assembled_track::save(&settings,std::path::Path::new(&destination.to_string()))
        })())
    }
    #[func]
    fn course_corridor(&self, raw: GString) -> GString {
        response_warned(self.scoped(|| (|| {
            let p=self.package.as_ref().ok_or_else(||mapkit_core::error("E_STATE","open package first"))?;
            let course:mapkit_core::course::Course=mapkit_core::course::decode(raw.to_string().as_bytes())?;
            course.validate(&p.inspection.world_content_hash,&p.document.bounds)?;
            mapkit_package::assembled_track::corridor(p,&course)
        })()))
    }
    #[func]
    fn verify_track(&self, course: GString) -> GString {
        response_warned(self.scoped(|| (|| {
            let p=self.package.as_ref().ok_or_else(||mapkit_core::error("E_STATE","open package first"))?;
            let c=mapkit_core::course::decode(course.to_string().as_bytes())?;
            mapkit_package::assembled_track::verify_course(&p.document,&p.inspection.world_content_hash,&c)?;
            // seed_verified: seed-sourced and compiled (stored geometry equals its
            // seed_source); it does not claim the current generator reproduces it.
            Ok(serde_json::json!({"seed_verified":p.document.assembled_track.as_ref().is_some_and(|a|a.authoring.is_none()),"assembly":p.document.assembled_track.as_ref().map(mapkit_core::assembled_track::runtime_metadata),"course":c}))
        })()))
    }
    #[func]
    fn track_json(&self) -> GString {
        response_warned(self.scoped(|| self.package.as_ref().ok_or_else(||mapkit_core::error("E_STATE","open package first"))
            .map(|p|serde_json::json!({"assembly":p.document.assembled_track.as_ref().map(mapkit_core::assembled_track::runtime_metadata),
                "grind_lines":p.document.grind_lines.iter().map(|l|l.resolved_json()).collect::<Vec<_>>(),
                "max_laps":p.document.assembled_track.as_ref().map_or(10,|a|if a.authoring.is_some(){10}else{a.settings.max_laps()}),
                "backdrop":p.document.backdrop}))))
    }
    #[func]
    fn track_start_surface(&self, x_cm: i64, y_cm: i64) -> GString {
        self.quiet(|| {
        self.package.as_ref().and_then(|p| p.document.assembled_track.as_ref())
            .and_then(|a| mapkit_core::assembled_track::start_surface_at(a, [x_cm,y_cm]))
            .map(|id| GString::from(id.as_str())).unwrap_or_default()
    })
    }
    #[func]
    fn special_track_bounds(&self, text: GString) -> GString {
        response((|| {
            let track: mapkit_core::special_track::SpecialTrack = serde_json::from_value(engine_value(&text.to_string())?)
                .map_err(|e|mapkit_core::error("E_GIMMICK",e.to_string()))?;
            if !track.valid() {return Err(mapkit_core::error("E_GIMMICK","invalid special track"));}
            Ok(serde_json::json!({"radius_cm":track.bound_radius()}))
        })())
    }

    #[func]
    fn validate_special_track_authoring(&self, text: GString) -> GString {
        response((|| {
            let track: mapkit_core::special_track::SpecialTrack = serde_json::from_value(engine_value(&text.to_string())?)
                .map_err(|e|mapkit_core::error("E_GIMMICK",e.to_string()))?;
            track.validate_authoring("track")?;
            Ok(serde_json::json!({}))
        })())
    }
    #[func]
    fn resolve_gimmick(&self, text: GString) -> GString {
        response((|| {
            let g: mapkit_core::gimmick::Gimmick = serde_json::from_value(engine_value(&text.to_string())?).map_err(|e|mapkit_core::error("E_GIMMICK",e.to_string()))?;
            if !g.valid() {return Err(mapkit_core::error("E_GIMMICK","invalid track/effect/bounds"));}
            Ok(g.resolved_json())
        })())
    }

    #[func]
    fn open_package(&mut self, path: GString) -> GString {
        self.package = None;
        self.draft = None;
        self.authoring = false;
        self.prepared.get_mut().clear();
        *self.presentation.get_mut() = Default::default();
        response(read(Path::new(&path.to_string())).map(|p| {
            let info = serde_json::to_value(&p.inspection).unwrap();
            self.visual_margin_cm = p
                .visual_margin_cm()
                .unwrap_or(i64::from(p.document.cell_size_cm));
            self.package = Some(p);
            info
        }))
    }
    #[func]
    fn open_package_budgeted(&mut self, path: GString, memory_limit: i64) -> GString {
        self.package = None;
        self.draft = None;
        self.authoring = false;
        self.prepared.get_mut().clear();
        *self.presentation.get_mut() = Default::default();
        if memory_limit <= 0 {
            return response(Err(mapkit_core::error(
                "E_MEMORY_BUDGET",
                "positive memory allowance required",
            )));
        }
        response(
            mapkit_package::read_with_budget(Path::new(&path.to_string()), memory_limit as u64)
                .map(|p| {
                    let info = serde_json::to_value(&p.inspection).unwrap();
                    self.visual_margin_cm = p
                        .visual_margin_cm()
                        .unwrap_or(i64::from(p.document.cell_size_cm));
                    self.package = Some(p);
                    info
                }),
        )
    }
    /// Caller-supplied validation allowance, checked before payload inflation.
    #[func]
    fn open_package_bytes_budgeted(
        &mut self,
        bytes: PackedByteArray,
        memory_limit: i64,
    ) -> GString {
        self.package = None;
        self.draft = None;
        self.authoring = false;
        self.prepared.get_mut().clear();
        *self.presentation.get_mut() = Default::default();
        if memory_limit <= 0 {
            return response(Err(mapkit_core::error(
                "E_MEMORY_BUDGET",
                "positive memory allowance required",
            )));
        }
        response(
            mapkit_package::read_bytes_with_budget(bytes.as_slice(), memory_limit as u64).map(
                |p| {
                    let info = serde_json::to_value(&p.inspection).unwrap();
                    self.visual_margin_cm = p
                        .visual_margin_cm()
                        .unwrap_or(i64::from(p.document.cell_size_cm));
                    self.package = Some(p);
                    info
                },
            ),
        )
    }
    /// The caller owns transfer/cache/session snapshot policy. MapKit only validates bytes.
    #[func]
    fn open_package_bytes(&mut self, bytes: PackedByteArray) -> GString {
        self.package = None;
        self.draft = None;
        self.authoring = false;
        self.prepared.get_mut().clear();
        *self.presentation.get_mut() = Default::default();
        response(read_bytes(bytes.as_slice()).map(|p| {
            let info = serde_json::to_value(&p.inspection).unwrap();
            self.visual_margin_cm = p
                .visual_margin_cm()
                .unwrap_or(i64::from(p.document.cell_size_cm));
            self.package = Some(p);
            info
        }))
    }
    /// Hot position lookup: no window expansion, geometry scan or JSON allocation.
    #[func]
    fn cell_at(&self, x_cm: i64, y_cm: i64) -> PackedInt32Array {
        self.quiet(|| {
        self.package.as_ref().and_then(|p| p.document.cell_at([x_cm, y_cm]))
            .map(|c| PackedInt32Array::from(&[c.x, c.y][..])).unwrap_or_default()
    })
    }
    /// Map topology is owned by MapKit; callers never reimplement cell-index constants.
    #[func]
    fn cell_window(&self, x_cm: i64, y_cm: i64) -> GString {
        response_warned(self.scoped(|| 
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| {
                    let cell = p
                        .document
                        .cell_at([x_cm, y_cm])
                        .ok_or_else(|| mapkit_core::error("E_CELL", "position outside map"))?;
                    Ok(serde_json::json!({
                        "cell": cell, "cells": p.document.driving_window([x_cm, y_cm]),
                        "bounds": p.document.bounds, "cell_bounds": p.document.cell_bounds(cell)?,
                        "cell_size_cm": p.document.cell_size_cm,
                        "visual_margin_cm": self.visual_margin_cm,
                        "world_scale": mapkit_core::WORLD_SCALE,
                        "scene_units_version": mapkit_core::SCENE_UNITS_VERSION,
                        "package_format_version": mapkit_core::PACKAGE_VERSION,
                        "recipe_version": p.document.recipe_version,
                        "generated_format_version": mapkit_core::GENERATED_VERSION,
                    }))
                }),
        ))
    }
    /// The user's own project directory, admitted in memory under the Authoring
    /// profile (no .memap round trip). v1 package/document budgets the game would
    /// refuse are returned as `warnings`; `package_sha256` is empty and
    /// `package_bytes` 0 because no package exists until `export_project`.
    #[func]
    fn open_project(&mut self, path: GString) -> GString {
        self.package = None;
        self.draft = None;
        self.authoring = false;
        self.prepared.get_mut().clear();
        *self.presentation.get_mut() = Default::default();
        response_warned(authoring(|| {
            let (d,f)=read_project(Path::new(&path.to_string()))?;
            self.authoring = true;
            if mapkit_core::assembled_track::composite::executable(&d).is_err() {
                let info=serde_json::json!({"draft":true,"map_id":d.map_id,"bounds":d.bounds,"free_roam":d.free_roam});
                self.draft=Some(d);
                return Ok(info);
            }
            let p=Package::from_project(d,f)?;
            let info=serde_json::to_value(&p.inspection).unwrap();
            self.visual_margin_cm=p.visual_margin_cm().unwrap_or(i64::from(p.document.cell_size_cm));
            self.package=Some(p);
            Ok(info)
        }))
    }
    /// Editor-only `*_authoring` package calls need an `open_project` bridge.
    fn require_project(&self) -> mapkit_core::Result<()> {
        if self.authoring { Ok(()) } else { Err(mapkit_core::error("E_STATE", "open_project required for authoring calls")) }
    }
    /// Non-JSON package reads: same profile, warnings dropped.
    fn quiet<T>(&self, work: impl FnOnce() -> T) -> T {
        if self.authoring { Profile::Authoring.run(|| Ok(work())).0.unwrap() } else { work() }
    }
    /// Package calls on an `open_project` bridge use the Authoring profile.
    fn scoped<T>(&self, work: impl FnOnce() -> mapkit_core::Result<T>) -> (mapkit_core::Result<T>, Vec<Warning>) {
        if self.authoring { authoring(work) } else { (work(), vec![]) }
    }

    #[func]
    fn overview_cost(&self) -> GString {
        response_warned(self.scoped(|| {
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| mapkit_core::overview(&p.document)?.cost())
                .map(|cost| serde_json::json!(cost))
        }))
    }
    #[func]
    fn overview_json(&self, max_json_bytes: i64) -> GString {
        let (result, warnings) = self.scoped(|| {
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| {
                    mapkit_core::overview(&p.document)?.to_json(max_json_bytes.max(0) as u64)
                })
        });
        match result {
            Ok(body) if warnings.is_empty() => GString::from(format!("{{\"ok\":true,\"data\":{body}}}").as_str()),
            Ok(body) => GString::from(format!("{{\"ok\":true,\"data\":{body},\"warnings\":{}}}", serde_json::to_string(&warnings).unwrap()).as_str()),
            Err(error) => response_warned((Err(error), warnings)),
        }
    }
    #[func]
    fn environment_json(&self) -> GString {
        response_warned(self.scoped(|| self.package.as_ref()
            .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
            .map(|p| serde_json::json!({"map_id":p.document.map_id,"profile":p.document.environment}))))
    }
    #[func]
    fn effective_course(&self, raw: GString) -> GString {
        response(mapkit_core::course::decode::<mapkit_core::course::Course>(raw.to_string().as_bytes())
            .map(|c| serde_json::to_value(c.effective()).unwrap()))
    }
    #[func]
    fn track_checkpoint(&self, sample: GString) -> GString {
        response(mapkit_core::course::decode::<mapkit_core::assembled_track::Sample>(sample.to_string().as_bytes())
            .map(|s| serde_json::to_value(mapkit_core::course::Checkpoint::from_track_sample(&s,String::new())).unwrap()))
    }
    #[func]
    fn checkpoint_edit_allowed(&self, checkpoints: GString, candidate: GString, replace: i64) -> GString {
        response((|| {
            // The engine parses all JSON numbers as floats. A probe or reloaded
            // draft must round-trip through the same exact integers as a new gate.
            if checkpoints.len() > 128 * 1024 || candidate.len() > 2048 {
                return Err(mapkit_core::error("E_CHECKPOINT", "gate edit exceeds the working limit"));
            }
            let points: Vec<mapkit_core::course::Checkpoint> = serde_json::from_value(engine_value(&checkpoints.to_string())?)
                .map_err(|e| mapkit_core::error("E_CHECKPOINT", e.to_string()))?;
            let next: mapkit_core::course::Checkpoint = serde_json::from_value(engine_value(&candidate.to_string())?)
                .map_err(|e| mapkit_core::error("E_CHECKPOINT", e.to_string()))?;
            if points.len()>64 || replace < -1 || replace >= points.len() as i64 {
                return Err(mapkit_core::error("E_CHECKPOINT","invalid edit index"));
            }
            Ok(serde_json::json!(!points.iter().enumerate().any(|(i,p)| i as i64 != replace && next.overlaps(p))))
        })())
    }
    #[func]
    fn courses_json(&self) -> GString {
        response_warned(self.scoped(|| self.package.as_ref().ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
            .map(|p| serde_json::json!({"map_id":p.document.map_id,"courses":p.document.courses.iter().map(|c| c.effective()).collect::<Vec<_>>()}))))
    }
    #[func]
    fn course_validation_json(&self, hash: GString) -> GString {
        self.quiet(|| {
        let h = hash.to_string();
        if !mapkit_core::course::valid_hash(&h) {
            return GString::new();
        }
        self.package
            .as_ref()
            .and_then(|p| p.files.get(&format!("course-validation/{h}.mevalidation")))
            .filter(|b| b.len() <= mapkit_core::course::VALIDATION_BYTES)
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(GString::from)
            .unwrap_or_default()
    })
    }
    #[func]
    fn package_preview_png(&self) -> PackedByteArray {
        self.quiet(|| {
        self.package.as_ref().and_then(|p|p.files.get(mapkit_package::preview::PATH))
            .map(|bytes|PackedByteArray::from(bytes.as_slice())).unwrap_or_default()
    })
    }
    #[func]
    fn inspect_package_preview(&self, bytes: PackedByteArray) -> GString {
        response(mapkit_package::preview::inspect(bytes.as_slice()).map(|preview|serde_json::to_value(preview).unwrap()))
    }
    #[func]
    fn sharing_work_bytes(&self) -> i64 {
        self.quiet(|| {
        self.package.as_ref().map(|p|mapkit_package::sharing::work_bytes(&p.inspection) as i64).unwrap_or(0)
    })
    }
    /// Worker-only export. Reuses the opened immutable snapshot; never overwrites.
    #[func]
    fn export_course_package(&self, course: GString, evidence: PackedByteArray, destination: GString, allowance: i64) -> GString {
        response_warned(self.scoped(|| (|| {
            let package=self.package.as_ref().ok_or_else(||mapkit_core::error("E_STATE","open package first"))?;
            if allowance < 0 || (allowance as u64) < mapkit_package::sharing::work_bytes(&package.inspection) {
                return Err(mapkit_core::error("E_MEMORY_BUDGET","package export exceeds reserved allowance"));
            }
            let course=mapkit_core::course::decode::<mapkit_core::course::Course>(course.to_string().as_bytes())?;
            let preview=if package.manifest.preview.is_some() {None} else {Some(mapkit_package::preview::overview(package,&course)?)};
            let bytes=mapkit_package::sharing::course_bytes(package,course,
                (!evidence.is_empty()).then(||evidence.as_slice().to_vec()),preview)?;
            mapkit_package::write_new(Path::new(&destination.to_string()),&bytes)?;
            Ok(serde_json::json!({"path":destination.to_string(),"package_sha256":mapkit_core::sha256(&bytes),"package_bytes":bytes.len(),"world_content_hash":package.inspection.world_content_hash}))
        })()))
    }
    #[func]
    fn document_json(&self) -> GString {
        if let Some(d)=&self.draft {return response_warned(self.scoped(|| Ok(serde_json::to_value(d).unwrap())));}
        response(
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .map(|p| serde_json::to_value(&p.document).unwrap()),
        )
    }
    #[func]
    fn estimate_chunk(&self, x: i32, y: i32) -> GString {
        response_warned(self.scoped(|| self.estimate_cached(Cell { x, y }, 500_000)))
    }
    /// Editor density estimate of an `open_project` bridge with an explicit
    /// triangle cap (the Editor passes 2,000,000). Estimates are upper bounds and
    /// never warn about triangles; generation does.
    #[func]
    fn estimate_chunk_authoring(&self, x: i32, y: i32, max_triangles: i64) -> GString {
        response_warned(authoring(|| {
            self.require_project()?;
            let max = mapkit_core::profile::authoring_triangles(max_triangles)?;
            self.estimate_cached(Cell { x, y }, max)
        }))
    }
    /// Editor full check of an `open_project` bridge: generation with an explicit
    /// cap; a cell above the game's 500,000 triangles warns `cell_triangles`.
    #[func]
    fn generate_chunk_packed_authoring(&self, x: i32, y: i32, max_triangles: i64) -> VarDictionary {
        packed::respond_warned(authoring(|| {
            self.require_project()?;
            let max = mapkit_core::profile::authoring_triangles(max_triangles)?;
            let p = self.package.as_ref().ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))?;
            let chunk = p.generate(Cell { x, y }, max)?;
            mapkit_core::profile::note_triangles(chunk.triangles.len());
            packed::pack(chunk)
        }))
    }
    fn estimate_cached(&self, cell: Cell, max_triangles: usize) -> mapkit_core::Result<serde_json::Value> {
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| {
                    let key = (cell, max_triangles, Profile::current() == Profile::Authoring);
                    if let Some(cost) = self.prepared.borrow().get(&key) {
                        return Ok(cost.clone());
                    }
                    let estimate = p.document.estimate(cell, max_triangles)?;
                    let mut cost = serde_json::json!(estimate);
                    cost["presentation_bytes"] = serde_json::json!(presentation::cost(
                        p,
                        cell,
                        &mut self.presentation.borrow_mut()
                    )?);
                    cost["visual_margin_cm"] = serde_json::json!(self.visual_margin_cm);
                    cost["archive_info"] = serde_json::json!({
                        "key": mapkit_core::archive_key(&p.inspection.world_content_hash, cell),
                        "max_bytes": mapkit_core::archive_limit(&estimate)});
                    // A bounded cache belongs to this validated snapshot and is reset on open.
                    if self.prepared.borrow().len() < mapkit_core::PREPARATION_CACHE_ENTRIES {
                        self.prepared.borrow_mut().insert(key, cost.clone());
                    }
                    Ok(cost)
                })
    }
    /// Display-only product; callers reserve source, generation and display first.
    #[func]
    fn estimate_far_chunk(&self, x: i32, y: i32) -> GString {
        response_warned(self.scoped(|| 
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| {
                    let cell = mapkit_core::Cell { x, y };
                    let mut cost = serde_json::json!(p.document.estimate(cell, 500_000)?);
                    cost["distant_triangles"] = serde_json::json!(p.distant_triangle_bound(cell)?);
                    cost["generation_scratch_bytes"] = serde_json::json!(
                        cost["generation_scratch_bytes"].as_u64().unwrap() + p.distant_workspace_bytes(cell)?);
                    cost["presentation_bytes"] = serde_json::json!(presentation::cost(
                        p,
                        cell,
                        &mut self.presentation.borrow_mut()
                    )?);
                    cost["visual_margin_cm"] = serde_json::json!(self.visual_margin_cm);
                    Ok(cost)
                }),
        ))
    }
    #[func]
    fn generate_far_chunk(&self, x: i32, y: i32) -> VarDictionary {
        packed::respond_warned(self.scoped(|| 
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| p.generate_distant(mapkit_core::Cell { x, y }))
                .map(distant::pack),
        ))
    }
    /// Bounded broad-phase plan; callers estimate and reserve each required cell.
    #[func]
    fn query_cells(
        &self,
        min_x: i64,
        min_y: i64,
        max_x: i64,
        max_y: i64,
        max_cells: i64,
    ) -> GString {
        response_warned(self.scoped(|| {
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| {
                    if !(1..=16_384).contains(&max_cells) {
                        return Err(mapkit_core::error(
                            "E_BUDGET",
                            "invalid query cell allowance",
                        ));
                    }
                    p.document.query_cells(
                        &mapkit_core::Bounds {
                            min: [min_x, min_y],
                            max: [max_x, max_y],
                        },
                        max_cells as usize,
                    )
                })
                .map(|plan| serde_json::json!(plan))
        }))
    }
    /// Exact integer centimetres and indexed triangle metadata; no JSON geometry copy.
    #[func]
    fn generate_chunk_packed(&self, x: i32, y: i32) -> VarDictionary {
        packed::respond_warned(self.scoped(|| {
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| p.generate(Cell { x, y }, 500_000))
                .and_then(packed::pack)
        }))
    }
    /// Opt-in presentation bytes for a prepared/restored chunk. Caller reserves estimate first.
    #[func]
    fn with_presentation(&self, data: VarDictionary) -> VarDictionary {
        packed::respond_warned(self.scoped(|| {
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| presentation::decorate(p, data, &mut self.presentation.borrow_mut()))
        }))
    }
    /// Archive identity and pre-allocation size bound; storage/leases belong to callers.
    #[func]
    fn chunk_archive_info(&self, x: i32, y: i32) -> GString {
        response_warned(self.scoped(|| (|| {
            let p = self
                .package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))?;
            let cell = Cell { x, y };
            let cost = p.document.estimate(cell, 500_000)?;
            Ok(
                serde_json::json!({"key": mapkit_core::archive_key(&p.inspection.world_content_hash, cell),
                "max_bytes": mapkit_core::archive_limit(&cost)}),
            )
        })()))
    }
    #[func]
    fn generate_chunk_archived(&self, x: i32, y: i32, max_bytes: i64) -> VarDictionary {
        packed::respond_warned(self.scoped(|| (|| {
            let p = self
                .package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))?;
            let cell = Cell { x, y };
            let chunk = p.generate(cell, 500_000)?;
            mapkit_core::cancellation::checkpoint()?;
            let archive = mapkit_core::encode_archive(
                &chunk,
                &mapkit_core::archive_key(&p.inspection.world_content_hash, cell),
                max_bytes.max(0) as u64,
            )
            .ok();
            let mut data = packed::pack(chunk)?;
            if let Some(bytes) = archive {
                data.set("archive", &PackedByteArray::from(bytes.as_slice()));
            }
            Ok(data)
        })()))
    }
    #[func]
    fn restore_chunk_archive(&self, x: i32, y: i32, bytes: PackedByteArray) -> VarDictionary {
        packed::respond_warned(self.scoped(|| ((|| {
            let p = self
                .package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))?;
            let cell = Cell { x, y };
            let cost = p.document.estimate(cell, 500_000)?;
            mapkit_core::decode_archive(
                bytes.as_slice(),
                &mapkit_core::archive_key(&p.inspection.world_content_hash, cell),
                cell,
                &cost,
            )
        })()).and_then(packed::pack)))
    }
    #[func]
    fn generate_chunk_occupied_packed(&self, x: i32, y: i32, max_solids: i64) -> VarDictionary {
        occupied::response_warned(self.scoped(|| 
            if !(0..=mapkit_core::MAX_OCCUPIED_SOLIDS as i64).contains(&max_solids) {
                Err(mapkit_core::error(
                    "E_BUDGET",
                    "invalid occupied solid allowance",
                ))
            } else {
                self.package
                    .as_ref()
                    .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                    .and_then(|p| {
                        p.generate_with_occupancy(Cell { x, y }, 500_000, max_solids as usize)
                    })
            },
        ))
    }
    #[func]
    fn generate_chunk(&self, x: i32, y: i32) -> GString {
        response_warned(self.scoped(|| 
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| p.generate(Cell { x, y }, 500_000))
                .map(|chunk| {
                    let hash = chunk.hash().unwrap();
                    serde_json::json!({"chunk":chunk,"generated_sha256":hash})
                }),
        ))
    }
    /// Editor draft preview (Authoring profile). `max_triangles` defaults to the
    /// game's 500,000; the Editor passes up to 2,000,000 and gets `cell_triangles`.
    #[func]
    fn preview_document_packed(&self, document: GString, x: i32, y: i32, #[opt(default = 500_000)] max_triangles: i64) -> VarDictionary {
        packed::respond_warned(authoring(|| {
            let max_triangles = mapkit_core::profile::authoring_triangles(max_triangles)?;
            let d = engine_document(&document.to_string())?;
            if !d.assets.is_empty() || !d.heightmaps.is_empty() {
                return Err(mapkit_core::error(
                    "E_STATE",
                    "assets/heightmaps require saved project preview",
                ));
            }
            let c = mapkit_core::generate(GenerationInput {
                document: &d,
                cell: Cell { x, y },
                heightgrid: None,
                max_triangles,
            })?;
            mapkit_core::profile::note_triangles(c.triangles.len());
            presentation::decorate_document(
                &d,
                &std::collections::BTreeMap::new(),
                packed::pack(c)?,
            )
        }))
    }
    #[func]
    fn preview_document(&self, document: GString, x: i32, y: i32, #[opt(default = 500_000)] max_triangles: i64) -> GString {
        response_warned(authoring(|| {
            let max_triangles = mapkit_core::profile::authoring_triangles(max_triangles)?;
            let d = engine_document(&document.to_string()).map_err(|e|mapkit_core::error("E_JSON",e.to_string()))?;
            let chunk = mapkit_core::generate(GenerationInput{document:&d,cell:Cell{x,y},heightgrid:None,max_triangles})?;
            mapkit_core::profile::note_triangles(chunk.triangles.len());
            Ok(serde_json::json!({"generated_sha256":chunk.hash().unwrap(),"chunk":chunk}))
        }))
    }
    #[func]
    fn seal_course(&self, definition: GString, extent: PackedInt64Array) -> GString {
        response((|| {
            let v = extent.as_slice();
            if v.len() != 4 {
                return Err(mapkit_core::error(
                    "E_COURSE_BOUNDS",
                    "four bounds coordinates required",
                ));
            }
            let b = mapkit_core::Bounds {
                min: [v[0], v[1]],
                max: [v[2], v[3]],
            };
            let body = mapkit_core::course::decode(definition.to_string().as_bytes())?;
            let course = mapkit_core::course::Course::from_definition(body, &b)?;
            Ok(
                serde_json::json!({"document":course,"canonical":String::from_utf8(canonical(&course)?).unwrap()}),
            )
        })())
    }
    #[func]
    fn validate_document(&self, document: GString) -> GString {
        response(
            engine_document(&document.to_string())
                .map_err(|e| mapkit_core::error("E_JSON", e.to_string()))
                .and_then(|mut d| {
                    d.normalize();
                    d.validate()?;
                    Ok(serde_json::json!({"canonical": String::from_utf8(canonical(&d)?).unwrap(), "document":d}))
                }),
        )
    }
    /// `validate_document` for the user's own document (Authoring profile):
    /// the same keys, plus `warnings` for budgets the game would refuse.
    #[func]
    fn validate_document_authoring(&self, document: GString) -> GString {
        response_warned(authoring(|| {
            let mut d = engine_document(&document.to_string())
                .map_err(|e| mapkit_core::error("E_JSON", e.to_string()))?;
            d.normalize();
            d.validate()?;
            Ok(serde_json::json!({"canonical": String::from_utf8(canonical(&d)?).unwrap(), "document":d}))
        }))
    }
    #[func]
    fn reseal_track_document(&self, document: GString) -> GString {
        response_warned(authoring(|| {
            let mut d = engine_document(&document.to_string())?;
            mapkit_package::assembled_track::reseal(&mut d)?;
            Ok(serde_json::json!({"document":d}))
        }))
    }
    /// A seed document with a stale generator fingerprint, recompiled from its
    /// stored seed_source with a fresh course.
    #[func]
    fn reseal_seed_track_document(&self, document: GString) -> GString {
        response_warned(authoring(|| reseal_seed_track_json(&document.to_string())))
    }
    #[func]
    fn export_project(&self, path: GString, destination: GString) -> GString {
        response(
            read_project(Path::new(&path.to_string()))
                .and_then(|(d, f)| pack_bytes(d, f))
                .and_then(|bytes| {
                    let p = read_bytes(&bytes)?;
                    write_new(Path::new(&destination.to_string()), &bytes)?;
                    Ok(serde_json::to_value(p.inspection).unwrap())
                }),
        )
    }
    /// Restore only the already validated immutable package. Never replace a project.
    #[func]
    fn unpack_source(&self, destination: GString) -> GString {
        response_warned(self.scoped(|| 
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|package| {
                    mapkit_package::unpack(package, Path::new(&destination.to_string()))?;
                    Ok(serde_json::json!({"path": destination.to_string()}))
                }),
        ))
    }
    /// Reserve before native generation; retain output allowance through decode/use.
    #[func]
    fn surface_options_limits(&self) -> GString {
        response(Ok(serde_json::json!({
            "max_candidates": mapkit_core::MAX_SURFACE_OPTIONS,
            "max_id_bytes": mapkit_core::MAX_SURFACE_ID_BYTES,
            "reserved_bytes": mapkit_core::SURFACE_OPTIONS_BYTES,
        })))
    }
    /// Local source cross-section for an already identified surface. No
    /// inference across levels, no geometry generation and no clearance proof.
    #[func]
    fn road_section(&self, x_cm: i64, y_cm: i64, surface: GString) -> GString {
        response(self.package.as_ref()
            .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
            .map(|package| {
                let id = surface.to_string();
                let Some(road) = package.document.roads.iter().find(|road| road.id == id) else {
                    return serde_json::Value::Null;
                };
                let Some(i) = road_section::nearest(&road.points, &road.widths_cm, [x_cm, y_cm]) else {
                    return serde_json::Value::Null;
                };
                serde_json::json!({"segment":i, "from_cm":road.points[i],
                    "to_cm":road.points[i+1], "width_cm":road.widths_cm[i]})
            }))
    }
    #[func]
    fn spawn_options(&self, x_cm: i64, y_cm: i64) -> GString {
        response_warned(self.scoped(|| 
            self.package
                .as_ref()
                .ok_or_else(|| mapkit_core::error("E_STATE", "open package first"))
                .and_then(|p| {
                    let cell = p
                        .document
                        .cell_at([x_cm, y_cm])
                        .ok_or_else(|| mapkit_core::error("E_SPAWN", "outside map"))?;
                    let chunk = p.generate(cell, 500_000)?;
                    mapkit_core::cancellation::checkpoint()?;
                    let options = chunk.spawn_options([x_cm, y_cm])?;
                    Ok(serde_json::json!({"surfaces": options}))
                }),
        ))
    }
    #[func]
    fn spawn(&self, x_cm: i64, y_cm: i64, surface: GString) -> GString {
        response_warned(self.scoped(|| self.package.as_ref().ok_or_else(||mapkit_core::error("E_STATE","open package first")).and_then(|p| {
            let cell=p.document.cell_at([x_cm,y_cm]).ok_or_else(||mapkit_core::error("E_SPAWN","outside map"))?;
            let position=p.generate(cell,500_000)?.spawn(&SpawnRequest{position_cm:[x_cm,y_cm],surface_id:surface.to_string()})?;
            Ok(serde_json::json!({"position_cm":position,"window":p.document.window([x_cm,y_cm])}))
        })))
    }
    /// Source identity only; no geometry generation, file access or retained cache.
    #[func]
    fn is_road_surface(&self, surface: GString) -> bool {
        self.quiet(|| {
        let id = surface.to_string();
        self.package
            .as_ref()
            .is_some_and(|p| p.document.roads.iter().any(|road| road.id == id) || (p.document.assembled_track.is_some() && id.starts_with("assembled-road-")))
    })
    }
    /// Exact local bounds without serializing the full editing document.
    #[func]
    fn map_bounds(&self) -> PackedInt64Array {
        self.quiet(|| {
        self.package
            .as_ref()
            .map(|p| {
                PackedInt64Array::from(
                    &[
                        p.document.bounds.min[0],
                        p.document.bounds.min[1],
                        p.document.bounds.max[0],
                        p.document.bounds.max[1],
                    ][..],
                )
            })
            .unwrap_or_default()
    })
    }
    /// Caller must reserve generation cost and invoke on its bounded worker.
    #[func]
    fn surface_probe(&self, x_cm: i64, y_cm: i64, surface: GString) -> GString {
        response_warned(self.scoped(|| self.package.as_ref().ok_or_else(||mapkit_core::error("E_STATE","open package first")).and_then(|p| {
            let point = [x_cm, y_cm];
            let cell = p.document.cell_at(point).ok_or_else(||mapkit_core::error("E_SPAWN","outside map"))?;
            let chunk = p.generate(cell, 500_000)?;
            let sample = chunk.surface_probe(&SpawnRequest { position_cm: point, surface_id: surface.to_string() })?;
            let hit = |chunk: &mapkit_core::GeneratedChunk|
                mapkit_core::barrier::blocks_surface(&p.document, chunk, sample.position_cm);
            let mut blocked_by_barrier = hit(&chunk);
            drop(chunk);
            for owner in mapkit_core::barrier::adjacent_owners(&p.document, cell, point) {
                if blocked_by_barrier { break; }
                blocked_by_barrier = hit(&p.generate(owner, 500_000)?);
            }
            let is_road = p.document.roads.iter().any(|r| r.id == sample.surface_id);
            let blocked_by_building = p.document.buildings.iter().flat_map(|b| b.solids()).any(|b|
                b.contains(point) && sample.position_cm[1] >= b.base_cm
                && sample.position_cm[1] <= b.base_cm + b.height_cm as i64);
            Ok(serde_json::json!({"position_cm":sample.position_cm,"normal_q":sample.normal_q,
                "surface_id":sample.surface_id,"is_road":is_road,"blocked_by_building":blocked_by_building,
                "blocked_by_barrier":blocked_by_barrier}))
        })))
    }
    #[func]
    fn canonical_document(&self) -> GString {
        self.quiet(|| {
        self.package
            .as_ref()
            .and_then(|p| canonical(&p.document).ok())
            .map(|b| GString::from(String::from_utf8(b).unwrap().as_str()))
            .unwrap_or_default()
    })
    }
}

#[cfg(test)]
mod tests {
    /// Godot's JSON hands every number over as a float.
    fn godot_numbers(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => {
                *v = serde_json::json!(n.as_f64().unwrap());
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(godot_numbers),
            serde_json::Value::Object(o) => o.values_mut().for_each(godot_numbers),
            _ => {}
        }
    }
    #[test]
    fn reseal_seed_track_json_recompiles_a_stale_engine_document() {
        use mapkit_core::assembled_track::{Length, Settings};
        let settings = Settings { seed: 1, circuit: false, length: Length::Short, ..Settings::default() };
        let mut current = mapkit_package::assembled_track::generate(&settings).unwrap();
        current.free_roam = true;
        current.backdrop = Some("snow_mountain".into());
        mapkit_package::assembled_track::reseal(&mut current).unwrap();
        let mut stale = current.clone();
        stale.assembled_track.as_mut().unwrap().generator_fingerprint = "0".repeat(64);
        stale.courses.clear();
        let mut text = serde_json::to_value(&stale).unwrap();
        godot_numbers(&mut text);
        let out = super::reseal_seed_track_json(&text.to_string()).unwrap();
        let resealed: mapkit_core::MapDocument = serde_json::from_value(out["document"].clone()).unwrap();
        assert_eq!(resealed, current);
        let authored = mapkit_package::assembled_track::compile_source(
            &mapkit_core::assembled_track::authoring::shortcut_source()).unwrap();
        let text = serde_json::to_string(&authored).unwrap();
        assert_eq!(super::reseal_seed_track_json(&text).unwrap_err().code, "E_TRACK_REQUIRED");
    }
}
