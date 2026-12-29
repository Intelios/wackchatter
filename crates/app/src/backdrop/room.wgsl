// What is behind the chat: the picture, the character's lights on it, and the dim that keeps words
// readable. Colours are mixed as they are stored, as a browser mixes them.

struct Room {
    // The window in points.
    size: vec2<f32>,
    // Whether there is a picture. Lights are fainter over one.
    picture: f32,
    // The wash: how much of its way it has gone, and how much of it shows.
    reach: f32,
    // Behind the picture.
    ground: vec4<f32>,
    // Over everything, and by how much.
    scrim: vec4<f32>,
    lights: array<vec4<f32>, 3>,
    wash: array<vec4<f32>, 2>,
    // While one background becomes another: whether the one before has a picture, and how far it is.
    before: vec4<f32>,
}

@group(0) @binding(0) var<uniform> room: Room;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var smooth_edges: sampler;
@group(0) @binding(3) var picture_before: texture_2d<f32>;

struct Out {
    @builtin(position) pixel: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn everywhere(@builtin(vertex_index) n: u32) -> Out {
    let uv = vec2(f32(n & 1u) * 2.0, f32(n >> 1u) * 2.0);
    return Out(vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

// A pool of light, brightest in its middle.
fn lit(under: vec3<f32>, light: vec4<f32>, at: vec2<f32>, middle: vec2<f32>, reach: vec2<f32>) -> vec3<f32> {
    let near = max(1.0 - length((at - middle) / reach), 0.0);
    return mix(under, light.rgb, near * light.a);
}

// A dark gradient has few steps to it, and this keeps the eye from finding them: which pixels of a
// four by four block round up first.
fn grain(pixel: vec2<f32>) -> f32 {
    let at = vec2<u32>(pixel) & vec2(3u);
    let turned = at.x ^ at.y;
    let order = ((turned & 1u) << 3u) | ((at.y & 1u) << 2u) | ((turned & 2u)) | ((at.y & 2u) >> 1u);
    return (f32(order) + 0.5) / 16.0 - 0.5;
}

@fragment
fn backdrop(in: Out) -> @location(0) vec4<f32> {
    let at = in.uv * room.size;
    var ink = room.ground.rgb;
    let over = textureSampleLevel(picture, smooth_edges, in.uv, 0.0);
    let now = mix(ink, over.rgb + ink * (1.0 - over.a), room.picture);
    if room.before.y < 1.0 {
        let gone = textureSampleLevel(picture_before, smooth_edges, in.uv, 0.0);
        ink = mix(mix(ink, gone.rgb + ink * (1.0 - gone.a), room.before.x), now, room.before.y);
    } else {
        ink = now;
    }
    // The first is in front.
    ink = lit(ink, room.lights[2], at, vec2(room.size.x * 0.5, room.size.y), vec2(430.0, 270.0));
    ink = lit(ink, room.lights[1], at, vec2(room.size.x - 80.0, 390.0), vec2(320.0, 310.0));
    ink = lit(ink, room.lights[0], at, vec2(120.0, 60.0), vec2(360.0, 340.0));
    ink = mix(ink, room.scrim.rgb, room.scrim.a);
    return vec4(ink + grain(in.pixel.xy) / 255.0, 1.0);
}

// A new character's colour, opening out of the island.
@fragment
fn wash(in: Out) -> @location(0) vec4<f32> {
    let away = length(in.uv * room.size - vec2(room.size.x * 0.5, 38.0)) / room.reach;
    let inner = vec4(room.wash[0].rgb * room.wash[0].a, room.wash[0].a);
    let outer = vec4(room.wash[1].rgb * room.wash[1].a, room.wash[1].a);
    let ink = select(outer * max((1.0 - away) / 0.45, 0.0), mix(inner, outer, away / 0.55), away < 0.55);
    return ink + vec4(vec3(grain(in.pixel.xy) / 255.0 * ink.a), 0.0);
}
