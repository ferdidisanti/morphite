//! The parts of Morphite that work on every pixel or on every cell of a table, on all cores.

pub mod data;
pub mod differ;
pub mod files;
pub mod jpeg;
pub mod jpegopt;
mod jpegread;
pub mod jpegview;
pub mod lzw;
pub mod pack;
pub mod paint;
pub mod palette;
pub mod pngview;
pub mod resize;
pub mod webp;
