//! Draws the backdrop, with a shader of its own.
//!
//! On a Mac, Rune draws every shape with one shader that can do all of them, and a layer as large as
//! the window costs an M1 two to three milliseconds of it, in every frame. This one does a single
//! thing in a tenth of that, and its lights can move without anything being made again.

use std::sync::Arc;

use rune::wgpu::*;
use rune::{Color, Compositor, Easing, Frame};

use super::weather::Weather;
use super::{BACKDROP, FADE, Softened, WASH};
use crate::app::App;
use crate::theme::{Theme, Tint};

/// How long a new character's light takes to fill the room, and the wash to cross it, in seconds.
const GLIDE: f32 = 1.0;
const EASE: Easing = Easing::cubic(0.22, 1.0, 0.36, 1.0);
/// Lights are this bright over a picture.
const OVER_PICTURE: f32 = 0.7;
/// Numbers in the shader's `Room`.
const NUMBERS: usize = 36;

#[derive(Default)]
pub struct Room {
    lights: Lights,
    scenes: Scenes,
    /// Seconds into the wash, and the switch it is for.
    wash: Option<f32>,
    switches: Option<u32>,
    weather: Weather,
    gpu: Option<Gpu>,
}

/// Three lights on their way from one character's colours to the next one's.
#[derive(Default)]
struct Lights {
    from: Option<[Tint; 3]>,
    to: Option<[Tint; 3]>,
    /// Seconds since they set off.
    since: f32,
}

impl Lights {
    /// `still` is for somebody who asked their Mac for less motion: they are there at once.
    fn head_for(&mut self, to: [Tint; 3], seconds: f32, still: bool) {
        if self.to == Some(to) {
            self.since += seconds;
        } else {
            self.from = self.to.is_some().then(|| self.now());
            self.to = Some(to);
            self.since = 0.0;
        }
        if still || self.since >= GLIDE {
            self.from = None;
        }
    }

    fn now(&self) -> [Tint; 3] {
        let to = self.to.unwrap_or([Tint::NONE; 3]);
        match self.from {
            Some(from) => std::array::from_fn(|n| from[n].toward(to[n], EASE.eval(self.since / GLIDE))),
            None => to,
        }
    }
}

/// What is behind everything, but for the lights.
#[derive(Clone, Debug)]
struct Scene {
    picture: Option<Arc<Softened>>,
    /// Whether it is one of the pages that never have a picture.
    is_plain: bool,
    /// How much is taken off its brightness, and what is under it.
    dim: f32,
    ground: Color,
}

impl Scene {
    fn is_like(&self, other: &Self) -> bool {
        let of = |scene: &Self| (scene.is_plain, scene.picture.as_ref().map(|picture| picture.of));
        of(self) == of(other)
    }

    /// Lights are fainter over a picture.
    fn lights(&self) -> f32 {
        if self.picture.is_some() { OVER_PICTURE } else { 1.0 }
    }
}

/// One background on its way to be another one.
#[derive(Default)]
struct Scenes {
    from: Option<Scene>,
    to: Option<Scene>,
    /// Seconds since it set off.
    since: f32,
}

impl Scenes {
    fn head_for(&mut self, to: Scene, seconds: f32, still: bool) {
        self.since += seconds;
        match self.to.replace(to.clone()) {
            // Another size of the same picture, or somebody moves a slider: that is to be seen at once.
            Some(there) if there.is_like(&to) => {}
            Some(there) => match &self.from {
                // Turning back goes on from where it is.
                Some(from) if from.is_like(&to) => {
                    (self.from, self.since) = (Some(there), (FADE - self.since).max(0.0));
                }
                Some(_) => {}
                None => (self.from, self.since) = (Some(there), 0.0),
            },
            None => {}
        }
        if still || self.since >= FADE {
            self.from = None;
        }
    }

    /// How far it is, from 0 to 1. As fast backwards as it is forwards.
    fn gone(&self) -> f32 {
        let gone = if self.from.is_some() { (self.since / FADE).clamp(0.0, 1.0) } else { 1.0 };
        gone * gone * (3.0 - 2.0 * gone)
    }
}

struct Gpu {
    format: TextureFormat,
    backdrop: RenderPipeline,
    wash: RenderPipeline,
    layout: BindGroupLayout,
    sampler: Sampler,
    numbers: Buffer,
    written: Vec<u8>,
    bound: BindGroup,
    /// The pictures that are bound: the one that is shown, and the one before while that is still seen.
    pictures: [Option<Arc<Softened>>; 2],
    /// The last ones that were shown. Handing a large one over takes longer than a frame has.
    kept: Vec<(Arc<Softened>, TextureView)>,
    nothing: TextureView,
}

impl Compositor<App> for Room {
    fn render(&mut self, frame: &mut Frame<'_, App>) {
        let (device, queue, seconds) = (frame.device, frame.queue, frame.dt as f32);
        let paint = frame.paint_frame();
        let (window, clear) = (paint.viewport(), paint.clear_color());
        let (app, still) = (&frame.rt.state, frame.rt.reduced_motion());
        let theme = &app.look.theme;
        let (is_plain, picture) = (app.has_lights_only(), app.behind().cloned());
        let scene = Scene { picture, is_plain, dim: app.dim(), ground: theme.background };
        self.scenes.head_for(scene, seconds, still);

        self.lights.head_for(theme.lights, seconds, still);
        let switches = app.backdrop.switches;
        if self.switches.replace(switches).is_some_and(|before| before != switches) {
            self.wash = Some(0.0);
        } else if let Some(since) = &mut self.wash {
            *since += seconds;
        }
        self.wash = self.wash.filter(|since| !still && *since < GLIDE);

        let numbers = numbers(theme, &self.scenes, self.lights.now(), self.wash, window);
        let mut changed = false;
        if self.gpu.as_ref().is_none_or(|gpu| gpu.format != frame.format) {
            self.gpu = Some(Gpu::new(device, queue, frame.format));
            changed = true;
        }
        let gpu = self.gpu.as_mut().expect("just made");
        let of = |scene: &Option<Scene>| scene.as_ref().and_then(|scene| scene.picture.clone());
        let pictures = [of(&self.scenes.to), of(&self.scenes.from)];
        let is_same = |(old, new): (&Option<Arc<Softened>>, &Option<Arc<Softened>>)| match (old, new) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (old, new) => old.is_none() && new.is_none(),
        };
        if !gpu.pictures.iter().zip(&pictures).all(is_same) {
            gpu.bind(device, queue, pictures);
            changed = true;
        }
        if gpu.written != numbers {
            frame.write_buffer(&gpu.numbers, 0, &numbers);
            gpu.written = numbers;
            changed = true;
        }
        // Everything that isn't one of the two is weather.
        changed |= self.weather.go_on(frame, |place| place > WASH);
        if !changed {
            frame.effects_unchanged();
        }

        // Rune's own way of drawing a frame, but for the two places kept for this.
        frame.prepare_ui();
        let (washing, weather) = (self.wash.is_some(), &self.weather);
        let gpu = self.gpu.as_ref().expect("made above");
        frame.ui.draw_with(frame.encoder, frame.target, clear, &mut |pass, site| {
            let pipeline = match site.mark {
                BACKDROP => Some(&gpu.backdrop),
                WASH if washing => Some(&gpu.wash),
                WASH => return,
                _ => None,
            };
            let ([x, y, width, height], [across, down]) = (site.instance.rect, site.size.map(|size| size as f32));
            pass.set_viewport(x - site.origin[0], y - site.origin[1], width, height, 0.0, 1.0);
            let Some(pipeline) = pipeline else { return weather.draw(site.mark, site.format, pass) };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &gpu.bound, &[]);
            pass.draw(0..3, 0..1);
            pass.set_viewport(0.0, 0.0, across, down, 0.0, 1.0);
        });
    }

    fn animating(&self) -> bool {
        self.lights.from.is_some() || self.scenes.from.is_some() || self.wash.is_some() || self.weather.is_fast()
    }

    /// Only what changed is drawn again. All of this goes through Rune's renderer, inside the part
    /// of the window it asks for.
    fn partial_frames(&self) -> bool {
        true
    }

    fn release_gpu(&mut self) {
        self.weather.release_gpu();
        self.gpu = None;
    }
}

/// The shader's `Room`, as bytes.
fn numbers(
    theme: &Theme,
    scenes: &Scenes,
    [first, second, third]: [Tint; 3],
    wash: Option<f32>,
    window: (f32, f32),
) -> Vec<u8> {
    let gone = scenes.gone();
    let (to, from) = (scenes.to.as_ref(), scenes.from.as_ref().or(scenes.to.as_ref()));
    let between = |of: &dyn Fn(&Scene) -> f32| {
        let [from, to] = [from, to].map(|scene| scene.map_or(0.0, of));
        from + (to - from) * gone
    };
    let has = |scene: Option<&Scene>| f32::from(u8::from(scene.is_some_and(|scene| scene.picture.is_some())));
    let stored = |color: Color| {
        let [r, g, b, _] = color.alpha(1.0).premul_srgb(1.0);
        [r, g, b, color.a]
    };
    let light = |tint: Tint, lightness, chroma, strength: f32| {
        stored(tint.at(lightness, chroma, strength * between(&Scene::lights)))
    };
    let under = |scene: Option<&Scene>| stored(scene.map_or(theme.background, |scene| scene.ground));
    let (old, new) = (under(from), under(to));
    let ground = std::array::from_fn(|n| old[n] + (new[n] - old[n]) * gone);
    /// As far as the wash gets, in points.
    const FAR: f32 = 1200.0;
    /// When it shows most.
    const PEAK: f32 = 0.18;
    let washed = wash.unwrap_or(GLIDE) / GLIDE;
    let reach = FAR * (0.05 + 0.95 * EASE.eval(washed));
    let shows = if washed < PEAK { EASE.eval(washed / PEAK) } else { 1.0 - EASE.eval((washed - PEAK) / (1.0 - PEAK)) };
    let numbers: [[f32; 4]; NUMBERS / 4] = [
        [window.0, window.1, has(to), reach],
        ground,
        stored(theme.scrim.alpha(between(&|scene| scene.dim).clamp(0.0, 1.0))),
        light(first, 0.62, 0.19, 0.3),
        light(second, 0.56, 0.17, 0.22),
        light(third, 0.52, 0.16, 0.22),
        stored(theme.character.at(0.75, 0.2, 0.5 * shows)),
        stored(theme.character.at(0.7, 0.18, 0.14 * shows)),
        [has(from), gone, 0.0, 0.0],
    ];
    numbers.as_flattened().iter().flat_map(|number| number.to_le_bytes()).collect()
}

impl Gpu {
    fn new(device: &Device, queue: &Queue, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("room"),
            source: ShaderSource::Wgsl(include_str!("room.wgsl").into()),
        });
        let entry =
            |binding, ty| BindGroupLayoutEntry { binding, visibility: ShaderStages::VERTEX_FRAGMENT, ty, count: None };
        let seen = |binding| {
            let ty = BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            };
            entry(binding, ty)
        };
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("room"),
            entries: &[
                entry(
                    0,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                seen(1),
                entry(2, BindingType::Sampler(SamplerBindingType::Filtering)),
                seen(3),
            ],
        });
        let pipelines = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("room"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |fragment, blend| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipelines),
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some("everywhere"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState { format, blend, write_mask: ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let backdrop = pipeline("backdrop", None);
        let wash = pipeline("wash", Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING));
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let numbers = device.create_buffer(&BufferDescriptor {
            label: Some("room"),
            size: (NUMBERS * size_of::<f32>()) as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let nothing = hand_over(device, queue, (1, 1), &[0; 4]);
        let bound = bind(device, &layout, &sampler, &numbers, [&nothing; 2]);
        let (written, pictures, kept) = (Vec::new(), [None, None], Vec::new());
        Self { format, backdrop, wash, layout, sampler, numbers, written, bound, pictures, kept, nothing }
    }

    /// Has these be the pictures that are drawn.
    fn bind(&mut self, device: &Device, queue: &Queue, pictures: [Option<Arc<Softened>>; 2]) {
        for picture in pictures.iter().flatten() {
            if !self.kept.iter().any(|(kept, _)| Arc::ptr_eq(kept, picture)) {
                let view = hand_over(device, queue, picture.size, &picture.pixels);
                self.kept.push((Arc::clone(picture), view));
            }
        }
        // The last one stays for whoever comes back to it from where there is none.
        let is_drawn = |kept: &Arc<Softened>| pictures.iter().flatten().any(|one| Arc::ptr_eq(one, kept));
        if pictures.iter().any(Option::is_some) {
            self.kept.retain(|(kept, _)| is_drawn(kept));
        }
        let view = |picture: &Option<Arc<Softened>>| {
            let kept = |picture| self.kept.iter().find(|(kept, _)| Arc::ptr_eq(kept, picture));
            picture.as_ref().and_then(kept).map_or(&self.nothing, |(_, view)| view)
        };
        let views = [view(&pictures[0]), view(&pictures[1])];
        self.bound = bind(device, &self.layout, &self.sampler, &self.numbers, views);
        self.pictures = pictures;
    }
}

/// Hands a picture to the graphics chip.
fn hand_over(device: &Device, queue: &Queue, (width, height): (u32, u32), pixels: &[u8]) -> TextureView {
    let size = Extent3d { width, height, depth_or_array_layers: 1 };
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("picture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let rows = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), pixels, rows, size);
    texture.create_view(&Default::default())
}

fn bind(
    device: &Device,
    layout: &BindGroupLayout,
    sampler: &Sampler,
    numbers: &Buffer,
    [picture, before]: [&TextureView; 2],
) -> BindGroup {
    let entry = |binding, resource| BindGroupEntry { binding, resource };
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("room"),
        layout,
        entries: &[
            entry(0, numbers.as_entire_binding()),
            entry(1, BindingResource::TextureView(picture)),
            entry(2, BindingResource::Sampler(sampler)),
            entry(3, BindingResource::TextureView(before)),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [Tint; 3] = [Tint { hue: 30.0, chroma: 1.0 }; 3];
    const BLUE: [Tint; 3] = [Tint { hue: 250.0, chroma: 0.5 }; 3];

    #[test]
    fn lights_set_off_from_where_they_are() {
        let mut lights = Lights::default();
        lights.head_for(RED, 0.0, false);
        assert_eq!((lights.from, lights.now()), (None, RED), "the first are there at once");
        lights.head_for(BLUE, 0.1, false);
        lights.head_for(BLUE, 0.1, false);
        let on_the_way = lights.now();
        assert!(on_the_way != RED && on_the_way != BLUE);
        lights.head_for(RED, 0.1, false);
        assert_eq!(lights.now(), on_the_way, "turning back starts from there");
        lights.head_for(RED, GLIDE, false);
        assert_eq!((lights.from, lights.now()), (None, RED));
    }

    fn scene(of: Option<u64>, dim: f32) -> Scene {
        let picture = of.map(|of| Arc::new(Softened { of: Some((of, 0)), ..Softened::default() }));
        Scene { is_plain: picture.is_none(), picture, dim, ground: Color::BLACK }
    }

    #[test]
    fn one_background_becomes_the_other_by_and_by() {
        let (sea, nothing) = (|| scene(Some(1), 0.3), || scene(None, 0.1));
        let mut scenes = Scenes::default();
        scenes.head_for(sea(), 0.0, false);
        assert_eq!((scenes.from.is_some(), scenes.gone()), (false, 1.0), "the first is there at once");
        scenes.head_for(scene(Some(1), 0.8), 0.1, false);
        assert!(scenes.from.is_none(), "the same one, blurred or dimmed another way");

        scenes.head_for(nothing(), 0.1, false);
        assert_eq!(scenes.gone(), 0.0);
        scenes.head_for(nothing(), FADE / 4.0, false);
        let gone = scenes.gone();
        assert!(gone > 0.0 && gone < 0.5);
        // Whoever turns back sees no jump.
        scenes.head_for(sea(), 0.0, false);
        assert!((scenes.gone() - (1.0 - gone)).abs() < 1e-5);
        assert!(scenes.from.as_ref().is_some_and(|from| from.picture.is_none()));
        scenes.head_for(sea(), FADE, false);
        assert!(scenes.from.is_none());

        scenes.head_for(nothing(), 0.0, true);
        assert!(scenes.from.is_none(), "with less motion it is there at once");
    }

    #[test]
    fn with_less_motion_lights_are_there_at_once() {
        let mut lights = Lights::default();
        lights.head_for(RED, 0.0, true);
        lights.head_for(BLUE, 0.0, true);
        assert_eq!((lights.from, lights.now()), (None, BLUE));
    }
}
