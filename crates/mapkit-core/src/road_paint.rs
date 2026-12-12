//! Bounded presentation paths from the shared road plan; no authored fields or
//! serialized generated-format additions. All distances are centimetres.
use crate::{
    road_plan::{corner_radius, fillet, hit, length, plan},
    *,
};

#[derive(Clone, Debug)]
pub struct RoadPaintSegment {
    pub a: Vertex,
    pub b: Vertex,
    pub width_cm: f64,
    pub station_cm: f64,
    pub period_cm: f64,
    pub total_cm: f64,
}
#[derive(Default, Debug)]
pub struct RoadPaint {
    pub paths: BTreeMap<String, Vec<RoadPaintSegment>>,
    pub edges: BTreeMap<String, Vec<[Vertex; 2]>>,
    /// Roads whose compacted local path or exterior still exceeds the 128-segment
    /// shader cap, with the larger count. Losing a complex exterior does not
    /// cost a usable centre line or its lane markings.
    pub overflow: BTreeMap<String, usize>,
}
impl RoadPaint {
    /// Shader path/exterior uniform array length (`urban_surface.gdshader`).
    pub const SEGMENTS: usize = 128;
    /// Centre-line paint of `r` joined with its degree-two neighbours, as
    /// presentation uploads it. A joined path over the cap falls back to the
    /// road's own path (always within the cap) and also returns the joined count.
    pub fn joined<'a>(&'a self, d: &MapDocument, r: &Road) -> (Vec<&'a RoadPaintSegment>, Option<usize>) {
        let mut connected = vec![r.id.as_str()];
        for node in [&r.from, &r.to] {
            let arms: Vec<_> = d.roads.iter().filter(|o| &o.from == node || &o.to == node).collect();
            if arms.len() == 2 {
                for o in arms {
                    if !connected.contains(&o.id.as_str()) { connected.push(&o.id); }
                }
            }
        }
        let path: Vec<_> = connected.iter().filter_map(|id| self.paths.get(*id)).flatten().collect();
        if path.len() <= Self::SEGMENTS { return (path, None); }
        (self.paths.get(&r.id).into_iter().flatten().collect(), Some(path.len()))
    }
}

impl MapDocument {
    pub fn road_paint(&self, bounds: &Bounds) -> Result<RoadPaint> {
        if self.roads.iter().any(|r| {
            r.points.len() < 2
                || r.widths_cm.len() + 1 != r.points.len()
                || r.surfaces.len() != r.widths_cm.len()
                || r.points.windows(2).any(|s| length(s[0], s[1]) == 0.0)
        }) {
            return Err(error(
                "E_GEOMETRY",
                "road paint requires valid segment arrays and nonzero lengths",
            ));
        }
        let mut result = RoadPaint::default();
        let mut nodes: BTreeMap<&str, Vec<(&Road, bool)>> = BTreeMap::new();
        for r in &self.roads {
            nodes.entry(&r.from).or_default().push((r, true));
            nodes.entry(&r.to).or_default().push((r, false));
        }
        let edges = if self.roads.iter().any(|r| r.markings.as_ref().is_some_and(|m| m.edge_lines)) {
            plan(self, bounds)?.1
        } else { Vec::new() };
        for edge in edges {
            if edge.road.markings.as_ref().is_some_and(|m| m.edge_lines)
                && hit(&[edge.a, edge.b], bounds, 20)
            {
                result
                    .edges
                    .entry(edge.road.id.clone())
                    .or_default()
                    .push([edge.a, edge.b]);
            }
        }
        let mut work=0;
        for edges in result.edges.values_mut() {
            let compact = compact_edges(edges, 1.0, &mut work)?;
            // Refit the original exterior, never the already simplified line.
            // The deviation stays within half of the six-centimetre stripe.
            *edges = if compact.len() > RoadPaint::SEGMENTS {
                compact_edges(edges, 3.0, &mut work)?
            } else {
                compact
            };
        }
        for r in self.roads.iter().filter(|r| r.markings.is_some()
            && r.points.windows(2).any(|s|hit(s,bounds,widest(r)/2+100))) {
            crate::cancellation::checkpoint()?;
            let mut points = r.points.clone();
            let mut widths = r.widths_cm.clone();
            let mut connected = [false; 2];
            for (end, node) in [&r.from, &r.to].into_iter().enumerate() {
                let arms = &nodes[node.as_str()];
                if arms.len() == 2 {
                    if let Some(&(other, from)) = arms.iter().find(|(other, _)| other.id != r.id) {
                        let p = if from {
                            other.points[1]
                        } else {
                            other.points[other.points.len() - 2]
                        };
                        let w = if from {
                            other.widths_cm[0]
                        } else {
                            *other.widths_cm.last().unwrap()
                        };
                        if end == 0 {
                            points.insert(0, p);
                            widths.insert(0, w);
                        } else {
                            points.push(p);
                            widths.push(w);
                        }
                        connected[end] = true;
                    }
                } else if arms.len() > 2 {
                    let radius = arms
                        .iter()
                        .map(|(a, from)| {
                            if *from {
                                a.widths_cm[0]
                            } else {
                                *a.widths_cm.last().unwrap()
                            }
                        })
                        .max()
                        .unwrap() as f64
                        / 2.0;
                    let i = if end == 0 { 0 } else { points.len() - 1 };
                    let j = if end == 0 { 1 } else { i - 1 };
                    let t = (radius + 200.0).min(length(points[i], points[j]) * 0.45)
                        / length(points[i], points[j]);
                    points[i] = std::array::from_fn(|k| {
                        points[i][k] + libm::round((points[j][k] - points[i][k]) as f64 * t) as i64
                    });
                }
            }
            let mut path = Vec::<(Vertex, f64)>::new();
            for i in 0..points.len() {
                if i == 0 || i + 1 == points.len() {
                    if (i == 0 && connected[0]) || (i + 1 == points.len() && connected[1]) {
                        continue;
                    }
                    path.push((points[i], widths[i.min(widths.len() - 1)] as f64));
                    continue;
                }
                if r.design.is_some() && !(i==1 && connected[0] || i+2==points.len() && connected[1]) {
                    path.push((points[i],widths[i-1].max(widths[i]) as f64));
                    continue;
                }
                let w = widths[i - 1].max(widths[i]);
                // Radius includes half the carriageway so parallel lane offsets
                // never turn inside out. Exterior/curb radii remain 15% of width.
                let arc = fillet(
                    points[i - 1],
                    points[i],
                    points[i + 1],
                    w as f64 / 2.0 + corner_radius(w),
                );
                let half = (arc.len() - 1) / 2;
                for (j, p) in arc.iter().enumerate() {
                    if connected[0] && i == 1 && j < half {
                        continue;
                    }
                    if connected[1] && i + 2 == points.len() && j > half {
                        continue;
                    }
                    let t = if arc.len() > 1 {
                        j as f64 / (arc.len() - 1) as f64
                    } else {
                        0.5
                    };
                    path.push((*p, widths[i - 1] as f64 * (1.0 - t) + widths[i] as f64 * t));
                }
            }
            let mut stations=vec![0.0];
            for s in path.windows(2) {stations.push(stations.last().unwrap()+length(s[0].0,s[1].0));}
            let total=*stations.last().unwrap();
            // Fit complete dash periods between graph nodes. Both halves of a
            // degree-two join have phase zero; cells never restart the pattern.
            let period = if total > 0.0 {
                total / libm::round(total / 240.0).max(1.0)
            } else {
                240.0
            };
            let indices=compact_path(&path,1.0,&mut work)?;
            for indices in indices.windows(2) {
                let s=[path[indices[0]],path[indices[1]]];
                let len = length(s[0].0, s[1].0);
                if len > 0.0 && hit(&[s[0].0, s[1].0], bounds, widest(r) / 2 + 100) {
                    result
                        .paths
                        .entry(r.id.clone())
                        .or_default()
                        .push(RoadPaintSegment {
                            a: s[0].0,
                            b: s[1].0,
                            width_cm: (s[0].1 + s[1].1) / 2.0,
                            station_cm: stations[indices[0]],
                            period_cm: period,
                            total_cm: total,
                        });
                }
            }
        }
        let counts = result.paths.iter().map(|(id, v)| (id, v.len()))
            .chain(result.edges.iter().map(|(id, v)| (id, v.len())));
        for (id, count) in counts {
            if count > RoadPaint::SEGMENTS {
                let known = result.overflow.entry(id.clone()).or_default();
                *known = (*known).max(count);
            }
        }
        for id in result.overflow.keys() {
            if result.paths.get(id).is_some_and(|v| v.len() > RoadPaint::SEGMENTS) {
                result.paths.remove(id);
            }
            result.edges.remove(id);
        }
        Ok(result)
    }
}

/// Merge nearly collinear display samples within the requested centimetres.
/// Collision keeps every authored sample. Work and shader caps
/// stay unchanged, and path stations are measured before compaction across all cells.
fn compact_path(path:&[(Vertex,f64)],tolerance:f64,work:&mut usize)->Result<Vec<usize>> {
    if path.len()<3{return Ok((0..path.len()).collect());}
    let mut keep=BTreeSet::from([0,path.len()-1]);let mut pending=vec![(0,path.len()-1)];
    while let Some((lo,hi))=pending.pop() {
        let a=path[lo].0.map(|v|v as f64);let b=path[hi].0.map(|v|v as f64);
        let delta=std::array::from_fn::<_,3,_>(|j|b[j]-a[j]);let length=delta.iter().map(|n|n*n).sum::<f64>();
        let mut maximum=tolerance*tolerance;let mut split=None;
        for i in lo+1..hi {
            crate::roads::tick(work,1)?;
            let p=path[i].0.map(|v|v as f64);
            let t=if length>0.0{((0..3).map(|j|(p[j]-a[j])*delta[j]).sum::<f64>()/length).clamp(0.0,1.0)}else{0.0};
            let error=(0..3).map(|j|(p[j]-a[j]-delta[j]*t).powi(2)).sum::<f64>()
                .max((path[i].1-path[lo].1-(path[hi].1-path[lo].1)*t).powi(2));
            if error>maximum{maximum=error;split=Some(i);}
        }
        if let Some(i)=split {keep.insert(i);pending.extend([(lo,i),(i,hi)]);}
    }
    Ok(keep.into_iter().collect())
}

fn compact_edges(edges:&[[Vertex;2]],tolerance:f64,work:&mut usize)->Result<Vec<[Vertex;2]>> {
    let mut adjacent=BTreeMap::<Vertex,Vec<usize>>::new();
    for (i,edge) in edges.iter().enumerate(){for p in edge {adjacent.entry(*p).or_default().push(i);}}
    let mut used=BTreeSet::new();let mut out=Vec::new();
    let starts:Vec<_>=adjacent.iter().filter(|(_,ids)|ids.len()!=2).flat_map(|(p,ids)|ids.iter().map(move |&i|(*p,i)))
        .chain(edges.iter().enumerate().map(|(i,e)|(e[0],i))).collect();
    for (start,mut i) in starts {
        if used.contains(&i){continue;}
        // Keep each exterior's plan direction: the shader offsets a border to
        // its right, into the road. A chain only continues through same-direction edges.
        let forward=edges[i][0]==start;
        let mut at=start;let mut path=vec![(at,0.0)];
        loop {
            crate::roads::tick(work,1)?;used.insert(i);
            at=edges[i][forward as usize];path.push((at,0.0));
            if adjacent[&at].len()!=2{break;}
            let Some(&next)=adjacent[&at].iter().find(|&&n|!used.contains(&n)&&edges[n][!forward as usize]==at) else{break;};i=next;
        }
        if !forward{path.reverse();}
        for pair in compact_path(&path,tolerance,work)?.windows(2){out.push([path[pair[0]].0,path[pair[1]].0]);}
    }
    Ok(out)
}
fn widest(r: &Road) -> i64 {
    r.widths_cm.iter().copied().max().unwrap_or(0) as i64
}
