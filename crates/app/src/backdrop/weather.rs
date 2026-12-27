//! What moves over a background: rain, snow, leaves, petals and small lights.
//!
//! How each of them moves is 3.3's (`src/features/backgrounds/engine.ts` and `effects.ts`), number for
//! number. All of them are drawn at once by a shader that does nothing else, since each is a layer
//! as large as its place.

use std::f32::consts::TAU;
use std::ops::Range;

use rune::Frame;
use rune::wgpu::*;
use wackchatter_engine::Effect;
use wackchatter_story::random::Random;

use super::{FADE, SAMPLES};
use crate::app::App;

/// How far beyond its place something goes before it comes back in on the other side.
const OVER: f32 = 48.0;
/// After a pause it goes on as if this much of a second had passed, and doesn't jump.
const PAUSE: f32 = 0.1;
/// Everything there can be at once: over the chat, and in the settings a small one of each.
const MOST: usize = 1024;
/// How many numbers there are for each speck, as the shader has them.
const NUMBERS: usize = 14;

/// The least time between two pictures of it, in seconds. Only rain is so fast that it has to be
/// drawn as often as the screen is.
pub const fn waits(effect: Effect) -> f32 {
    match effect {
        Effect::Rain => 0.0,
        Effect::Snow | Effect::Leaves | Effect::Petals => 0.033,
        Effect::Dust | Effect::Embers | Effect::Fireflies => 0.042,
    }
}

/// How one of them moves and looks.
struct Kind {
    count: usize,
    size: [f32; 2],
    /// From the hindmost to the closest, as it is stored.
    colors: &'static [u32],
    moves: Moves,
}

enum Moves {
    /// In streaks. The closer one is, the faster, the wider and the brighter it is.
    Falls { speed: [f32; 2], alpha: [f32; 2] },
    /// Slowly, from side to side. `flat` is how high it is for its width, and one that isn't round
    /// turns.
    Sinks { speed: [f32; 2], sways: f32, sways_at: f32, flat: f32, alpha: f32 },
    /// Here and there, and it glows.
    Floats { drift: f32, rises: f32, pulses_at: f32, alpha: [f32; 2] },
}

/// How far rain goes to the side for every point down, how much more or less that is in a gust, and
/// how fast those come.
const SLANT: [f32; 3] = [0.2, 0.07, 0.45];
/// How long a streak is, in seconds of its way.
const STREAK: f32 = 0.105;

const fn kind(effect: Effect) -> Kind {
    match effect {
        Effect::Rain => Kind {
            count: 150,
            size: [0.75, 2.4],
            colors: &[0xa9bdd6, 0xc9d9ec, 0xeef4fb],
            moves: Moves::Falls { speed: [480.0, 1250.0], alpha: [0.08, 0.4] },
        },
        Effect::Snow => Kind {
            count: 80,
            size: [1.5, 3.5],
            colors: &[0xe6ecf5, 0xd4dcea],
            moves: Moves::Sinks { speed: [25.0, 55.0], sways: 28.0, sways_at: 0.9, flat: 1.0, alpha: 0.7 },
        },
        Effect::Leaves => Kind {
            count: 22,
            size: [8.0, 14.0],
            colors: &[0xb0642c, 0xc07a35, 0x8f9a3a, 0xa3552e],
            moves: Moves::Sinks { speed: [40.0, 90.0], sways: 55.0, sways_at: 1.1, flat: 0.45, alpha: 0.85 },
        },
        Effect::Petals => Kind {
            count: 36,
            size: [4.0, 8.0],
            colors: &[0xf2b8c6, 0xf7ccd6, 0xeaa0b4],
            moves: Moves::Sinks { speed: [30.0, 70.0], sways: 40.0, sways_at: 1.4, flat: 0.35, alpha: 0.85 },
        },
        Effect::Dust => Kind {
            count: 40,
            size: [1.0, 2.5],
            colors: &[0xe8dcc8],
            moves: Moves::Floats { drift: 6.0, rises: 2.0, pulses_at: 0.5, alpha: [0.05, 0.3] },
        },
        Effect::Embers => Kind {
            count: 30,
            size: [1.5, 3.0],
            colors: &[0xff9a3c, 0xff6b35, 0xffc46b],
            moves: Moves::Floats { drift: 10.0, rises: 22.0, pulses_at: 1.6, alpha: [0.2, 0.7] },
        },
        Effect::Fireflies => Kind {
            count: 18,
            size: [2.0, 3.0],
            colors: &[0xd7f5a0, 0xb8e986],
            moves: Moves::Floats { drift: 14.0, rises: 0.0, pulses_at: 1.2, alpha: [0.05, 0.65] },
        },
    }
}

/// One drop, leaf or light. What isn't used by its kind stays 0.
#[derive(Clone, Default)]
struct Speck {
    at: [f32; 2],
    /// Where one that floats is going.
    going: [f32; 2],
    speed: f32,
    size: f32,
    alpha: f32,
    phase: f32,
    phase_speed: f32,
    turned: f32,
    turns_at: f32,
    color: u32,
}

/// Everything that moves in one place.
struct Field {
    place: u32,
    effect: Effect,
    size: [f32; 2],
    round: f32,
    specks: Vec<Speck>,
    /// How long it has been going, and how much of that nothing has moved for yet.
    time: f32,
    since: f32,
    /// How much of it is seen, on its way to all or nothing.
    seen: f32,
    leaves: bool,
}

fn between(random: &mut Random, [from, to]: [f32; 2]) -> f32 {
    from + (to - from) * random.unit() as f32
}

fn wrapped(at: f32, room: f32) -> f32 {
    (at + OVER).rem_euclid(room + 2.0 * OVER) - OVER
}

impl Speck {
    /// Decides anew what it is like, and nothing about where it is.
    fn tune(&mut self, kind: &Kind, random: &mut Random) {
        let count = kind.colors.len();
        let any = |random: &mut Random| kind.colors[random.index(count).unwrap_or(0)];
        match kind.moves {
            Moves::Falls { speed, alpha } => {
                // Most of it is far away.
                let close = (random.unit() as f32).powi(2);
                let of = |[far, near]: [f32; 2]| far + (near - far) * close;
                (self.speed, self.size, self.alpha) = (of(speed), of(kind.size), of(alpha));
                self.color = kind.colors[((close * count as f32) as usize).min(count - 1)];
            }
            Moves::Sinks { speed, sways_at, flat, alpha, .. } => {
                (self.speed, self.size) = (between(random, speed), between(random, kind.size));
                self.phase_speed = sways_at * between(random, [0.7, 1.3]);
                self.turns_at = if flat < 1.0 { between(random, [-2.2, 2.2]) } else { 0.0 };
                (self.color, self.alpha) = (any(random), alpha);
            }
            Moves::Floats { drift, pulses_at, .. } => {
                self.size = between(random, kind.size);
                self.phase_speed = pulses_at * between(random, [0.6, 1.4]);
                self.color = any(random);
                let (to, far) = (between(random, [0.0, TAU]), drift * random.unit() as f32);
                self.going = [to.cos() * far, to.sin() * far];
            }
        }
    }
}

fn slant(time: f32) -> f32 {
    SLANT[0] + SLANT[1] * (time * SLANT[2]).sin()
}

impl Field {
    fn new(place: u32, effect: Effect, size: [f32; 2], round: f32, random: &mut Random) -> Self {
        let kind = kind(effect);
        let speck = |_| {
            let mut speck = Speck {
                at: [between(random, [-OVER, size[0] + OVER]), between(random, [0.0, size[1]])],
                phase: between(random, [0.0, TAU]),
                turned: between(random, [0.0, TAU]),
                ..Speck::default()
            };
            speck.tune(&kind, random);
            speck
        };
        let specks = (0..kind.count).map(speck).collect();
        // A small one in the settings is there at once.
        let seen = if place < SAMPLES { 0.0 } else { 1.0 };
        Self { place, effect, size, round, specks, time: 0.0, since: 0.0, seen, leaves: false }
    }

    /// Has more of it be seen, or less.
    fn fade(&mut self, seconds: f32) -> bool {
        let before = self.seen;
        let step = if self.leaves { -seconds } else { seconds } / FADE;
        self.seen = (self.seen + step).clamp(0.0, 1.0);
        self.seen != before
    }

    /// Lets some time pass, and says whether anything moved.
    fn go_on(&mut self, seconds: f32, random: &mut Random) -> bool {
        self.since = (self.since + seconds).min(PAUSE);
        // A screen's own rhythm is never quite this one, and a picture that comes a moment early is
        // better than none.
        if self.since + 0.004 < waits(self.effect) || self.since == 0.0 {
            return false;
        }
        let seconds = std::mem::take(&mut self.since);
        self.time += seconds;
        let (kind, [wide, tall]) = (kind(self.effect), self.size);
        let slant = slant(self.time);
        for speck in &mut self.specks {
            speck.phase += speck.phase_speed * seconds;
            let [x, y] = &mut speck.at;
            let gone = match kind.moves {
                Moves::Falls { .. } => {
                    *x += speck.speed * slant * seconds;
                    *y += speck.speed * seconds;
                    let long = speck.speed * STREAK;
                    (*y - long > tall + OVER).then_some((long, 0.15))
                }
                Moves::Sinks { sways, .. } => {
                    *x += speck.phase.cos() * sways * speck.phase_speed * seconds;
                    *y += speck.speed * seconds;
                    speck.turned += speck.turns_at * seconds;
                    (*y - speck.size > tall + OVER).then_some((speck.size * 2.0, 0.1))
                }
                Moves::Floats { drift, rises, .. } => {
                    for going in &mut speck.going {
                        *going += between(random, [-1.0, 1.0]) * drift * seconds * 2.0;
                    }
                    let far = speck.going[0].hypot(speck.going[1]);
                    if far > drift {
                        speck.going = speck.going.map(|going| going * drift / far);
                    }
                    *x += speck.going[0] * seconds;
                    *y = wrapped(*y + (speck.going[1] - rises) * seconds, tall);
                    None
                }
            };
            if let Some((above, more)) = gone {
                speck.tune(&kind, random);
                speck.at = [between(random, [-OVER, wide + OVER]), -above - random.unit() as f32 * tall * more];
            } else {
                *x = wrapped(*x, wide);
            }
        }
        true
    }

    /// What the shader draws of it.
    fn draw(&self, numbers: &mut Vec<f32>) {
        let kind = kind(self.effect);
        let [wide, tall] = self.size;
        let mut speck = |middle: [f32; 2], reach: [f32; 2], along: f32, what: f32, color: u32, alpha: f32| {
            let part = |shift: u32| (color >> shift & 0xff) as f32 / 255.0;
            numbers.extend([middle[0], middle[1], reach[0], reach[1], along.cos(), along.sin()]);
            numbers.extend([wide, tall, self.round, what, part(16), part(8), part(0), alpha * self.seen]);
        };
        const ROUND: f32 = 0.0;
        const GLOW: f32 = 1.0;
        const LONG: f32 = 2.0;
        for one in &self.specks {
            let [x, y] = one.at;
            match kind.moves {
                Moves::Falls { .. } => {
                    // It trails behind, the way it came.
                    let (half, along) = (one.speed * STREAK / 2.0, -slant(self.time).atan());
                    let middle = [x + along.sin() * half, y - along.cos() * half];
                    speck(middle, [one.size / 2.0, half], along, LONG, one.color, one.alpha);
                }
                Moves::Sinks { flat, .. } => {
                    speck(one.at, [one.size, one.size * flat], one.turned, ROUND, one.color, one.alpha);
                }
                Moves::Floats { alpha: [least, most], .. } => {
                    let alpha = least + (most - least) * (0.5 + 0.5 * one.phase.sin());
                    if alpha > 0.02 {
                        speck(one.at, [one.size * 4.0; 2], 0.0, GLOW, one.color, alpha * 0.5);
                        speck(one.at, [one.size; 2], 0.0, ROUND, one.color, alpha);
                    }
                }
            }
        }
    }
}

/// Everything that moves in the window.
#[derive(Default)]
pub struct Weather {
    fields: Vec<Field>,
    random: Random,
    numbers: Vec<f32>,
    /// Which of them are in which place.
    parts: Vec<(u32, Range<u32>)>,
    gpu: Option<Gpu>,
}

struct Gpu {
    format: TextureFormat,
    pipeline: RenderPipeline,
    numbers: Buffer,
}

/// What an effect says of itself to be drawn: which one it is, how round its place is, and whether it is on its way
/// out.
pub fn told(effect: Effect, round: f32, leaves: bool) -> [f32; 4] {
    let which = Effect::ALL.iter().position(|one| *one == effect).unwrap_or(0);
    [which as f32, round, f32::from(u8::from(leaves)), 0.0]
}

impl Weather {
    /// Lets time pass in every place there is, and says whether any looks different now.
    pub fn go_on(&mut self, frame: &mut Frame<'_, App>, is_place: impl Fn(u32) -> bool) -> bool {
        let seconds = frame.dt as f32;
        let mut changed = false;
        let mut there = Vec::new();
        for slot in frame.effect_slots().filter(|slot| is_place(slot.mark)) {
            let [_, _, wide, tall] = slot.rect.map(|side| side / slot.scale.max(0.1));
            let Some(effect) = Effect::ALL.get(slot.data[0] as usize).copied() else { continue };
            let (size, round) = ([wide.max(1.0), tall.max(1.0)], slot.data[1]);
            there.push(slot.mark);
            let at = self.fields.iter().position(|field| field.place == slot.mark);
            match at.map(|at| &mut self.fields[at]) {
                Some(field) if field.effect == effect => {
                    // Another size is no gust of wind: whatever is in it stays where it is.
                    changed |= field.size != size;
                    (field.size, field.round, field.leaves) = (size, round, slot.data[2] > 0.0);
                    changed |= field.fade(seconds);
                    changed |= field.go_on(seconds, &mut self.random);
                }
                other => {
                    let new = Field::new(slot.mark, effect, size, round, &mut self.random);
                    match other {
                        Some(field) => *field = new,
                        None => self.fields.push(new),
                    }
                    changed = true;
                }
            }
        }
        let count = self.fields.len();
        self.fields.retain(|field| there.contains(&field.place));
        changed |= self.fields.len() != count;
        if self.gpu.as_ref().is_none_or(|gpu| gpu.format != frame.format) && !self.fields.is_empty() {
            self.gpu = Some(Gpu::new(frame.device, frame.format));
            changed = true;
        }
        if changed && let Some(gpu) = &self.gpu {
            self.numbers.clear();
            self.parts.clear();
            for field in &self.fields {
                let from = self.numbers.len() / NUMBERS;
                field.draw(&mut self.numbers);
                self.parts.push((field.place, from as u32..(self.numbers.len() / NUMBERS).min(MOST) as u32));
            }
            self.numbers.truncate(MOST * NUMBERS);
            let bytes: Vec<u8> = self.numbers.iter().flat_map(|number| number.to_le_bytes()).collect();
            if !bytes.is_empty() {
                frame.write_buffer(&gpu.numbers, 0, &bytes);
            }
        }
        changed
    }

    /// Draws what is in this place. The picture is as large as the place is already.
    pub fn draw(&self, place: u32, format: TextureFormat, pass: &mut RenderPass<'_>) {
        // While something fades as a whole, it is drawn elsewhere first, in another way. For as long
        // as that takes nobody misses this.
        let Some(gpu) = self.gpu.as_ref().filter(|gpu| gpu.format == format) else { return };
        let Some((_, part)) = self.parts.iter().find(|(of, part)| *of == place && !part.is_empty()) else { return };
        pass.set_pipeline(&gpu.pipeline);
        pass.set_vertex_buffer(0, gpu.numbers.slice(..));
        pass.draw(0..4, part.clone());
    }

    /// Whether any of it has to be drawn as often as the screen is.
    pub fn is_fast(&self) -> bool {
        self.fields.iter().any(|field| waits(field.effect) == 0.0)
    }

    pub fn release_gpu(&mut self) {
        self.gpu = None;
    }
}

impl Gpu {
    fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("weather"),
            source: ShaderSource::Wgsl(include_str!("weather.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("weather"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("weather"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("specks"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: (NUMBERS * size_of::<f32>()) as u64,
                    step_mode: VertexStepMode::Instance,
                    attributes: &vertex_attr_array![
                        0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4, 4 => Float32x4
                    ],
                })],
            },
            primitive: PrimitiveState { topology: PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("speck"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let numbers = device.create_buffer(&BufferDescriptor {
            label: Some("weather"),
            size: (MOST * NUMBERS * size_of::<f32>()) as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { format, pipeline, numbers }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_moves_stays_around_its_place() {
        let mut random = Random::seeded(4);
        for effect in Effect::ALL {
            let mut field = Field::new(3, effect, [300.0, 200.0], 0.0, &mut random);
            let count = field.specks.len();
            for _ in 0..3_000 {
                field.go_on(0.05, &mut random);
            }
            assert_eq!(field.specks.len(), count);
            for speck in &field.specks {
                let [x, y] = speck.at;
                assert!((-OVER..=300.0 + OVER).contains(&x), "{effect:?} {x}");
                assert!((-200.0..=200.0 + OVER + 1250.0 * STREAK + 70.0).contains(&y), "{effect:?} {y}");
                assert!(kind(effect).size[0] <= speck.size && speck.size <= kind(effect).size[1]);
            }
        }
    }

    #[test]
    fn it_comes_and_goes_by_and_by() {
        let mut field = Field::new(3, Effect::Snow, [300.0, 200.0], 0.0, &mut Random::seeded(4));
        assert_eq!(field.seen, 0.0);
        assert!(field.fade(FADE / 2.0) && field.seen == 0.5);
        field.leaves = true;
        assert!(field.fade(FADE) && field.seen == 0.0 && !field.fade(FADE));
        assert_eq!(Field::new(SAMPLES, Effect::Snow, [9.0, 9.0], 0.0, &mut Random::seeded(4)).seen, 1.0);
    }

    #[test]
    fn slow_things_are_drawn_less_often() {
        let mut random = Random::seeded(4);
        let mut moved = |effect: Effect| {
            let mut field = Field::new(3, effect, [300.0, 200.0], 0.0, &mut random);
            (0..60).filter(|_| field.go_on(1.0 / 60.0, &mut random)).count()
        };
        assert_eq!((moved(Effect::Rain), moved(Effect::Snow), moved(Effect::Embers)), (60, 30, 20));
    }

    #[test]
    fn all_of_them_at_once_have_room() {
        let mut random = Random::seeded(4);
        let mut numbers = Vec::new();
        for effect in Effect::ALL.into_iter().chain([Effect::Rain]) {
            Field::new(3, effect, [300.0, 200.0], 0.0, &mut random).draw(&mut numbers);
        }
        assert!(numbers.len().is_multiple_of(NUMBERS) && numbers.len() / NUMBERS <= MOST);
    }
}
