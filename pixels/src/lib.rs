//! The parts of Morphite that work on every pixel or on every cell of a table, on all cores.

pub mod ascii;
pub mod data;
pub mod differ;
pub mod effects;
pub mod files;
pub mod frame;
pub mod gifs;
pub mod jpeg;
pub mod jpegopt;
mod jpegread;
pub mod jpegview;
pub mod lzw;
pub mod pack;
pub mod paint;
pub mod palette;
pub mod photo;
pub mod pngview;
pub mod resize;
pub mod webp;
