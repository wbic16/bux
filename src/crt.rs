//! The high-res CRT: a 1120x384 intensity buffer with phosphor
//! persistence. Each presented frame excites the phosphor where
//! the beam draws; between frames the phosphor decays by a fixed
//! factor. This is the render model the front-end displays —
//! headless, it exports PGM stills for QC.

pub use crate::mux::{OUT_H as SCREEN_H, OUT_W as SCREEN_W};

/// Phosphor decay per presented frame (fraction retained).
pub const PHOSPHOR_DECAY: f32 = 0.72;

pub struct Crt {
    phosphor: Vec<f32>,
    frame: Vec<u8>,
}

impl Crt {
    pub fn new() -> Self {
        Crt {
            phosphor: vec![0.0; SCREEN_W * SCREEN_H],
            frame: vec![0; SCREEN_W * SCREEN_H],
        }
    }

    /// Present one composite frame: decay the phosphor, excite
    /// it with the new image, and return the visible frame.
    pub fn present(&mut self, composite: &[u8]) -> &[u8] {
        for (i, &px) in composite.iter().enumerate().take(self.phosphor.len()) {
            let excited = px as f32 / 255.0;
            let decayed = self.phosphor[i] * PHOSPHOR_DECAY;
            self.phosphor[i] = excited.max(decayed);
            self.frame[i] = (self.phosphor[i] * 255.0) as u8;
        }
        &self.frame
    }

    /// Write the current frame as a PGM (P5) file — the QC still.
    pub fn write_pgm(&self, path: &str) -> std::io::Result<()> {
        let mut out = format!("P5\n{} {}\n255\n", SCREEN_W, SCREEN_H).into_bytes();
        out.extend_from_slice(&self.frame);
        std::fs::write(path, out)
    }
}

impl Default for Crt {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phosphor_decays_after_the_beam_leaves() {
        let mut crt = Crt::new();
        let lit = vec![255u8; SCREEN_W * SCREEN_H];
        let dark = vec![0u8; SCREEN_W * SCREEN_H];
        let f1 = crt.present(&lit).to_vec();
        assert_eq!(f1[0], 255);
        let f2 = crt.present(&dark).to_vec();
        assert!(f2[0] > 0 && f2[0] < 255, "afterglow expected, got {}", f2[0]);
        let f3 = crt.present(&dark).to_vec();
        assert!(f3[0] < f2[0], "afterglow must keep decaying");
    }
}
