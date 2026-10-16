//! `rune-engine`
//! High-level document services, tile calculations, page layout, and geometry.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DipRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl DipRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
}

pub struct TileMath;

impl TileMath {
    pub const TILE_SIZE: u32 = 512;
    pub const MAX_SINGLE_TILE_PX: u32 = 1024;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dip_rect_contains() {
        let rect = DipRect::new(10.0, 20.0, 100.0, 50.0);
        assert!(rect.contains(50.0, 30.0));
        assert!(!rect.contains(5.0, 30.0));
    }
}
