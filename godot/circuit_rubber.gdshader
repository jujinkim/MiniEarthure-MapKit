shader_type spatial;
render_mode cull_disabled, unshaded, depth_draw_never, shadows_disabled;
float stroke(float d,float width,float aa) {
	return 1.0-smoothstep(width*.4,width+aa,abs(d));
}

void fragment() {
	float v=UV.y;
	float x=UV.x;
	float aa=clamp(fwidth(x),.001,.08);
	float w=clamp(fwidth(v),.001,.12);
	float near_fade=(1.0-smoothstep(16.0,40.0,length(VERTEX)))*(1.0-smoothstep(.035,.12,w));
	// Rubber builds up on two offset paths, fading out between corners.
	// The slight drift and broken contact avoid a fixed ideal-line cue.
	float drift=.24*sin(v*.41)+.12*sin(v*.83);
	float first=abs(x-drift+.13);
	float second=abs(x+.25*sin(v*.52)-.17);
	float pair=stroke(first-.128,.045,aa)*smoothstep(-.72,.88,sin(v*.65));
	pair+=stroke(second-.124,.033,aa)*smoothstep(.04,.96,cos(v*.93));
	float passage=stroke(first,.35,aa)*.048+stroke(second,.34,aa)*.046;
	float edge=smoothstep(.60,.98,abs(x))*.34;
	float seam=stroke(fract(v*.4)-.5,.0024,.35*w);
	float grit=fract(sin(dot(floor(UV*vec2(50.,42.)),vec2(49.21,13.72)))*437.33);
	float shade=(.142*pair+passage+edge+.12*seam)*(.74+grit*.49);
	shade*=1.0-smoothstep(.86,.925,abs(x));
	ALBEDO=vec3(.003,.006,.008);
	ALPHA=clamp(shade*near_fade,0.0,.54);
}
