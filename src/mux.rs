//! The multiplexer: the box's one face to its human.
//! - Display: four 280x192 screens composed into one 560x384
//!   frame, 2x2.
//! - Keyboard: one keyboard, automatic KVM switching — focus
//!   follows the most recently active machine (joystick button
//!   or keypress claims focus), or is set explicitly.
//! - Audio: multiplexed — the focused machine's speaker line is
//!   the one you hear, unless another machine is sounding, in
//!   which case the sounding machine wins until it goes quiet.

use crate::machine::{SCREEN_H, SCREEN_W};

pub const OUT_W: usize = SCREEN_W * 2;
pub const OUT_H: usize = SCREEN_H * 2;

pub struct Multiplexer {
    focus: usize,
    composite: Vec<u8>,
}

impl Multiplexer {
    pub fn new() -> Self {
        Multiplexer {
            focus: 0,
            composite: vec![0; OUT_W * OUT_H],
        }
    }

    pub fn focus(&self) -> usize {
        self.focus
    }

    /// Automatic KVM: activity on machine `idx` claims the keyboard.
    pub fn claim_focus(&mut self, idx: usize) {
        self.focus = idx;
    }

    pub fn set_focus(&mut self, idx: usize) {
        self.focus = idx % crate::MACHINES;
    }

    /// Compose four screens into the 560x384 frame:
    /// machine 0 top-left, 1 top-right, 2 bottom-left, 3 bottom-right.
    pub fn compose(&mut self, screens: &[&[u8]]) -> &[u8] {
        for (idx, screen) in screens.iter().enumerate().take(4) {
            let ox = (idx % 2) * SCREEN_W;
            let oy = (idx / 2) * SCREEN_H;
            for y in 0..SCREEN_H {
                let src = y * SCREEN_W;
                let dst = (oy + y) * OUT_W + ox;
                self.composite[dst..dst + SCREEN_W].copy_from_slice(&screen[src..src + SCREEN_W]);
            }
        }
        &self.composite
    }

    /// Audio mux: focused machine first; a sounding machine
    /// preempts a silent focus.
    pub fn audio_source(&self, sounding: &[bool; 4]) -> Option<usize> {
        if sounding[self.focus] {
            return Some(self.focus);
        }
        sounding.iter().position(|&s| s)
    }
}

impl Default for Multiplexer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_is_560x384() {
        assert_eq!(OUT_W, 560);
        assert_eq!(OUT_H, 384);
    }

    #[test]
    fn compose_places_quadrants() {
        let mut mux = Multiplexer::new();
        let s0 = vec![10u8; SCREEN_W * SCREEN_H];
        let s1 = vec![20u8; SCREEN_W * SCREEN_H];
        let s2 = vec![30u8; SCREEN_W * SCREEN_H];
        let s3 = vec![40u8; SCREEN_W * SCREEN_H];
        let out = mux.compose(&[&s0, &s1, &s2, &s3]).to_vec();
        assert_eq!(out[0], 10); // top-left
        assert_eq!(out[SCREEN_W], 20); // top-right
        assert_eq!(out[SCREEN_H * OUT_W], 30); // bottom-left
        assert_eq!(out[SCREEN_H * OUT_W + SCREEN_W], 40); // bottom-right
    }

    #[test]
    fn audio_prefers_focus_then_any_sounding() {
        let mux = Multiplexer::new();
        assert_eq!(mux.audio_source(&[false, true, false, false]), Some(1));
        assert_eq!(mux.audio_source(&[true, true, false, false]), Some(0));
        assert_eq!(mux.audio_source(&[false, false, false, false]), None);
    }
}
