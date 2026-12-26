//! Generates game assets from words on the developer's own PC, for any Calyx
//! project. [`doctor`] lists and installs the tools and models of the
//! [`catalog`], and [`concept`] makes concept images from asset files. [`sfx`]
//! makes sound effects and [`music`] music tracks, both ready to play.
//!
//! Each kind of generator is a trait, so that a model can be swapped and the
//! tests can run without a GPU. Images are [`image::ImageTool`],
//! sounds [`sound_tool::SoundTool`] and music [`music_tool::MusicTool`].

pub mod audio;
pub mod catalog;
pub mod concept;
pub mod doctor;
pub mod gpu;
pub mod hash;
pub mod image;
pub mod listen;
pub mod music;
pub mod music_tool;
pub mod project;
pub mod recording;
pub mod server;
pub mod sfx;
pub mod sound_tool;
pub mod stage;
