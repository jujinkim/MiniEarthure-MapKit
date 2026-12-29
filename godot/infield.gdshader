shader_type spatial;
render_mode cull_disabled;
void fragment() {
	ALBEDO = COLOR.rgb;
	ROUGHNESS = .88;
	EMISSION = COLOR.rgb * (.62 * (1.0-COLOR.a));
}
