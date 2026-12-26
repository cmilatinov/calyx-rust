//! Generates game assets from words on the developer's own PC, for any Calyx
//! project. [`doctor`] lists and installs the tools and models of the
//! [`catalog`], [`concept`] makes concept images from asset
//! files, [`texture`] tiling textures and [`sky`] skies.
//!
//! Each kind of generator is a trait, so that a model can be swapped and the
//! tests can run without a GPU. Images are [`image::ImageTool`].

pub mod catalog;
pub mod concept;
pub mod doctor;
pub mod gpu;
pub mod hash;
pub mod image;
pub mod plane;
pub mod project;
pub mod sky;
pub mod stage;
pub mod texture;
