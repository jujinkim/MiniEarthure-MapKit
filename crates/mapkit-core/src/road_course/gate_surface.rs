//! Resolve only newly proposed gates, on the same generated triangles that
//! spawn and vehicle support use. A geometric crossing is never a graph join.
use super::*;
use crate::{profile::RUNTIME_TRIANGLES, GeneratedChunk, SpawnRequest};

type Candidate = (f64, Checkpoint, bool);

fn generated(d: &PreparedMap, cell: Cell, grids: &mut GridSource<'_>) -> Result<GeneratedChunk> {
    cancellation::checkpoint()?;
    let cost = d.estimate(cell, RUNTIME_TRIANGLES)?;
    // One chunk at a time, under the course workspace allowance.
    let peak = cost.generation_scratch_bytes
        + cost.triangles * (192 + cost.max_object_id_bytes)
        + cost.height_samples * 8
        + cost.water_bytes
        + cost.gimmick_bytes;
    if peak > 256 * 1024 * 1024 {
        return Err(error(
            "E_BUDGET",
            "Road course surface work exceeds the course allowance",
        ));
    }
    let grid = d.heightmap(cell).map(|_| grids(cell)).transpose()?;
    cancellation::checkpoint()?;
    d.generate(cell, grid.as_deref(), RUNTIME_TRIANGLES)
}

/// A shortcut can split a selected road into two named halves. At the exact
/// junction a fan or the owning cell's seam may belong to another arm of
/// that *same node*. No vertical search, nearest road, or terrain substitution.
fn road_ids<'a>(d: &'a PreparedMap, splits: &'a [Shortcut], gate: &'a Checkpoint) -> Vec<&'a str> {
    let mut ids = vec![gate.surface_id.as_str()];
    for cut in splits {
        for (i, host) in cut.replaces.iter().enumerate() {
            if host.id == gate.surface_id {
                ids.push(&cut.roads[2 * i + 1].id);
            }
        }
    }
    let mut junctions = BTreeSet::new();
    for id in &ids {
        if let Ok(i) = d.roads.binary_search_by(|r| r.id.as_str().cmp(id)) {
            let r = &d.roads[i];
            if r.points.first() == Some(&gate.position_cm) {
                junctions.insert(&r.from);
            }
            if r.points.last() == Some(&gate.position_cm) {
                junctions.insert(&r.to);
            }
        }
    }
    if !junctions.is_empty() {
        for road in &d.roads {
            if junctions.contains(&road.from) || junctions.contains(&road.to) {
                ids.push(&road.id);
            }
        }
    }
    ids
}

pub(super) fn resolve(
    original: &PreparedMap,
    out: &mut Suggestion,
    gates: &mut [Candidate],
    grids: &mut GridSource<'_>,
) -> Result<bool> {
    let composed;
    let d = if out.shortcuts.is_empty() && out.attachments.is_empty() {
        original
    } else {
        composed = PreparedMap::new(apply_extras(
            original,
            &Extras {
                shortcuts: out.shortcuts.clone(),
                road_designs: out.road_designs.clone(),
                attachments: out.attachments.clone(),
            },
        )?)?;
        &composed
    };
    let mut cells: BTreeMap<Cell, Vec<usize>> = BTreeMap::new();
    for (index, (_, gate, _)) in gates.iter().enumerate() {
        let [x, _, z] = gate.position_cm;
        let Some(cell) = d.cell_at([x, z]).filter(|_| crate::in_play_area(d, [x, z])) else {
            out.issue(
                "E_ROAD_COURSE_BOUNDS",
                "Checkpoint outside the play area",
                true,
                Some(&gate.surface_id),
                Some(gate.position_cm),
            );
            return Ok(false);
        };
        cells.entry(cell).or_default().push(index);
    }
    let mut neighbours: BTreeMap<Cell, Vec<usize>> = BTreeMap::new();
    for (cell, indices) in cells {
        let chunk = generated(d, cell, grids)?;
        for index in indices {
            cancellation::checkpoint()?;
            let gate = &mut gates[index].1;
            let [x, _, z] = gate.position_cm;
            let hit = road_ids(d, &out.shortcuts, gate)
                .into_iter()
                .find_map(|id| {
                    chunk
                        .surface_probe(&SpawnRequest {
                            position_cm: [x, z],
                            surface_id: id.into(),
                        })
                        .ok()
                });
            let Some(hit) = hit else {
                out.issue(
                    "E_ROAD_COURSE_SURFACE",
                    "No drivable surface on the selected road",
                    true,
                    Some(&gate.surface_id),
                    Some(gate.position_cm),
                );
                return Ok(false);
            };
            gate.position_cm = hit.position_cm;
            gate.surface_id = hit.surface_id;
            let y = gate.position_cm[1];
            let above = [x, y + 1, z];
            for owner in crate::barrier::adjacent_owners(d, cell, [x, z]) {
                neighbours.entry(owner).or_default().push(index);
            }
            if d.buildings.iter().flat_map(|b| b.solids()).any(|b| {
                y >= b.base_cm && y <= b.base_cm + i64::from(b.height_cm) && b.contains([x, z])
            }) || chunk.asset_convexes.iter().any(|c| c.shape.contains(above))
            {
                out.issue(
                    "E_ROAD_COURSE_SURFACE",
                    "Selected road is obstructed at the checkpoint",
                    true,
                    Some(&gate.surface_id),
                    Some(gate.position_cm),
                );
                return Ok(false);
            }
        }
    }
    // Release each gate chunk before loading any adjacent owner. Most courses
    // have no neighbours and never pay for this seam check.
    for (cell, indices) in neighbours {
        let chunk = generated(d, cell, grids)?;
        for index in indices {
            let gate = &gates[index].1;
            if crate::barrier::blocks_surface(d, &chunk, gate.position_cm) {
                out.issue(
                    "E_ROAD_COURSE_SURFACE",
                    "Selected road is obstructed at the checkpoint",
                    true,
                    Some(&gate.surface_id),
                    Some(gate.position_cm),
                );
                return Ok(false);
            }
        }
    }
    Ok(true)
}
