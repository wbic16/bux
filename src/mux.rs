//! The multiplexer: the box's one face to its human.
//! - Display: eight 280x192 screens composed into one 1120x384
//!   frame, 2x2.
//! - Keyboard: one keyboard, automatic KVM switching — focus
//!   follows the most recently active machine (joystick button
//!   or keypress claims focus), or is set explicitly.
//! - Audio: multiplexed — the focused machine's speaker line is
//!   the one you hear, unless another machine is sounding, in
//!   which case the sounding machine wins until it goes quiet.

use crate::machine::{SCREEN_H, SCREEN_W};

pub const OUT_W: usize = SCREEN_W * 4;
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

    /// Compose eight screens into the 1120x384 frame:
    /// machines 0-3 across the top, 4-7 across the bottom.
    pub fn compose(&mut self, screens: &[&[u8]]) -> &[u8] {
        for (idx, screen) in screens.iter().enumerate().take(8) {
            let ox = (idx % 4) * SCREEN_W;
            let oy = (idx / 4) * SCREEN_H;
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
    fn composite_is_1120x384() {
        assert_eq!(OUT_W, 1120);
        assert_eq!(OUT_H, 384);
    }

    #[test]
    fn compose_places_quadrants() {
        let mut mux = Multiplexer::new();
        let s: Vec<Vec<u8>> = (0..8)
            .map(|i| vec![(i as u8 + 1) * 10; SCREEN_W * SCREEN_H])
            .collect();
        let refs: Vec<&[u8]> = s.iter().map(|v| &v[..]).collect();
        let out = mux.compose(&refs).to_vec();
        // Top row: machines 0-3 across.
        assert_eq!(out[0], 10);
        assert_eq!(out[SCREEN_W], 20);
        assert_eq!(out[2 * SCREEN_W], 30);
        assert_eq!(out[3 * SCREEN_W], 40);
        // Bottom row: machines 4-7.
        assert_eq!(out[SCREEN_H * OUT_W], 50);
        assert_eq!(out[SCREEN_H * OUT_W + SCREEN_W], 60);
        assert_eq!(out[SCREEN_H * OUT_W + 3 * SCREEN_W], 80);
    }

    #[test]
    fn audio_prefers_focus_then_any_sounding() {
        let mux = Multiplexer::new();
        assert_eq!(mux.audio_source(&[false, true, false, false]), Some(1));
        assert_eq!(mux.audio_source(&[true, true, false, false]), Some(0));
        assert_eq!(mux.audio_source(&[false, false, false, false]), None);
    }
}
