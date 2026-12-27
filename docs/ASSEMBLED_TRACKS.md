# RC assembled tracks

Seed settings use v1, with the time and weather defaults resolved by MapKit.
The short, medium and long targets are 100, 160 and 240 metres. The generator
creates a two-metre runway and an editable route. The seed changes handedness
and the lateral displacement of the bends. Circuits return through two
banked hairpins. Sprints link alternating bends. Action adds a jump panel and
elevation changes. Gimmick adds two rail beams with separate capture paths.

Geometry is compiled and checked before publication. Each course includes
directed piece references, shared gates, interactions and the content hash.
The saved source, compiled ribbon, rail solid and interaction samples share
centimetre coordinates. The default side walls are 16 cm high and 6 cm thick.
Only supported RC presets can be selected for a race.

Use `mapkit generate-track SETTINGS.json NEW.memap` and `mapkit verify-track NEW.memap`.
The scoped `rc_track` package test covers both route types and byte reproducibility.
[Authoring](TRACK_AUTHORING.md) describes manual connections and editing.
