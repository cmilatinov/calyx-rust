//! Generates game assets from words on the developer's own PC, for any Calyx
//! project. [`doctor`] lists and installs the tools and models of the
//! [`catalog`], [`concept`] makes concept images from asset files, [`texture`]
//! tiling textures and [`sky`] skies. [`model`] turns a concept image into a
//! prop, and [`import`] adds that to the project as a prefab.
//!
//! Each kind of generator is a trait, so that a model can be swapped and the
//! tests can run without a GPU. Images are [`image::ImageTool`],
//! 3D objects [`image_to_3d::ImageTo3d`], and mesh work [`mesh::MeshTool`].

pub mod catalog;
pub mod concept;
pub mod doctor;
pub mod gpu;
pub mod hash;
pub mod image;
pub mod image_to_3d;
pub mod import;
pub mod mesh;
pub mod model;
pub mod plane;
pub mod project;
pub mod sky;
pub mod stage;
pub mod texture;
