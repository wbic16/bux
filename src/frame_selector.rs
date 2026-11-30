//! The universal frame selector: libphext-rs lives on the
//! simulator side; in-machine, software sees a peripheral that
//! selects a frame (a scroll, addressed by its phext coordinate)
//! and reads or writes its text through a window.
//!
//! Register model (the shape software will be written against):
//! - select(coord): point the selector at a frame.
//! - read(): the selected frame's text.
//! - write(text): replace the selected frame's text.
//! Coordinates are libphext coordinates, canonicalised through
//! libphext itself — the machine's address space of frames is
//! the phext's coordinate space, nothing narrower.

use std::collections::BTreeMap;

pub struct FrameSelector {
    /// Frame store: canonical coordinate string -> scroll text.
    frames: BTreeMap<String, String>,
    /// The currently selected coordinate, canonical form.
    selected: String,
}

impl FrameSelector {
    pub fn new() -> Self {
        let origin = libphext::phext::to_coordinate("1.1.1/1.1.1/1.1.1").to_string();
        FrameSelector {
            frames: BTreeMap::new(),
            selected: origin,
        }
    }

    /// Canonicalise a coordinate through libphext.
    pub fn canonical(coord: &str) -> String {
        libphext::phext::to_coordinate(coord).to_string()
    }

    /// Point the selector at `coord`. Returns the canonical form.
    pub fn select(&mut self, coord: &str) -> String {
        self.selected = Self::canonical(coord);
        self.selected.clone()
    }

    pub fn selected(&self) -> &str {
        &self.selected
    }

    /// Read the selected frame's text (empty if never written).
    pub fn read(&self) -> String {
        self.frames.get(&self.selected).cloned().unwrap_or_default()
    }

    /// Write the selected frame's text.
    pub fn write(&mut self, text: &str) {
        self.frames.insert(self.selected.clone(), text.to_string());
    }

    /// Number of frames written so far.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }
}

impl Default for FrameSelector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_write_read_roundtrip() {
        let mut fs = FrameSelector::new();
        let c = fs.select("1.1.1/1.2.1/1.1.1");
        fs.write("Penelope keeps the map.");
        assert_eq!(fs.read(), "Penelope keeps the map.");
        assert_eq!(fs.frame_count(), 1);
        // Another frame is independent.
        fs.select("2.2.2/2.2.2/2.2.2");
        assert_eq!(fs.read(), "");
        fs.select(&c);
        assert_eq!(fs.read(), "Penelope keeps the map.");
    }
}
