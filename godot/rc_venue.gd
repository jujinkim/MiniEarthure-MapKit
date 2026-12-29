extends RefCounted
## One seeded visual vocabulary for Client, network worlds and Editor previews.
const SHADER := preload("./rc_surface.gdshader")
const NAMES := ["INDOOR RC CUP", "OUTDOOR RC CIRCUIT", "TOY TRACK CHALLENGE"]

static func theme(seed: int) -> int:
	return posmod(seed, 3)

static func surface_key(object_id: String) -> String:
	if object_id.begins_with("assembled-road-"): return "rc:road:"+str(int(object_id.trim_prefix("assembled-road-"))%4)
	if object_id.begins_with("assembled-terrain-support-") or object_id.begins_with("assembled-support-"): return "rc:support"
	if object_id.begins_with("assembled-shell-"): return "rc:shell"
	if object_id.begins_with("assembled-wall-"): return "rc:wall"
	if object_id=="assembled-venue-floor": return "rc:floor"
	return ""

static func palette(seed: int) -> Dictionary:
	return [
		{"floor":Color("192c38"),"road":[Color("3d606a"),Color("3b5965"),Color("385d68"),Color("426270")],"accent":Color("6bf2d6"),"barrier":Color("197e80")},
		{"floor":Color("74885e"),"road":[Color("39454b"),Color("3d494d"),Color("414d50"),Color("39454a")],"accent":Color("ffd476"),"barrier":Color("bf5530")},
		{"floor":Color("a46f50"),"road":[Color("413f50"),Color("484454"),Color("4c495a"),Color("423e52")],"accent":Color("ffaf64"),"barrier":Color("dc543a")}
	][theme(seed)]

static func material(key: String, seed: int) -> ShaderMaterial:
	var colors := palette(seed)
	var result := ShaderMaterial.new()
	result.shader = SHADER
	result.set_meta("rc_detail_kind","concrete" if key in ["rc:wall","rc:support"] else "metal" if key=="rc:shell" else "asphalt")
	result.set_shader_parameter("theme", theme(seed))
	result.set_shader_parameter("wall", key == "rc:wall")
	result.set_shader_parameter("support", key == "rc:support")
	result.set_shader_parameter("shell", key == "rc:shell")
	result.set_shader_parameter("floor_surface", key == "rc:floor")
	result.set_shader_parameter("base_color", colors.floor if key == "rc:floor" else Color("898579") if key=="rc:support" else Color("495b62") if key=="rc:shell" else colors.road[int(key.get_slice(":",2)) % 4] if key.begins_with("rc:road:") else colors.barrier)
	result.set_shader_parameter("accent", colors.accent)
	return result
