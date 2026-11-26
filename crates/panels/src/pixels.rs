//! Pixel helpers mirroring what upstream does with PIL (`crop`, `rotate`) and
//! `library/lcd/serialize.py` (RGB565 / BGR / BGRA), on RGBA frames.

use panelforge_core::Rect;

/// A cropped RGBA image.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Img {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>, // RGBA, row-major
}

impl Img {
    pub fn crop(rgba: &[u8], width: u32, d: Rect) -> Self {
        let mut px = Vec::with_capacity((d.w * d.h * 4) as usize);
        for y in d.y..d.y + d.h {
            let row = ((y * width + d.x) * 4) as usize;
            px.extend_from_slice(&rgba[row..row + (d.w * 4) as usize]);
        }
        Self { w: d.w, h: d.h, px }
    }

    fn at(&self, x: u32, y: u32) -> &[u8] {
        let i = ((y * self.w + x) * 4) as usize;
        &self.px[i..i + 4]
    }

    /// PIL `image.rotate(deg, expand=True)`: counter-clockwise, deg in {0, 90, 180, 270}.
    pub fn rotate(&self, deg: u32) -> Self {
        let (w, h) = (self.w, self.h);
        let (nw, nh) = if deg % 180 == 90 { (h, w) } else { (w, h) };
        let mut px = Vec::with_capacity(self.px.len());
        for y in 0..nh {
            for x in 0..nw {
                px.extend_from_slice(match deg {
                    0 => self.at(x, y),
                    90 => self.at(w - 1 - y, x),
                    180 => self.at(w - 1 - x, h - 1 - y),
                    270 => self.at(y, h - 1 - x),
                    _ => unreachable!("rotate by {deg}"),
                });
            }
        }
        Self { w: nw, h: nh, px }
    }

    /// `serialize.image_to_RGB565`.
    pub fn rgb565(&self, big_endian: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() / 2);
        for p in self.px.chunks_exact(4) {
            let v = ((p[0] as u16 >> 3) << 11) | ((p[1] as u16 >> 2) << 5) | (p[2] as u16 >> 3);
            out.extend_from_slice(&if big_endian { v.to_be_bytes() } else { v.to_le_bytes() });
        }
        out
    }

    /// `serialize.image_to_BGR`.
    pub fn bgr(&self) -> Vec<u8> {
        self.px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect()
    }

    /// `serialize.image_to_BGRA`.
    pub fn bgra(&self) -> Vec<u8> {
        self.px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
    }
}

/// Test frame: every pixel distinct, so a wrong crop/rotation/order shows up in the bytes.
#[cfg(test)]
pub(crate) fn test_frame(w: u32, h: u32) -> Vec<u8> {
    (0..w * h).flat_map(|i| [(i * 8) as u8, (i * 4 + 1) as u8, (255 - i * 8) as u8, 255]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2x1 image [A B]
    fn ab() -> Img {
        Img { w: 2, h: 1, px: vec![1, 1, 1, 1, 2, 2, 2, 2] }
    }

    #[test]
    fn rotate_like_pil() {
        // PIL rotate(90) is counter-clockwise: [A B] -> B on top of A
        assert_eq!(ab().rotate(90), Img { w: 1, h: 2, px: vec![2, 2, 2, 2, 1, 1, 1, 1] });
        assert_eq!(ab().rotate(270), Img { w: 1, h: 2, px: vec![1, 1, 1, 1, 2, 2, 2, 2] });
        assert_eq!(ab().rotate(180), Img { w: 2, h: 1, px: vec![2, 2, 2, 2, 1, 1, 1, 1] });
        let f = Img { w: 3, h: 2, px: test_frame(3, 2) };
        assert_eq!(f.rotate(90).rotate(270), f);
        assert_eq!(f.rotate(180).rotate(180), f);
    }

    #[test]
    fn serializers() {
        let red = Img { w: 1, h: 1, px: vec![255, 0, 0, 128] };
        assert_eq!(red.rgb565(true), vec![0xF8, 0x00]);
        assert_eq!(red.rgb565(false), vec![0x00, 0xF8]);
        assert_eq!(red.bgr(), vec![0, 0, 255]);
        assert_eq!(red.bgra(), vec![0, 0, 255, 128]);
        let f = test_frame(4, 3);
        assert_eq!(Img::crop(&f, 4, Rect { x: 1, y: 2, w: 2, h: 1 }).px, f[(9 * 4)..(11 * 4)].to_vec());
    }
}
