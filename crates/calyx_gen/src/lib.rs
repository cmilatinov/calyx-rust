//! Generates game assets from words on the developer's own PC, for any Calyx
//! project. [`doctor`] lists and installs the tools and models of the
//! [`catalog`], [`concept`] makes concept images from asset files, [`texture`]
//! tiling textures and [`sky`] skies. [`model`] turns a concept image into a
//! prop, and [`import`] adds that to the project as a prefab. [`photo`]
//! photographs the finished assets together in Calyx. A project's [`vibe`]
//! keeps them all in one style, and [`correct`] moves their textures toward it.
//!
//! Each kind of generator is a trait, so that a model can be swapped and the
//! tests can run without a GPU. Images are [`image::ImageTool`],
//! 3D objects [`image_to_3d::ImageTo3d`], and mesh work [`mesh::MeshTool`].

pub mod catalog;
pub mod concept;
pub mod correct;
pub mod doctor;
pub mod editor;
mod glb;
pub mod gpu;
pub mod hash;
pub mod image;
pub mod image_to_3d;
pub mod import;
mod material;
pub mod mesh;
pub mod model;
mod oklab;
pub mod photo;
pub mod plane;
pub mod project;
pub mod sky;
pub mod stage;
pub mod texture;
pub mod vibe;
