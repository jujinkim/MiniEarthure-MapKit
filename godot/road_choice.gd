extends RefCounted
## Horizontal road-center distances in source centimetres. Only shared graph
## nodes are junctions. A preview never inserts a gate or changes road access.
const MAX_ROADS := 128
const MAX_POINTS := 2048
const MAX_LOCAL_ROADS := 32768
const MAX_STEPS := 1024
const MAX_DEPTH := 10
const MAX_DISTANCE_CM := 30000.0

static func _point(p: Array) -> Vector2:
	return Vector2(p[0], p[2])

static func _other(road: Dictionary, node: String) -> String:
	if road.from == node: return road.to
	if road.to == node: return road.from
	return ""

## Direction may be specified by an upstream junction or inferred from
## the first two roads. Never infer it from screen position or road order.
static func trace(index: Dictionary, ids: Array, start_node := "") -> Dictionary:
	if ids.is_empty() or ids.size() > MAX_ROADS: return {}
	var node := start_node
	if node.is_empty():
		if ids.size() < 2: return {}
		var first: Dictionary = index.get(ids[0], {})
		var second: Dictionary = index.get(ids[1], {})
		if first.is_empty() or second.is_empty(): return {}
		var a := not _other(second, first.from).is_empty()
		var b := not _other(second, first.to).is_empty()
		if a == b: return {}
		node = first.to if a else first.from
	var origin := node
	var points := PackedVector2Array()
	var distances := PackedFloat32Array()
	var offsets := PackedInt32Array()
	var width := 2147483647
	var length := 0.0
	for id: String in ids:
		var road: Dictionary = index.get(id, {})
		if road.is_empty() or road.points.size() < 2 or points.size() + road.points.size() > MAX_POINTS + 1: return {}
		var next := _other(road, node)
		if next.is_empty() or next == node or road.widths_cm.is_empty(): return {}
		for w in road.widths_cm: width = mini(width, int(w))
		if width <= 0: return {}
		offsets.append(maxi(0, points.size() - 1))
		for j in road.points.size():
			var p := _point(road.points[j if road.from == node else -1-j])
			if not points.is_empty():
				var step := points[-1].distance_to(p)
				if j == 0 and step > 0.5: return {}
				if step == 0: continue
				length += step
			points.append(p)
			distances.append(length)
		if points.size() <= offsets[-1] + 1: return {}
		node = next
	offsets.append(points.size() - 1)
	return {"start":origin, "end":node, "points":points, "distances":distances,
		"offsets":offsets, "length_cm":length, "width_cm":width, "ids":ids.duplicate()}

static func _near_node(road: Dictionary, gate: Dictionary) -> String:
	var p := _point(gate.position_cm)
	var a := _point(road.points.front()).distance_squared_to(p)
	var b := _point(road.points.back()).distance_squared_to(p)
	return road.from if a < b else road.to

## Editor-only, explicit, bounded search between two flanking road gates.
## Compare the widest and shortest distinct first choices; disclose truncation.
static func compare(roads: Array, before: Dictionary, after: Dictionary) -> Dictionary:
	var none := {"routes":[], "limited":roads.size() > MAX_LOCAL_ROADS}
	if none.limited or before.get("surface_id","") == after.get("surface_id",""): return none
	var index := {}
	var adjacent := {}
	for road: Dictionary in roads:
		index[road.id] = road
		for node: String in [road.from, road.to]:
			if not adjacent.has(node): adjacent[node] = []
			adjacent[node].append(road.id)
	if not index.has(before.get("surface_id")) or not index.has(after.get("surface_id")): return none
	var start := _near_node(index[before.surface_id], before)
	var finish := _near_node(index[after.surface_id], after)
	if finish == start: return none
	var queue := [{"nodes":[start], "ids":[], "cm":0.0}]
	var cursor := 0
	var candidates := []
	var lengths := {}
	var steps := 0
	while cursor < queue.size() and steps < MAX_STEPS:
		var path: Dictionary = queue[cursor]
		cursor += 1
		var node: String = path.nodes.back()
		for id: String in adjacent[node]:
			if steps >= MAX_STEPS: break
			steps += 1
			if id == before.surface_id or id == after.surface_id: continue
			var next := _other(index[id], node)
			if next in path.nodes: continue
			if not lengths.has(id):
				lengths[id] = trace(index, [id], node).get("length_cm", INF)
			var distance := float(path.cm) + float(lengths[id])
			if distance > MAX_DISTANCE_CM: continue
			var ids: Array = path.ids + [id]
			if next == finish:
				var route := trace(index, ids, start)
				if not route.is_empty(): candidates.append(route)
			elif ids.size() < MAX_DEPTH:
				queue.append({"nodes":path.nodes + [next], "ids":ids, "cm":distance})
	none.limited = steps >= MAX_STEPS
	if candidates.size() < 2: return none
	candidates.sort_custom(func(a: Dictionary, b: Dictionary):
		return a.length_cm < b.length_cm if a.width_cm == b.width_cm else a.width_cm > b.width_cm)
	var wide: Dictionary = candidates[0]
	var short := {}
	for route: Dictionary in candidates:
		if route.ids.front() == wide.ids.front(): continue
		if short.is_empty() or route.length_cm < short.length_cm: short = route
	if not short.is_empty(): none.routes = [wide, short]
	return none
