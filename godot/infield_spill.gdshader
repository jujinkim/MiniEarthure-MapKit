shader_type spatial;
render_mode unshaded, cull_disabled, blend_add, depth_draw_never, shadows_disabled;
varying vec2 local_pos;
void vertex() {
	local_pos=VERTEX.xz;
}
void fragment() {
	vec2 p=abs(local_pos);
	vec2 core=max(p-vec2(.67,.18),vec2(0.0));
	float falloff=1.0-smoothstep(.2,1.36,length(core));
	vec3 light=mix(vec3(.88,.56,.28),vec3(.14,.84,1.0),smoothstep(.0,.64,p.x));
	ALBEDO=light;
	ALPHA=.105*falloff*falloff;
}
