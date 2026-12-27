//! Public course authoring contract. Completion and vehicle physics belong to consumers.
use crate::{canonical, error, sha256, Bounds, Result, Vertex};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const COURSE_VERSION: u32 = 1;
pub const COURSE_BYTES: usize = 15_000;
pub const VALIDATION_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_COURSES: usize = 64;

pub fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn label(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Circuit,
    Sprint,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlacementMode {
    Free,
    RoadSnap,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointShape {
    Sphere,
    Hemisphere,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartMode {
    Ground,
    Air,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub position_cm: Vertex,
    pub radius_cm: u32,
    pub shape: CheckpointShape,
    /// Authoring hints only; neither field restricts checkpoint passage.
    pub placement_mode: PlacementMode,
    pub surface_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RouteLeg {
    pub road: String,
    pub reverse: bool,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CourseRoute {
    pub main: Vec<RouteLeg>,
    /// Complete alternative paths share start, finish and all gates.
    pub branches: Vec<Vec<RouteLeg>>,
    pub jumps: Vec<String>,
    pub rails: Vec<String>,
}
impl CourseRoute {
    fn empty(&self) -> bool { self == &Self::default() }
    fn valid(&self) -> bool {
        let paths = std::iter::once(&self.main).chain(&self.branches);
        self.branches.len() <= 8 && paths.clone().map(Vec::len).sum::<usize>() <= 512
            && paths.flatten().all(|l| label(&l.road,256))
            && self.jumps.len()+self.rails.len()<=256
            && self.jumps.iter().chain(&self.rails).all(|id|label(id,128))
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CourseBody {
    #[serde(default,skip_serializing_if="CourseRoute::empty")]
    pub route: CourseRoute,
    pub map_id: String,
    pub display_name: String,
    pub world_content_hash: String,
    pub mode: Mode,
    pub start_mode: StartMode,
    /// Horizontal direction in map x/z coordinates. Nonzero, normalized by the consumer.
    pub start_direction: [i64; 2],
    pub checkpoints: Vec<Checkpoint>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ValidationReference {
    pub sha256: String,
    pub bytes: u32,
    pub world_content_hash: String,
    pub geometry_hash: String,
    pub path: String,
}
impl ValidationReference {
    pub fn validate(&self) -> Result<()> {
        if !valid_hash(&self.sha256)
            || !valid_hash(&self.world_content_hash)
            || !valid_hash(&self.geometry_hash)
            || self.bytes == 0
            || self.bytes as usize > VALIDATION_BYTES
            || self.path != format!("course-validation/{}.mevalidation", self.sha256)
        {
            return Err(error(
                "E_COURSE_VALIDATION",
                "invalid bounded validation reference",
            ));
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Course {
    pub format: String,
    pub format_version: u32,
    pub course_id: String,
    pub definition: CourseBody,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<ValidationReference>,
}
impl Checkpoint {
    pub fn from_track_sample(sample:&crate::assembled_track::Sample, surface_id:String)->Self {
        Self {position_cm:sample.position_cm,radius_cm:(sample.lateral_cm+30).max(100),
            shape:CheckpointShape::Sphere,placement_mode:PlacementMode::RoadSnap,surface_id}
    }
    /// Intersection of closed spheres/upward hemispheres. At a fixed height the
    /// horizontal radii are concave; their maximum occurs at the weighted centre.
    pub fn overlaps(&self, other: &Self) -> bool {
        let a = self.position_cm.map(|v| v as f64);
        let b = other.position_cm.map(|v| v as f64);
        let ra = self.radius_cm as f64;
        let rb = other.radius_cm as f64;
        let low = (a[1] - if self.shape == CheckpointShape::Sphere {ra} else {0.0})
            .max(b[1] - if other.shape == CheckpointShape::Sphere {rb} else {0.0});
        let high = (a[1]+ra).min(b[1]+rb);
        if low > high { return false; }
        let y = ((a[1]*rb+b[1]*ra)/(ra+rb).max(1.0)).clamp(low,high);
        let reach = (ra*ra-(y-a[1]).powi(2)).max(0.0).sqrt()
            +(rb*rb-(y-b[1]).powi(2)).max(0.0).sqrt();
        (a[0]-b[0]).hypot(a[2]-b[2]) <= reach
    }
}
/// Stable first-wins view shared by saved courses and generated route metadata.
/// Source arrays and their hashes remain untouched.
pub fn effective_checkpoint_indices(checkpoints: &[Checkpoint]) -> Vec<usize> {
    let mut kept: Vec<usize> = Vec::new();
    for (i, cp) in checkpoints.iter().enumerate() {
        if !kept.iter().any(|&j| cp.overlaps(&checkpoints[j])) { kept.push(i); }
    }
    kept
}
impl CourseBody {
    pub fn effective_indices(&self) -> Vec<usize> {
        effective_checkpoint_indices(&self.checkpoints)
    }
    pub fn validate(&self, bounds: &Bounds) -> Result<()> {
        if !self.route.valid() || !label(&self.map_id, 128)
            || !label(&self.display_name, 256)
            || !valid_hash(&self.world_content_hash)
            || self.checkpoints.len() > 64
            || self.start_direction == [0, 0]
            || self
                .start_direction
                .iter()
                .any(|v| v.unsigned_abs() > 1_000_000_000)
        {
            return Err(error(
                "E_COURSE",
                "invalid course identity, direction or checkpoint count",
            ));
        }
        for cp in &self.checkpoints {
            if !bounds.contains([cp.position_cm[0], cp.position_cm[2]])
                || cp
                    .position_cm
                    .iter()
                    .any(|v| v.unsigned_abs() > 1_000_000_000)
                || !(100..=100_000).contains(&cp.radius_cm)
                || cp.surface_id.len() > 256
                || cp.surface_id.chars().any(char::is_control)
            {
                return Err(error(
                    "E_CHECKPOINT",
                    "checkpoint exceeds position, radius or hint limits",
                ));
            }
        }
        Ok(())
    }
    pub fn geometry_hash(&self) -> Result<String> {
        // Names and driving content are separate identities. No reference points back into this hash.
        Ok(sha256(&canonical(
            &serde_json::json!({"map_id":self.map_id, "route":self.route, "mode":self.mode,
            "start_mode":self.start_mode, "start_direction":self.start_direction,
            "checkpoints":self.checkpoints.iter().map(|c| serde_json::json!({
                "position_cm":c.position_cm,"radius_cm":c.radius_cm,"shape":c.shape})).collect::<Vec<_>>()}),
        )?))
    }
}
impl Course {
    /// Derived current driving view, shared by courses, AI, recovery and evidence.
    /// Removing ambiguous gates changes driving identity and invalidates old evidence.
    pub fn effective(&self) -> Self {
        let indices = self.definition.effective_indices();
        if indices.len() == self.definition.checkpoints.len() { return self.clone(); }
        let mut view = self.clone();
        view.definition.checkpoints = indices.into_iter().map(|i| self.definition.checkpoints[i].clone()).collect();
        view.course_id = sha256(&canonical(&view.definition).expect("typed course serialization"));
        view.validation = None;
        view
    }
    pub fn from_definition(definition: CourseBody, bounds: &Bounds) -> Result<Self> {
        definition.validate(bounds)?;
        let course_id = sha256(&canonical(&definition)?);
        let value = Self {
            format: "miniearthure-course".into(),
            format_version: COURSE_VERSION,
            course_id,
            definition,
            validation: None,
        };
        value.validate_document(bounds)?;
        Ok(value.effective())
    }
    pub fn seal(bytes: &[u8], world: &str, bounds: &Bounds) -> Result<Self> {
        let definition = decode(bytes)?;
        let course = Self::from_definition(definition, bounds)?;
        course.validate(world, bounds)?;
        Ok(course)
    }
    pub fn read(bytes: &[u8], world: &str, bounds: &Bounds) -> Result<Self> {
        let course: Self = decode(bytes)?;
        course.validate(world, bounds)?;
        Ok(course)
    }
    pub fn validate_document(&self, bounds: &Bounds) -> Result<()> {
        if self.format != "miniearthure-course" || self.format_version != COURSE_VERSION {
            return Err(error("E_COURSE_VERSION", "current course v1 required"));
        }
        self.definition.validate(bounds)?;
        if self.course_id != sha256(&canonical(&self.definition)?) {
            return Err(error("E_COURSE_HASH", "course identity mismatch"));
        }
        if let Some(reference) = &self.validation {
            reference.validate()?;
        }
        if canonical(self)?.len() > COURSE_BYTES {
            return Err(error("E_RACE_SIZE", "course exceeds byte limit"));
        }
        Ok(())
    }
    pub fn validate(&self, world: &str, bounds: &Bounds) -> Result<()> {
        self.validate_document(bounds)?;
        if self.definition.world_content_hash != world {
            return Err(error(
                "E_COURSE_WORLD",
                "course requires validation on this driving content",
            ));
        }
        Ok(())
    }
}
// Godot JSON emits integral floating tokens; reject fractions before typed decoding.
pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.len() > COURSE_BYTES {
        return Err(error("E_RACE_SIZE", "course exceeds byte limit"));
    }
    let mut v: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| error("E_COURSE_JSON", e.to_string()))?;
    fn integers(v: &mut serde_json::Value) -> Result<()> {
        match v {
            serde_json::Value::Number(n) if n.is_f64() => {
                let f = n.as_f64().unwrap();
                if f.fract() != 0.0 || f.abs() > 9_007_199_254_740_991.0 {
                    return Err(error("E_COURSE_JSON", "exact integer required"));
                }
                *n = (f as i64).into();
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
            _ => (),
        }
        Ok(())
    }
    integers(&mut v)?;
    serde_json::from_value(v).map_err(|e| error("E_COURSE_JSON", e.to_string()))
}

/// Conservative chassis/wheel envelope in map centimetres. Authority supplies it;
/// endpoints interpolate continuously within one physical motion segment.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Capsule {
    pub a: Vertex,
    pub b: Vertex,
    pub radius_cm: u32,
}
impl Capsule {
    pub fn point(position: Vertex) -> Self { Self {a:position,b:position,radius_cm:0} }
    pub fn valid_at(&self, position: Vertex) -> bool {
        self.radius_cm<=100_000 && [self.a,self.b].iter().all(|p|
            p.iter().all(|v| v.unsigned_abs()<=1_000_000_000) &&
            (0..3).all(|i| (p[i]-position[i]).unsigned_abs()<=100_000))
    }
    pub fn separation(&self, cp: &Checkpoint) -> f64 {
        separation(self.a.map(|v|v as f64),self.b.map(|v|v as f64),self.radius_cm as f64,cp)
    }
}
fn separation(a: [f64;3], b: [f64;3], radius: f64, cp: &Checkpoint) -> f64 {
    let a: [f64;3]=std::array::from_fn(|i|a[i]-cp.position_cm[i] as f64);
    let b: [f64;3]=std::array::from_fn(|i|b[i]-cp.position_cm[i] as f64);
    let d: [f64;3]=std::array::from_fn(|i|b[i]-a[i]);
    let at=|t:f64|-> [f64;3] {std::array::from_fn(|i|a[i]+d[i]*t)};
    let sphere=cp.shape==CheckpointShape::Sphere || a[1].min(b[1])>=0.0;
    let norm=d.iter().map(|v|v*v).sum::<f64>();
    let closest=if norm==0.0 {0.0} else {(-a.iter().zip(d).map(|(a,d)|a*d).sum::<f64>()/norm).clamp(0.0,1.0)};
    let distance=|p:[f64;3]| {
        if sphere || p[1]>=0.0 {(p.iter().map(|v|v*v).sum::<f64>().sqrt()-cp.radius_cm as f64).max(0.0)}
        else {(p[0].hypot(p[2])-cp.radius_cm as f64).max(0.0).hypot(p[1])}
    };
    if sphere { return distance(at(closest))-radius; }
    // Distance to a convex hemisphere along a segment is convex.
    let (mut lo,mut hi)=(0.0,1.0);
    for _ in 0..32 {
        let l=(lo*2.0+hi)/3.0; let r=(lo+hi*2.0)/3.0;
        if distance(at(l))<distance(at(r)) {hi=r;} else {lo=l;}
    }
    distance(at((lo+hi)*0.5)).min(distance(a)).min(distance(b))-radius
}
/// Earliest swept entry, with a Lipschitz distance bound; no discrete tunnelling.
/// A stationary envelope and an envelope already inside an armed gate cannot pass.
pub fn capsule_entry(from: Capsule, to: Capsule, cp: &Checkpoint) -> Option<f64> {
    if from==to || from.separation(cp)<=0.001 {return None;}
    let length=|a:Vertex,b:Vertex| (0..3).map(|i|(a[i]-b[i]) as f64).map(|v|v*v).sum::<f64>().sqrt();
    let axis_a:[f64;3]=std::array::from_fn(|i|(from.b[i]-from.a[i]) as f64);
    let axis_b:[f64;3]=std::array::from_fn(|i|(to.b[i]-to.a[i]) as f64);
    let la=length(from.a,from.b);let lb=length(to.a,to.b);
    let angle=if la*lb>0.0 {(axis_a.iter().zip(axis_b).map(|(a,b)|a*b).sum::<f64>()/(la*lb)).clamp(-1.0,1.0).acos()} else {0.0};
    // Interpolation error of a rotating endpoint is <= L*angle²*t*(1-t)/2.
    // The full axis length conservatively bounds either endpoint's pivot radius.
    let rotation=la.max(lb)*angle*angle*0.5;
    let speed=length(from.a,to.a).max(length(from.b,to.b))+(from.radius_cm as f64-to.radius_cm as f64).abs()+rotation;
    if speed<=0.001 {return None;}
    let distance=|t:f64| separation(std::array::from_fn(|i|from.a[i] as f64+(to.a[i]-from.a[i]) as f64*t),
        std::array::from_fn(|i|from.b[i] as f64+(to.b[i]-from.b[i]) as f64*t),
        from.radius_cm as f64+(to.radius_cm as f64-from.radius_cm as f64)*t+rotation*t*(1.0-t),cp);
    fn search(f:&impl Fn(f64)->f64, speed:f64, lo:f64, hi:f64, depth:u8, budget:&mut usize)->Option<f64> {
        if *budget==0 {return None;} *budget-=1;
        let mid=(lo+hi)*0.5;
        let gap=f(mid);
        if gap-speed*(hi-lo)*0.5>0.001 {return None;}
        if depth==24 {return (gap<=0.002).then_some(mid);}
        search(f,speed,lo,mid,depth+1,budget).or_else(||search(f,speed,mid,hi,depth+1,budget))
    }
    search(&distance,speed,0.0,1.0,0,&mut 2048)
}

/// Resolve selected roads from the map. Only explicit graph joints connect levels.
/// Width and elevation belong to the map, never to a network course message.
pub fn road_corridor(d:&crate::MapDocument, body:&CourseBody, mut ground: impl FnMut(crate::Point)->Result<i64>) -> Result<serde_json::Value> {
    use std::collections::{BTreeMap,BTreeSet};
    use crate::Point;
    let invalid=||error("E_COURSE_ROUTE","Select a continuous, directed RC course with shared gates");
    if body.route.main.is_empty() || !body.route.valid() || body.start_mode!=StartMode::Ground
        || body.effective_indices().len()<2 {return Err(invalid());}
    let roads:BTreeMap<_,_>=d.roads.iter().map(|r|(r.id.as_str(),r)).collect();
    let mut paths=vec![];
    let mut count=0;
    for route in std::iter::once(&body.route.main).chain(&body.route.branches) {
        let mut segments=vec![];
        let mut previous=None;
        let mut first=None;
        let mut used=BTreeSet::new();
        if route.first()!=body.route.main.first() || body.mode==Mode::Sprint && route.last()!=body.route.main.last() {return Err(invalid());}
        for leg in route {
            crate::cancellation::checkpoint()?;
            let r=roads.get(leg.road.as_str()).ok_or_else(invalid)?;
            let (from,to)=if leg.reverse {(&r.to,&r.from)} else {(&r.from,&r.to)};
            if !used.insert(&r.id) || previous.is_some_and(|p|p!=from) {return Err(invalid());}
            first.get_or_insert(from);
            previous=Some(to);
            for j in 0..r.widths_cm.len() {
                let i=if leg.reverse {r.widths_cm.len()-1-j} else {j};
                let (a,b)=if leg.reverse {(r.points[i+1],r.points[i])} else {(r.points[i],r.points[i+1])};
                if r.widths_cm[i]<60 || a==b {return Err(invalid());}
                let n=if r.kind==crate::RoadKind::Ground {
                    ((a[0]-b[0]).abs().max((a[2]-b[2]).abs())+99)/100
                } else {1};
                let mut prev=a;
                for k in 0..=n.max(1) {
                    let mut point:Vertex=std::array::from_fn(|j|a[j]+(b[j]-a[j])*k/n.max(1));
                    if r.kind==crate::RoadKind::Ground {
                        let xy:Point=[point[0],point[2]];
                        point[1]=ground(xy)?;
                    }
                    if k>0 {
                        count+=1;
                        if count>8192 {return Err(invalid());}
                        segments.push((prev,point,r.widths_cm[i],&r.id));
                    }
                    prev=point;
                }
            }
        }
        if segments.is_empty() || body.mode==Mode::Circuit && previous!=first {return Err(invalid());}
        // A gate must occur on this path in forward order, including when a
        // circuit starts part way along its first road.
        let mut cursor=0;
        let mut start=0;
        let mut last_t=-1.;
        for (index,cp) in body.checkpoints.iter().enumerate() {
            let mut found=false;
            while cursor<segments.len()+start+usize::from(start>0) {
                let (a,b,width,id)=segments[cursor%segments.len()];
                let v:[f64;3]=std::array::from_fn(|j|(b[j]-a[j]) as f64);
                let delta:[f64;3]=std::array::from_fn(|j|(cp.position_cm[j]-a[j]) as f64);
                let t=((0..3).map(|j|v[j]*delta[j]).sum::<f64>()/v.iter().map(|x|x*x).sum::<f64>()).clamp(0.,1.);
                let dist=(0..3).map(|j|(delta[j]-v[j]*t).powi(2)).sum::<f64>();
                if t>=last_t && dist <= (width as f64*0.5+12.).powi(2)
                    && (index!=0 || (*id==cp.surface_id && v[0]*body.start_direction[0] as f64+v[2]*body.start_direction[1] as f64>0.)) {
                    if index==0 && body.mode==Mode::Circuit { start=cursor; }
                    found=true;
                    last_t=t;
                    break;
                }
                cursor+=1;
                last_t=-1.;
            }
            if !found {return Err(invalid());}
        }
        paths.push(segments);
    }
    Ok(serde_json::json!({"paths":paths,"rails":body.route.rails,"jumps":body.route.jumps}))
}
