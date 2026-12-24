// Everything that falls or floats, each a small square with something drawn in it. Colours are mixed
// as they are stored, as a browser mixes them.

struct Speck {
    // Its middle, and half of how wide and high it is, in points.
    @location(0) middle: vec2<f32>,
    @location(1) reach: vec2<f32>,
    // Which way is along it.
    @location(2) along: vec2<f32>,
    // How large the place is, how round its corners are, and what this is.
    @location(3) place: vec4<f32>,
    @location(4) ink: vec4<f32>,
}

struct Out {
    @builtin(position) pixel: vec4<f32>,
    // From its middle, in points along and across it.
    @location(0) at: vec2<f32>,
    @location(1) @interpolate(flat) reach: vec2<f32>,
    @location(2) in_place: vec2<f32>,
    @location(3) @interpolate(flat) place: vec4<f32>,
    @location(4) @interpolate(flat) ink: vec4<f32>,
}

@vertex
fn specks(@builtin(vertex_index) n: u32, speck: Speck) -> Out {
    let corner = vec2(f32(n & 1u), f32(n >> 1u)) * 2.0 - 1.0;
    // A point more on every side, for its edge to fade in.
    let at = corner * (speck.reach + 1.0);
    let down = vec2(-speck.along.y, speck.along.x);
    let in_place = speck.middle + speck.along * at.x + down * at.y;
    let clip = in_place / speck.place.xy * 2.0 - 1.0;
    return Out(vec4(clip.x, -clip.y, 0.0, 1.0), at, speck.reach, in_place, speck.place, speck.ink);
}

// How much of it there is in a pixel this far beyond an edge.
fn within(beyond: f32, pixel: f32) -> f32 {
    return clamp(0.5 - beyond / pixel, 0.0, 1.0);
}

@fragment
fn speck(in: Out) -> @location(0) vec4<f32> {
    let pixel = fwidth(in.in_place.x) + fwidth(in.in_place.y);
    let dot = pixel * 0.5;
    // How much of it is here, and how far it has gone from nothing to its colour. What goes to nothing
    // goes through black on the way, as a canvas draws it.
    var some = 1.0;
    var gone = 1.0;
    if in.place.w < 0.5 {
        // Round.
        let away = length(in.at / in.reach);
        some = within((away - 1.0) * min(in.reach.x, in.reach.y), dot);
    } else if in.place.w < 1.5 {
        // A glow.
        gone = max(1.0 - length(in.at / in.reach), 0.0);
    } else {
        // A streak, thin and faint where it came from.
        let down = (in.at.y + in.reach.y) / (2.0 * in.reach.y);
        let half = in.reach.x * mix(0.1875, 0.875, clamp(down, 0.0, 1.0));
        let wide = min(half, in.at.x + dot * 0.5) - max(-half, in.at.x - dot * 0.5);
        some = clamp(wide / dot, 0.0, 1.0) * within(abs(in.at.y) - in.reach.y, dot);
        gone = clamp(down * 2.0, 0.0, 1.0);
    }
    // Nothing leaves the place by its corners.
    let round = in.place.z;
    let past = abs(in.in_place - in.place.xy * 0.5) - in.place.xy * 0.5 + round;
    some *= within(length(max(past, vec2(0.0))) + min(max(past.x, past.y), 0.0) - round, dot);
    let shows = in.ink.a * some * gone;
    return vec4(in.ink.rgb * gone * shows, shows);
}
