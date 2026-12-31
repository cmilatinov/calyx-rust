//! Generates game assets from words on the developer's own PC, for any Calyx
//! project. [`doctor`] lists and installs the tools and models of the
//! [`catalog`], [`concept`] makes concept images from asset files, [`texture`]
//! tiling textures and [`sky`] skies. [`model`] turns a concept image into a
//! prop, [`person`] makes people who stand and walk, and [`import`] adds both to the
//! project as prefabs. [`measure`] photographs a generated object with rulers
//! and [`build`] makes a prop from a Blender script instead. [`sfx`] makes
//! sound effects and [`music`] music tracks, both ready to play. [`clip`] makes
//! animation clips for any rigged character. [`pieces`]
//! makes walls, floors and ceilings that fit together. [`photo`] photographs the
//! finished assets together in Calyx. A project's [`vibe`] keeps them all in one
//! style, and [`correct`] moves their textures toward it. [`queue`] makes approved
//! assets on Google Colab, with models that do not fit on the PC.
//!
//! Each kind of generator is a trait, so that a model can be swapped and the
//! tests can run without a GPU. Images are [`image::ImageTool`],
//! 3D objects [`image_to_3d::ImageTo3d`], mesh work [`mesh::MeshTool`], people
//! [`person::BodyTool`], their motions [`motion::MotionTool`], clips [`clip::ClipTool`], sounds
//! [`sound_tool::SoundTool`] and music [`music_tool::MusicTool`]. The rented
//! machine is a [`colab::Machine`].

pub mod audio;
pub mod body;
pub mod build;
pub mod catalog;
pub mod character;
pub mod clip;
pub mod colab;
pub mod colab_music;
pub mod colab_object;
pub mod colab_skeleton;
pub mod colab_sky;
pub mod colab_sound;
pub mod colab_texture;
pub mod concept;
pub mod correct;
pub mod doctor;
pub mod editor;
pub mod figure;
mod glb;
pub mod gpu;
pub mod hash;
pub mod image;
pub mod image_to_3d;
pub mod import;
pub mod listen;
mod material;
pub mod measure;
pub mod mesh;
pub mod model;
pub mod motion;
pub mod music;
pub mod music_tool;
mod oklab;
pub mod person;
pub mod photo;
pub mod pieces;
pub mod plane;
pub mod project;
pub mod queue;
pub mod recording;
pub mod server;
pub mod sfx;
pub mod sky;
pub mod sound_tool;
pub mod stage;
mod takes;
mod tarball;
pub mod texture;
pub mod vibe;
