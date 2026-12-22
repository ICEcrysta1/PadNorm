//! 配色切换时只保留上一帧，圆内直接显示当前界面。

use std::sync::Arc;
use std::sync::OnceLock;

use iced::Animation;
use iced::Event;
use iced::Fill;
use iced::Length;
use iced::Point;
use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::image;
use iced::advanced::image::Renderer as _;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::mouse;
use iced::window;

use super::raster::rgba_handle;
use crate::Element;
use crate::render::Renderer;
use crate::render::shader;
use crate::render::texture_pipeline;
use crate::render::upload_texture;
use crate::render::wgpu;
use crate::style::Transition;

/// 叠在窗口内容上方，首帧确定圆心，扩散完成后通知调用方释放旧画面。
pub fn theme_reveal<'a, Message: Clone + 'a>(
    frame: &'a window::Screenshot,
    transition: Transition,
    finished: Message,
) -> Element<'a, Message> {
    Element::new(Reveal {
        frame,
        transition,
        finished,
    })
}

struct Reveal<'a, Message> {
    frame: &'a window::Screenshot,
    transition: Transition,
    finished: Message,
}

#[derive(Default)]
struct State {
    animation: Option<Animation<bool>>,
    center: Point,
    radius: f32,
    texture: Arc<OnceLock<Binding>>,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Reveal<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let scale = self.frame.scale_factor;
        let size = self.frame.size;
        // 窗口尺寸或缩放改变后旧画面不再与控件对齐。
        if (bounds.width * scale).round() as u32 != size.width
            || (bounds.height * scale).round() as u32 != size.height
        {
            state.animation = None;
            shell.publish(self.finished.clone());
            return;
        }
        let animation = state.animation.get_or_insert_with(|| {
            let center = cursor
                .land()
                .position_over(bounds)
                .unwrap_or(bounds.center());
            state.center = Point::new((center.x - bounds.x) * scale, (center.y - bounds.y) * scale);
            Animation::new(false)
                .duration(self.transition.duration)
                .easing(self.transition.easing)
                .go(true, *now)
        });
        if animation.is_animating(*now) {
            let Point { x, y } = state.center;
            let reach = x
                .max(size.width as f32 - x)
                .hypot(y.max(size.height as f32 - y));
            state.radius = animation.interpolate(0.0, reach, *now);
            shell.request_redraw();
        } else {
            state.animation = None;
            shell.publish(self.finished.clone());
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        if state.animation.is_none() {
            return;
        }
        if let Some(renderer) = renderer.shader() {
            shader::Shader::<Message, _>::new(self)
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        } else {
            // 软件渲染只清除每条扫描线落在圆内的连续像素。
            let Size { width, height } = self.frame.size;
            let mut pixels = self.frame.rgba.to_vec();
            let Point { x, y } = state.center;
            for (row, line) in pixels.chunks_exact_mut(width as usize * 4).enumerate() {
                let dy = row as f32 + 0.5 - y;
                if dy.abs() < state.radius {
                    let dx = (state.radius * state.radius - dy * dy).sqrt();
                    let start = (x - dx).round() as usize;
                    let end = (x + dx).round().min(width as f32) as usize;
                    line[start * 4..end * 4].fill(0);
                }
            }
            renderer.draw_image(
                image::Image::new(rgba_handle(width, height, pixels)),
                layout.bounds(),
                layout.bounds(),
            );
        }
    }
}

impl<Message> shader::Program<Message> for Reveal<'_, Message> {
    type State = State;
    type Primitive = Mask;

    fn draw(&self, state: &State, _: mouse::Cursor, _: Rectangle) -> Mask {
        Mask {
            frame: self.frame.clone(),
            texture: Arc::clone(&state.texture),
            circle: [state.center.x, state.center.y, state.radius, 0.0],
        }
    }
}

#[derive(Debug)]
struct Mask {
    frame: window::Screenshot,
    texture: Arc<OnceLock<Binding>>,
    circle: [f32; 4],
}

#[derive(Debug)]
struct Binding {
    uniform: wgpu::Buffer,
    group: wgpu::BindGroup,
}

struct Pipeline(wgpu::RenderPipeline);

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("配色扩散"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
@group(0) @binding(0) var previous: texture_2d<f32>;
@group(0) @binding(1) var<uniform> circle: vec4<f32>;

@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let d = distance(p.xy, circle.xy) - circle.z;
    let opacity = smoothstep(-0.5, 0.5, d);
    return textureLoad(previous, vec2<i32>(p.xy), 0) * opacity;
}
"#
                .into(),
            ),
        });
        Self(texture_pipeline(device, format, "配色扩散", None, &shader))
    }
}

impl shader::Primitive for Mask {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &Rectangle,
        _: &shader::Viewport,
    ) {
        // 每次切换只上传一次旧画面，后续帧仅更新圆心和半径。
        let binding = self.texture.get_or_init(|| {
            let size = self.frame.size;
            let texture = upload_texture(
                device,
                queue,
                "切换前的画面",
                [size.width, size.height],
                wgpu::TextureFormat::Rgba8Unorm,
                &self.frame.rgba,
            );
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("配色扩散范围"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("配色扩散"),
                layout: &pipeline.0.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&texture),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
            Binding { uniform, group }
        });
        queue.write_buffer(
            &binding.uniform,
            0,
            self.circle.map(f32::to_le_bytes).as_flattened(),
        );
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        if let Some(binding) = self.texture.get() {
            pass.set_pipeline(&pipeline.0);
            pass.set_bind_group(0, &binding.group, &[]);
            pass.draw(0..3, 0..1);
        }
        true
    }
}

#[cfg(test)]
#[path = "../../../tests/src/graphics/image/reveal_test.rs"]
mod tests;
