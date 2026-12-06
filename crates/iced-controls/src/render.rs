//! 自绘控件、图像和着色器使用的渲染器接口。

pub use iced::Renderer;
pub use iced::advanced::Layout;
pub use iced::advanced::Renderer as CoreRenderer;
pub use iced::advanced::Widget;
pub use iced::advanced::graphics::color;
pub use iced::advanced::graphics::geometry;
pub use iced::advanced::graphics::mesh;
pub use iced::advanced::image;
pub use iced::advanced::layout;
pub use iced::advanced::overlay;
pub use iced::advanced::renderer;
pub use iced::advanced::svg as svg_renderer;
pub use iced::advanced::widget;
pub(crate) use iced::wgpu;
pub(crate) use iced::widget::shader;

/// 将顶点两两交错排列的连续描边转成同形状的填充轮廓。
pub fn strip_outline(vertices: &[mesh::SolidVertex2D]) -> geometry::Path {
    geometry::Path::new(|builder| {
        let point = |vertex: &mesh::SolidVertex2D| {
            let [x, y] = vertex.position;
            iced::Point::new(x, y)
        };
        let (pairs, _) = vertices.as_chunks::<2>();
        if let Some((first, rest)) = pairs.split_first() {
            builder.move_to(point(&first[0]));
            for pair in rest {
                builder.line_to(point(&pair[0]));
            }
            for pair in pairs.iter().rev() {
                builder.line_to(point(&pair[1]));
            }
            builder.close();
        }
    })
}
