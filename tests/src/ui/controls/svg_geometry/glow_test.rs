use super::*;

impl FlowMap {
    pub(in crate::ui::controls::svg_geometry) fn sample(&self, index: usize) -> [f32; 2] {
        let bytes = self.pixels[index];
        [
            i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32767.0,
            i16::from_le_bytes([bytes[2], bytes[3]]) as f32 / 32767.0,
        ]
    }
}
