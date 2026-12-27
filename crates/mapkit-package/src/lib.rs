//! Bounded package I/O adapter. The core never opens files or reads a clock.
pub mod assembled_track;
pub mod track_environment;
pub mod working;
pub mod water_edit;
pub mod road_audit;
use mapkit_core::*;
use mapkit_core::profile::Budget;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{write::FileOptions, ZipArchive, ZipWriter};

pub const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_EXPANDED_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_DOCUMENT_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_FILES: usize = 8192;
/// Editor project-directory budgets (Authoring profile): above the v1 package
/// value a project still opens with a warning; the raised guard bounds memory.
pub const PROJECT_DOCUMENT: Budget = Budget { code: "document_bytes", limit: MAX_DOCUMENT_BYTES, guard: 1024 * 1024 * 1024,
    message: "Document is larger than the v1 package document limit", runtime_rejects: true };
pub const PROJECT_ENTRY: Budget = Budget { code: "package_entry_bytes", limit: MAX_ENTRY_BYTES, guard: 1024 * 1024 * 1024,
    message: "A project file is larger than the v1 package entry limit", runtime_rejects: true };
pub const PROJECT_EXPANDED: Budget = Budget { code: "expanded_bytes", limit: MAX_EXPANDED_BYTES, guard: 4 * 1024 * 1024 * 1024,
    message: "Project files are larger than the v1 expanded package limit", runtime_rejects: true };
pub const PROJECT_FILES: Budget = Budget { code: "package_files", limit: MAX_FILES as u64, guard: 65_536,
    message: "Project has more files than a v1 package allows", runtime_rejects: true };
pub const PROJECT_MANIFEST: Budget = Budget { code: "manifest_bytes", limit: MAX_MANIFEST_BYTES, guard: 256 * 1024 * 1024,
    message: "Package manifest is larger than the v1 manifest limit", runtime_rejects: true };
const PREVIEW_DISPLAY: Budget = Budget { code: "preview_display", limit: 128 * 1024 * 1024, guard: 1024 * 1024 * 1024,
    message: "Cell preview display resources are very large", runtime_rejects: false };
mod assets;
mod audit_hash;
mod container;
pub mod barrier_design;
pub mod distant;
use assets::validate_assets;
/// Apply the package's resource safety checks to a bounded draft-cell asset set.
pub fn preview_asset_cost(d:&MapDocument,files:&BTreeMap<String,Vec<u8>>,instances:usize)->Result<u64> {
    validate_assets(d,files)?;
    let mut bytes=0;
    let mut largest=0;
    for a in &d.assets {
        let payload=files.get(&a.path).ok_or_else(||error("E_REFERENCE","preview asset missing"))?;
        bytes+=assets::presentation_cost(&a.path,payload);
        largest=largest.max(assets::instance_cost(&a.path,payload));
    }
    bytes+=largest*instances as u64;
    PREVIEW_DISPLAY.check(bytes,||error("E_BUDGET","preview display resources exceed allowance"))?;
    Ok(bytes)
}
mod audit_json;
mod audit_memory;
mod read_cost;
pub use read_cost::{inspect_read_cost, ReadCost};
mod export_limits;
pub mod indexed;
mod write;
pub use write::write_new;
pub mod preview;
pub mod sharing;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileRecord {
    pub path: String,
    #[schemars(range(max = 134217728))]
    pub size: u64,
    #[schemars(length(equal = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackageManifest {
    #[schemars(regex(pattern = "^memap$"))]
    pub format: String,
    /// Required MapKit reader contract. A current reader accepts only this value.
    #[schemars(range(min = 1, max = 1))]
    pub format_version: u32,
    #[schemars(range(min = 1, max = 1))]
    pub recipe_version: u32,
    #[schemars(range(min = 1, max = 1))]
    pub generated_version: u32,
    #[schemars(length(min = 1, max = 128))]
    pub map_id: String,
    pub revision: u32,
    pub bounds: Bounds,
    #[schemars(range(min = 200, max = 102400))]
    pub cell_size_cm: u32,
    #[schemars(range(max = 9007199254740991u64))]
    pub seed: u64,
    #[schemars(regex(pattern = "^(default|urban|rural)$"))]
    pub theme: String,
    #[schemars(regex(pattern = r"^document\.json$"))]
    pub document: String,
    #[schemars(length(min = 1, max = 8192))]
    pub files: Vec<FileRecord>,
    pub assets: Vec<Asset>,
    pub attributions: Vec<Attribution>,
    pub provenance: Provenance,
    #[schemars(length(equal = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub world_content_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<preview::Preview>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inspection {
    pub free_roam: bool,
    pub package_sha256: String,
    pub world_content_hash: String,
    pub package_bytes: u64,
    pub expanded_bytes: u64,
    pub base_data_bytes: u64,
    pub user_asset_bytes: u64,
    pub cell_count: usize,
    pub retained_memory_bytes: u64,
    pub validation_peak_bytes: u64,
}
pub struct Package {
    pub manifest: PackageManifest,
    pub document: PreparedMap,
    pub files: BTreeMap<String, Vec<u8>>,
    pub inspection: Inspection,
}
fn io(e: impl std::fmt::Display) -> Error {
    error("E_IO", e.to_string())
}
fn zip_error(e: impl std::fmt::Display) -> Error {
    error("E_ZIP", e.to_string())
}
fn json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_value(json_value::<false>(bytes)?).map_err(|e| error("E_JSON", e.to_string()))
}
/// Strict resource JSON: reject duplicate keys and nonfinite numbers while
/// allowing floating-point parameters. Map documents additionally require integers.
pub fn parse_resource_json(bytes: &[u8]) -> Result<serde_json::Value> {
    json_value::<true>(bytes)
}
fn json_value<const FLOAT: bool>(bytes: &[u8]) -> Result<serde_json::Value> {
    // Reject duplicate object keys before typed deserialization, including nested metadata.
    struct Unique<const FLOAT: bool>;
    impl<'de, const FLOAT: bool> serde::de::Visitor<'de> for Unique<FLOAT> {
        type Value = serde_json::Value;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("JSON without duplicate keys")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut values = serde_json::Map::new();
            while let Some((key, value)) = map.next_entry::<String, Strict<FLOAT>>()? {
                if values.insert(key, value.0).is_some() {
                    return Err(serde::de::Error::custom("duplicate JSON key"));
                }
            }
            Ok(serde_json::Value::Object(values))
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut values = vec![];
            while let Some(v) = seq.next_element::<Strict<FLOAT>>()? {
                values.push(v.0);
            }
            Ok(values.into())
        }
        fn visit_bool<E: serde::de::Error>(self, v: bool) -> std::result::Result<Self::Value, E> {
            Ok(v.into())
        }
        fn visit_i64<E: serde::de::Error>(self, v: i64) -> std::result::Result<Self::Value, E> {
            Ok(v.into())
        }
        fn visit_u64<E: serde::de::Error>(self, v: u64) -> std::result::Result<Self::Value, E> {
            Ok(v.into())
        }
        fn visit_f64<E: serde::de::Error>(self, v: f64) -> std::result::Result<Self::Value, E> {
            if FLOAT && v.is_finite() {
                Ok(v.into())
            } else {
                Err(E::custom("only integer JSON numbers supported"))
            }
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> std::result::Result<Self::Value, E> {
            Ok(v.into())
        }
        fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
            Ok(serde_json::Value::Null)
        }
    }
    struct Strict<const FLOAT: bool>(serde_json::Value);
    impl<'de, const FLOAT: bool> Deserialize<'de> for Strict<FLOAT> {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
            d.deserialize_any(Unique::<FLOAT>).map(Strict)
        }
    }
    let value = serde_json::from_slice::<Strict<FLOAT>>(bytes)
        .map_err(|e| error("E_JSON", e.to_string()))?;
    Ok(value.0)
}
fn content_hash(document: &MapDocument, files: &BTreeMap<String, Vec<u8>>) -> Result<String> {
    let mut doc = document.clone();
    doc.normalize();
    let mut value = serde_json::to_value(doc).map_err(io)?;
    value.as_object_mut().unwrap().remove("provenance");
    value.as_object_mut().unwrap().remove("attributions");
    value.as_object_mut().unwrap().remove("courses");
    // Display-only scenery; the streamed audit serializer omits it as well.
    value.as_object_mut().unwrap().remove("backdrop");
    let hashes: BTreeMap<_, _> = files
        .iter()
        .filter(|(p, _)| p.as_str() != "document.json" && p.as_str() != preview::PATH && !p.starts_with("course-validation/"))
        .map(|(p, b)| (p, sha256(b)))
        .collect();
    Ok(sha256(&canonical(&(value, hashes))?))
}
fn validate_course_files(d: &MapDocument, files: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    for reference in d.courses.iter().filter_map(|c| c.validation.as_ref()) {
        let bytes = files
            .get(&reference.path)
            .ok_or_else(|| error("E_REFERENCE", "missing course validation"))?;
        if bytes.len() != reference.bytes as usize || sha256(bytes) != reference.sha256 {
            return Err(error("E_HASH", "course validation size/hash mismatch"));
        }
    }
    Ok(())
}
fn references(d: &MapDocument) -> Result<BTreeSet<String>> {
    if d.assets
        .iter()
        .flat_map(|a| a.paths())
        .chain(d.heightmaps.iter().map(|h| &h.path))
        .any(|p| p.starts_with("course-validation/"))
    {
        return Err(error(
            "E_PATH",
            "course-validation is reserved for completion records",
        ));
    }
    let mut paths = BTreeSet::from(["document.json".into()]);
    let mut folded = BTreeSet::from(["document.json".to_string(), "manifest.json".to_string(), preview::PATH.to_string()]);
    for p in d
        .heightmaps
        .iter()
        .map(|h| &h.path)
        .chain(d.assets.iter().flat_map(|a| a.paths()))
        .chain(
            d.courses
                .iter()
                .filter_map(|c| c.validation.as_ref().map(|v| &v.path)),
        )
    {
        if !safe_path(p) || p == "document.json" || p == "manifest.json" || p == preview::PATH {
            return Err(error("E_PATH", "unsafe/reserved reference"));
        }
        if paths.contains(p) {
            continue;
        }
        if !folded.insert(p.to_ascii_lowercase()) {
            return Err(error("E_PATH", "case-colliding reference"));
        }
        paths.insert(p.clone());
    }
    Ok(paths)
}
pub fn decode_heightmap(h: &Heightmap, cell_size: u32, bytes: &[u8]) -> Result<HeightGrid> {
    assets::png_envelope(bytes).map_err(|e| error("E_HEIGHTMAP", e.message))?;
    if h.spacing_cm < 200
        || !(200..=102_400).contains(&cell_size)
        || !cell_size.is_multiple_of(200)
        || !cell_size.is_multiple_of(h.spacing_cm)
        || h.step_cm == 0
        || h.step_cm > 100
        || h.offset_cm.unsigned_abs() > 1_000_000
    {
        return Err(error("E_HEIGHTMAP", "invalid heightmap decode parameters"));
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_limits(png::Limits {
        bytes: 8 * 1024 * 1024,
    });
    let mut reader = decoder
        .read_info()
        .map_err(|e| error("E_HEIGHTMAP", e.to_string()))?;
    let side = cell_size / h.spacing_cm + 1;
    let info = reader.info();
    if info.width != side
        || info.height != side
        || info.bit_depth != png::BitDepth::Sixteen
        || info.color_type != png::ColorType::Grayscale
    {
        return Err(error(
            "E_HEIGHTMAP",
            "expected single-channel 16-bit grid with shared edge samples",
        ));
    }
    let mut data = vec![0; reader.output_buffer_size()];
    let result = reader
        .next_frame(&mut data)
        .map_err(|e| error("E_HEIGHTMAP", e.to_string()))?;
    reader
        .finish()
        .map_err(|e| error("E_HEIGHTMAP", e.to_string()))?;
    let heights_cm = data[..result.buffer_size()]
        .chunks_exact(2)
        .map(|v| h.offset_cm + u16::from_be_bytes([v[0], v[1]]) as i64 * h.step_cm as i64)
        .collect();
    Ok(HeightGrid {
        side: side as usize,
        heights_cm,
    })
}
fn validate_heightmaps(d: &MapDocument, files: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    validate_heightmaps_region(d, files, None)
}
fn validate_heightmaps_region(
    d: &MapDocument,
    files: &BTreeMap<String, Vec<u8>>,
    region: Option<CellRegion>,
) -> Result<()> {
    // Keep only seams, rather than every decoded map-sized grid at once.
    // Direction order: west, east, south, north (local y grows north).
    let mut grids = BTreeMap::new();
    for h in &d.heightmaps {
        let g = decode_heightmap(h, d.cell_size_cm, &files[&h.path])?;
        let edges: [Vec<i64>; 4] = [
            (0..g.side).map(|i| g.heights_cm[i * g.side]).collect(),
            (0..g.side)
                .map(|i| g.heights_cm[i * g.side + g.side - 1])
                .collect(),
            g.heights_cm[..g.side].to_vec(),
            g.heights_cm[(g.side - 1) * g.side..].to_vec(),
        ];
        grids.insert(h.cell, (h, edges));
    }
    // Only a non-flat descriptor or its west/south neighbor can create a seam.
    // This remains bounded by source descriptors, not world area.
    let cells: BTreeSet<Cell> = d
        .heightmaps
        .iter()
        .flat_map(|h| {
            [
                h.cell,
                Cell {
                    x: h.cell.x - 1,
                    y: h.cell.y,
                },
                Cell {
                    x: h.cell.x,
                    y: h.cell.y - 1,
                },
            ]
        })
        .filter(|c| d.has_cell(*c))
        .collect();
    for c in cells {
        for n in [Cell { x: c.x + 1, y: c.y }, Cell { x: c.x, y: c.y + 1 }] {
            if !d.has_cell(n) || region.is_some_and(|r| !r.contains(c) && !r.contains(n)) {
                continue;
            }
            let (a, b) = (grids.get(&c), grids.get(&n));
            if a.is_none() && b.is_none() {
                continue;
            }
            let spacing = a
                .map(|(h, _)| h.spacing_cm)
                .or_else(|| b.map(|(h, _)| h.spacing_cm))
                .unwrap();
            if a.is_some_and(|(h, _)| h.spacing_cm != spacing)
                || b.is_some_and(|(h, _)| h.spacing_cm != spacing)
            {
                return Err(error("E_SEAM", "adjacent heightmap spacing must match"));
            }
            let count = (d.cell_size_cm / spacing + 1) as usize;
            for i in 0..count {
                let av = a.map_or(d.terrain_base_cm, |(_, g)| {
                    if c.x != n.x {
                        g[1][i]
                    } else {
                        g[3][i]
                    }
                });
                let bv = b.map_or(d.terrain_base_cm, |(_, g)| {
                    if c.x != n.x {
                        g[0][i]
                    } else {
                        g[2][i]
                    }
                });
                if av != bv {
                    return Err(error(
                        "E_SEAM",
                        format!("terrain boundary differs at {c:?} / {n:?}"),
                    ));
                }
            }
        }
    }
    Ok(())
}
fn bounded_read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(io)?;
    if file.metadata().map_err(io)?.len() > limit {
        return Err(error("E_LIMIT", "file exceeds supported profile"));
    }
    let mut bytes = vec![];
    let mut reader = file.take(limit + 1);
    let mut block = [0u8; 64 * 1024];
    loop {
        mapkit_core::cancellation::checkpoint()?;
        let count = reader.read(&mut block).map_err(io)?;
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&block[..count]);
    }
    if bytes.len() as u64 > limit {
        return Err(error("E_LIMIT", "file grew beyond limit"));
    }
    Ok(bytes)
}
/// Budgets follow the active profile: Runtime (default) refuses the v1 package
/// limits; inside an Authoring scope they warn up to the raised project guards.
pub fn read_project(path: &Path) -> Result<(MapDocument, BTreeMap<String, Vec<u8>>)> {
    let root = path.canonicalize().map_err(io)?;
    let doc_path = root.join("document.json").canonicalize().map_err(io)?;
    if !doc_path.starts_with(&root) {
        return Err(error("E_PATH", "document symlink escapes project"));
    }
    let document = bounded_read(&doc_path, PROJECT_DOCUMENT.active_limit())?;
    PROJECT_DOCUMENT.check(document.len() as u64, || error("E_LIMIT", "file exceeds supported profile"))?;
    let mut d: MapDocument = json(&document)?;
    drop(document);
    d.normalize();
    d.validate()?;
    let mut files = BTreeMap::new();
    let mut total = 0u64;
    let mut paths = references(&d)?;
    if root.join(preview::PATH).exists() { paths.insert(preview::PATH.into()); }
    for p in paths {
        let actual = root.join(&p).canonicalize().map_err(io)?;
        if !actual.starts_with(&root) {
            return Err(error("E_PATH", "reference escapes project"));
        }
        let bytes = if p == "document.json" {
            canonical(&d)?
        } else if p == preview::PATH {
            bounded_read(&actual, preview::MAX_BYTES)?
        } else {
            let bytes = bounded_read(&actual, PROJECT_ENTRY.active_limit())?;
            PROJECT_ENTRY.check(bytes.len() as u64, || error("E_LIMIT", "file exceeds supported profile"))?;
            bytes
        };
        total += bytes.len() as u64;
        PROJECT_EXPANDED.check(total, || error("E_LIMIT", "project exceeds expanded byte budget"))?;
        files.insert(p, bytes);
    }
    export_limits::payload_size(files.iter().map(|(p, b)| (p.as_str(), b.len() as u64)))?;
    validate_course_files(&d, &files)?;
    validate_assets(&d, &files)?;
    validate_heightmaps(&d, &files)?;
    preview::from_files(&files)?;
    Ok((d, files))
}
pub fn pack_bytes(
    document: impl Into<MapDocument>,
    files: BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>> {
    pack_inner(document.into(), files, true)
}
/// Materialize already validated saved geometry for a project preview. Export
/// uses `pack_bytes` and its current authoring verification instead.
pub fn pack_stored_preview(document: MapDocument, files: BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>> {
    pack_inner(document, files, false)
}
fn pack_inner(mut d: MapDocument, mut files: BTreeMap<String, Vec<u8>>, bind_overlay: bool) -> Result<Vec<u8>> {
    mapkit_core::cancellation::progress("package_validation", 0, Some(5), "checks");
    d.normalize();
    if bind_overlay {
        for road in &d.roads {mapkit_core::road_design::verify(road)?;}
        mapkit_core::assembled_track::surface::verify(&d)?;
    }
    d.validate()?;
    mapkit_core::cancellation::progress("package_validation", 1, Some(5), "checks");
    // Sharing changes only courses/preview in an already admitted immutable
    // package. Recompiling its stored geometry would change the user's source.
    if bind_overlay && d.assembled_track.is_some() {
        mapkit_core::assembled_track::composite::executable(&d)?;
        mapkit_core::assembled_track::verify_document(&d)?;
    }
    if bind_overlay {
        assembled_track::bind_overlay_course(&mut d,&files)?;
        // Bind newly authored drafts only at export, with the complete payload.
        if d.courses.iter().any(|c|!c.definition.route.main.is_empty() && c.definition.world_content_hash=="0".repeat(64)) {
            let hash=content_hash(&d,&files)?;
            for c in &mut d.courses {
                if !c.definition.route.main.is_empty() && c.definition.world_content_hash=="0".repeat(64) {
                    let mut def=c.definition.clone();
                    def.world_content_hash=hash.clone();
                    *c=mapkit_core::course::Course::from_definition(def,&d.bounds)?;
                }
            }
        }
    }
    files.insert("document.json".into(), canonical(&d)?);
    let preview = preview::from_files(&files)?;
    let mut paths = references(&d)?;
    if preview.is_some() { paths.insert(preview::PATH.into()); }
    if files.keys().cloned().collect::<BTreeSet<_>>() != paths {
        return Err(error("E_REFERENCE", "unexpected or missing file"));
    }
    let payload_size =
        export_limits::payload_size(files.iter().map(|(p, b)| (p.as_str(), b.len() as u64)))?;
    validate_course_files(&d, &files)?;
    mapkit_core::cancellation::progress("package_validation", 2, Some(5), "checks");
    validate_assets(&d, &files)?;
    mapkit_core::cancellation::progress("package_validation", 3, Some(5), "checks");
    validate_heightmaps(&d, &files)?;
    track_environment::validate(&d,&files)?;
    mapkit_core::cancellation::progress("package_validation", 4, Some(5), "checks");
    let manifest = package_manifest(&d, &files, preview)?;
    let manifest_bytes = canonical(&manifest)?;
    export_limits::including_manifest(payload_size, manifest_bytes.len() as u64)?;
    mapkit_core::cancellation::progress("package_validation", 5, Some(5), "checks");
    let total_bytes = manifest_bytes.len() as u64 + files.values().map(|v| v.len() as u64).sum::<u64>();
    let mut completed_bytes = 0;
    mapkit_core::cancellation::progress("packing", 0, Some(total_bytes), "bytes");
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = FileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(9))
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    writer
        .start_file("manifest.json", options)
        .map_err(zip_error)?;
    writer.write_all(&manifest_bytes).map_err(io)?;
    completed_bytes += manifest_bytes.len() as u64;
    for (path, bytes) in files {
        writer.start_file(path, options).map_err(zip_error)?;
        for chunk in bytes.chunks(64 * 1024) {
            mapkit_core::cancellation::checkpoint()?;
            writer.write_all(chunk).map_err(io)?;
            completed_bytes += chunk.len() as u64;
            mapkit_core::cancellation::progress("packing", completed_bytes, Some(total_bytes), "bytes");
        }
    }
    let bytes = writer.finish().map_err(zip_error)?.into_inner();
    if bytes.len() as u64 > MAX_PACKAGE_BYTES {
        return Err(error("E_LIMIT", "compressed package exceeds profile"));
    }
    Ok(bytes)
}
fn package_manifest(d: &MapDocument, files: &BTreeMap<String, Vec<u8>>, preview: Option<preview::Preview>) -> Result<PackageManifest> {
    Ok(PackageManifest {
        format: "memap".into(),
        format_version: PACKAGE_VERSION,
        recipe_version: d.recipe_version,
        generated_version: GENERATED_VERSION,
        map_id: d.map_id.clone(),
        revision: d.revision,
        bounds: d.bounds.clone(),
        cell_size_cm: d.cell_size_cm,
        seed: d.seed,
        theme: d.theme.clone(),
        document: "document.json".into(),
        files: files
            .iter()
            .map(|(p, b)| FileRecord {
                path: p.clone(),
                size: b.len() as u64,
                sha256: sha256(b),
            })
            .collect(),
        assets: d.assets.clone(),
        attributions: d.attributions.clone(),
        provenance: d.provenance.clone(),
        world_content_hash: content_hash(d, files)?,
        preview,
    })
}
impl Package {
    /// The user's own project, read by `read_project`, admitted in memory with
    /// the checks of `pack_stored_preview` + `read_bytes` but no ZIP round trip.
    /// Call inside an Authoring scope. No .memap exists, so `package_sha256` is
    /// empty and `package_bytes` is 0; document, files, manifest and
    /// `world_content_hash` equal the ZIP route's.
    pub fn from_project(mut d: MapDocument, mut files: BTreeMap<String, Vec<u8>>) -> Result<Package> {
        d.normalize();
        files.insert("document.json".into(), canonical(&d)?);
        let preview = preview::from_files(&files)?;
        let mut paths = references(&d)?;
        if preview.is_some() { paths.insert(preview::PATH.into()); }
        if files.keys().cloned().collect::<BTreeSet<_>>() != paths {
            return Err(error("E_REFERENCE", "unexpected or missing file"));
        }
        let payload_size =
            export_limits::payload_size(files.iter().map(|(p, b)| (p.as_str(), b.len() as u64)))?;
        // read_project already validated courses, assets, heightmaps and preview.
        track_environment::validate(&d, &files)?;
        let manifest = package_manifest(&d, &files, preview)?;
        let manifest_bytes = canonical(&manifest)?.len() as u64;
        export_limits::including_manifest(payload_size, manifest_bytes)?;
        let cost = read_cost::files_cost(manifest_bytes, &files)?;
        let asset_paths: BTreeSet<_> = d.assets.iter().flat_map(|a| a.paths().map(String::as_str)).collect();
        let user_asset_bytes = files
            .iter()
            .filter(|(p, _)| asset_paths.contains(p.as_str()))
            .map(|(_, b)| b.len() as u64)
            .sum();
        let expanded_bytes = manifest_bytes + payload_size;
        let inspection = Inspection {
            free_roam: d.free_roam,
            package_sha256: String::new(),
            world_content_hash: manifest.world_content_hash.clone(),
            package_bytes: 0,
            expanded_bytes,
            base_data_bytes: expanded_bytes - user_asset_bytes,
            user_asset_bytes,
            cell_count: d.cells().len(),
            retained_memory_bytes: cost.retained_memory_bytes,
            validation_peak_bytes: cost.validation_peak_bytes,
        };
        Ok(Package { manifest, document: PreparedMap::new(d)?, files, inspection })
    }
}
pub fn read(path: &Path) -> Result<Package> {
    read_bytes(&bounded_read(path, MAX_PACKAGE_BYTES)?)
}
/// File-backed equivalent of the budgeted byte reader; bounds input before allocation.
pub fn read_with_budget(path: &Path, memory_limit: u64) -> Result<Package> {
    read_bytes_with_budget(
        &bounded_read(path, MAX_PACKAGE_BYTES.min(memory_limit))?,
        memory_limit,
    )
}
pub fn read_bytes(bytes: &[u8]) -> Result<Package> {
    read_bytes_with_budget(bytes, u64::MAX)
}
/// Reject conservative validation working-set estimates before retaining inflated
/// payloads or parsing their typed structures. Inspection uses fixed-buffer scans.
/// This policy limit supplements, and never relaxes, the format's hard limits.
pub fn read_bytes_with_budget(bytes: &[u8], memory_limit: u64) -> Result<Package> {
    // Bound central-directory setup too, before ZipArchive allocates its index.
    if bytes.len() as u64 * 4 + 8 * 1024 * 1024 > memory_limit {
        return Err(error(
            "E_MEMORY_BUDGET",
            "package index exceeds memory allowance",
        ));
    }
    let cost = inspect_read_cost(bytes)?;
    if cost.validation_peak_bytes > memory_limit {
        return Err(error(
            "E_MEMORY_BUDGET",
            "package validation exceeds memory allowance",
        ));
    }
    if bytes.len() as u64 > MAX_PACKAGE_BYTES {
        return Err(error("E_LIMIT", "compressed package exceeds profile"));
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
    if archive.is_empty() || archive.len() > MAX_FILES + 1 {
        return Err(error("E_LIMIT", "invalid ZIP file count"));
    }
    let mut files = BTreeMap::new();
    let mut folded = BTreeSet::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(zip_error)?;
        let name = entry.name().to_string();
        if i == 0 && (name != "manifest.json" || entry.header_start() != 0) {
            return Err(error(
                "E_MANIFEST",
                "manifest.json must be first ZIP entry without prefix",
            ));
        }
        if !safe_path(&name)
            || !folded.insert(name.to_ascii_lowercase())
            || entry.is_dir()
            || entry
                .unix_mode()
                .is_some_and(|m| m & 0o170000 != 0 && m & 0o170000 != 0o100000)
        {
            return Err(error(
                "E_PATH",
                "unsafe, duplicate, case-colliding or non-regular ZIP path",
            ));
        }
        let limit = if i == 0 {
            MAX_MANIFEST_BYTES
        } else if name == "document.json" {
            MAX_DOCUMENT_BYTES
        } else if name == preview::PATH {
            preview::MAX_BYTES
        } else {
            MAX_ENTRY_BYTES
        };
        total = total
            .checked_add(entry.size())
            .ok_or_else(|| error("E_LIMIT", "expanded size overflow"))?;
        if entry.size() > limit || total > MAX_EXPANDED_BYTES {
            return Err(error("E_LIMIT", "expanded package exceeds profile"));
        }
        if !matches!(
            entry.compression(),
            zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
        ) {
            return Err(error("E_ZIP", "unsupported compression"));
        }
        let expected = entry.size();
        let data = container::inflate(bytes, &entry)?;
        if data.len() as u64 != expected || data.len() as u64 > limit {
            return Err(error("E_LIMIT", "ZIP decompressed size mismatch"));
        }
        files.insert(name, data);
    }
    let manifest: PackageManifest = json(&files.remove("manifest.json").unwrap())?;
    if manifest.format_version != PACKAGE_VERSION {
        return Err(error(
            "E_VERSION",
            format!(
                "map requires MapKit reader contract {}, this build supports {}",
                manifest.format_version, PACKAGE_VERSION
            ),
        ));
    }
    if manifest.format != "memap"
        || manifest.recipe_version != RECIPE_VERSION
        || manifest.generated_version != GENERATED_VERSION
    {
        return Err(error("E_VERSION", "unsupported package contract"));
    }
    if manifest.document != "document.json" {
        return Err(error("E_MANIFEST", "unsupported document path"));
    }
    let document: MapDocument = json(
        files
            .get("document.json")
            .ok_or_else(|| error("E_REFERENCE", "missing document"))?,
    )?;
    // Keep original ordering for manifest equality while preparing the immutable
    // generation source once. The temporary typed clone fits the read allowance.
    let prepared = PreparedMap::new(document.clone())?;
    let mut records = BTreeSet::new();
    for f in &manifest.files {
        if !records.insert(f.path.clone()) {
            return Err(error("E_REFERENCE", "duplicate manifest file"));
        }
        let data = files
            .get(&f.path)
            .ok_or_else(|| error("E_REFERENCE", "missing manifest file"))?;
        if data.len() as u64 != f.size || sha256(data) != f.sha256 {
            return Err(error(
                "E_HASH",
                format!("file hash or size mismatch: {}", f.path),
            ));
        }
    }
    let preview = preview::from_files(&files)?;
    if manifest.preview != preview { return Err(error("E_PREVIEW", "preview metadata and payload disagree")); }
    let mut paths = references(&document)?;
    if preview.is_some() { paths.insert(preview::PATH.into()); }
    if records != paths || records != files.keys().cloned().collect() {
        return Err(error("E_REFERENCE", "unlisted or missing payload"));
    }
    if manifest.recipe_version != document.recipe_version
        || manifest.map_id != document.map_id
        || manifest.revision != document.revision
        || manifest.bounds != document.bounds
        || manifest.cell_size_cm != document.cell_size_cm
        || manifest.seed != document.seed
        || manifest.theme != document.theme
        || manifest.assets != document.assets
        || manifest.attributions != document.attributions
        || manifest.provenance != document.provenance
    {
        return Err(error("E_MANIFEST", "manifest and document disagree"));
    }
    if manifest.world_content_hash != content_hash(&document, &files)? {
        return Err(error("E_HASH", "world content hash mismatch"));
    }
    validate_course_files(&document, &files)?;
    validate_assets(&document, &files)?;
    validate_heightmaps(&document, &files)?;
    let asset_paths: BTreeSet<_> = document.assets.iter().flat_map(|a| a.paths().map(String::as_str)).collect();
    let user_asset_bytes = files
        .iter()
        .filter(|(p, _)| asset_paths.contains(p.as_str()))
        .map(|(_, b)| b.len() as u64)
        .sum();
    let inspection = Inspection {
        free_roam: document.free_roam,
        package_sha256: sha256(bytes),
        world_content_hash: manifest.world_content_hash.clone(),
        package_bytes: bytes.len() as u64,
        expanded_bytes: total,
        base_data_bytes: total - user_asset_bytes,
        user_asset_bytes,
        cell_count: document.cells().len(),
        retained_memory_bytes: cost.retained_memory_bytes,
        validation_peak_bytes: cost.validation_peak_bytes,
    };
    Ok(Package {
        manifest,
        document: prepared,
        files,
        inspection,
    })
}
impl Package {
    /// Display estimate for an asset in this already validated immutable snapshot.
    pub fn asset_presentation_cost(&self, id: &str) -> Result<u64> {
        let a = self
            .document
            .asset(id)
            .ok_or_else(|| error("E_REFERENCE", "unknown asset"))?;
        Ok(assets::presentation_cost(&a.path, &self.files[&a.path]))
    }

    /// Scene-node allowance when instances share the cell's imported resources.
    pub fn asset_instance_cost(&self, id: &str) -> Result<u64> {
        let a = self
            .document
            .asset(id)
            .ok_or_else(|| error("E_REFERENCE", "unknown asset"))?;
        Ok(assets::instance_cost(&a.path, &self.files[&a.path]))
    }

    /// Resolve course gates from this immutable package, including its decoded DEM.
    pub fn seed_road_course(&self, request: &road_course::SeedRequest) -> Result<road_course::SeededRace> {
        road_course::seed_prepared(&self.document, request, &mut |cell| {
            self.generation_heightgrid(cell)?.map(std::sync::Arc::new)
                .ok_or_else(|| error("E_HEIGHTMAP", "Missing road course height tile"))
        })
    }

    fn generation_heightgrid(&self, cell: Cell) -> Result<Option<HeightGrid>> {
        self.document
            .heightmap(cell)
            .map(|h| decode_heightmap(h, self.document.cell_size_cm, &self.files[&h.path]))
            .transpose()
    }
    pub fn generate(&self, cell: Cell, max_triangles: usize) -> Result<GeneratedChunk> {
        mapkit_core::cancellation::checkpoint()?;
        let grid = self.generation_heightgrid(cell)?;
        mapkit_core::cancellation::checkpoint()?;
        self.document.generate(cell, grid.as_ref(), max_triangles)
    }
    /// Uses the identical package terrain decoder and generator as ordinary chunks.
    pub fn generate_with_occupancy(
        &self,
        cell: Cell,
        max_triangles: usize,
        max_solids: usize,
    ) -> Result<GeneratedOccupancy> {
        if max_solids > MAX_OCCUPIED_SOLIDS {
            return Err(error("E_BUDGET", "occupancy limit exceeds 200000 solids"));
        }
        mapkit_core::cancellation::checkpoint()?;
        let grid = self.generation_heightgrid(cell)?;
        mapkit_core::cancellation::checkpoint()?;
        self.document
            .generate_with_occupancy(cell, grid.as_ref(), max_triangles, Some(max_solids))
    }
}

pub fn unpack(package: &Package, destination: &Path) -> Result<()> {
    unpack_files(&package.files, destination)
}
fn unpack_files(files: &BTreeMap<String, Vec<u8>>, destination: &Path) -> Result<()> {
    // Reserve destination with create_dir, never walk or overwrite an existing path.
    fs::create_dir(destination).map_err(io)?;
    let result = (|| {
        for (path, bytes) in files {
            let out = destination.join(path);
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(io)?;
            }
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(out)
                .map_err(io)?;
            file.write_all(bytes).map_err(io)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}
