shader_type spatial;
render_mode cull_disabled;
uniform vec4 floor_tint : source_color;
uniform vec4 accent : source_color;
uniform vec4 trim : source_color;
varying vec2 ground;
void vertex() { ground=(MODEL_MATRIX*vec4(VERTEX,1.0)).xz; }

float band(float d, float radius, float aa) {
	return 1.0-smoothstep(radius-aa,radius+aa,abs(d));
}

void fragment() {
	float x=abs(UV.x);
	float z=UV.y;
	float w=clamp(fwidth(UV.x),.0001,.08);
	float h=clamp(fwidth(z),.001,.22);
	float detail=1.0-smoothstep(.05,.22,h);
	vec3 black=vec3(.008,.015,.02);
	vec3 white=vec3(.73,.72,.56);
	vec3 base=mix(black,floor_tint.rgb,.68);
	// Fan out into alternating painted bands. The leading edge stays dark at
	// the deck, so the navigable curb is the brightest contiguous contour.
	float slab=smoothstep(.29,.72,x);
	vec3 paint=mix(black,base,.30+.70*slab);
	float blocks=abs(fract(z*.2)-.5);
	float seam=band(blocks-.5,.0035,h*.20);
	paint*=.87+.13*step(.5,fract(z*.1));
	float scuff=sin(ground.x*6.7+sin(ground.y*1.2))*sin(ground.y*8.1+sin(ground.x*2.0));
	paint*=1.0+.055*scuff*detail;
	paint=mix(paint,black,.74*seam);
	float rail=band(x-.49,.032,w);
	paint=mix(paint,trim.rgb,.72*rail);
	float stripe=band(x-.55,.004,w)+band(x-.94,.005,w);
	paint=mix(paint,accent.rgb,clamp(stripe*.67,0.,1.));
	float cell=fract(z*.78+UV.x*.4);
	float slash=band(cell-.47,.18,min(.16,h*.78+w));
	float hazard=band(x-.69,.084,w)*(1.0-smoothstep(.29,.32,blocks));
	paint=mix(paint,trim.rgb,hazard*.28);
	paint=mix(paint,accent.rgb,slash*hazard*.30);
	// Recessed drainage grates with cross ties, white bay markers and studs.
	float grid=band(x-.865,.032,w);
	float tie=band(fract(z*5.0)-.5,.105,min(.2,h*5.0));
	paint=mix(paint,mix(black,base,tie*detail),grid);
	float pad=band(x-.69,.105,w)*band(blocks-.405,.045,h*.20);
	paint=mix(paint,black,pad*.93);
	float bars=band(x-.69,.075,w)*band(blocks-.405,.012,h*.20);
	paint=mix(paint,white,bars*.64);
	float light=band(x-.986,.012,w)*band(fract(z*.4)-.5,.16,h*.4);
	paint=mix(paint,accent.rgb,light);
	ALBEDO=paint;
	ROUGHNESS=.85-.27*grid;
	EMISSION=accent.rgb*(.13*light+.012*stripe);
}
