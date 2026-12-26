//! `calyx_gen`: generates game assets from words. Run it from anywhere in
//! the repository:
//!
//! ```text
//! cargo run --release -p calyx_gen -- doctor
//! cargo run --release -p calyx_gen -- concept --project sandbox sandbox/asset_sources/crate.toml
//! cargo run --release -p calyx_gen -- texture --project sandbox sandbox/asset_sources/planks.toml
//! cargo run --release -p calyx_gen -- sky --project sandbox sandbox/asset_sources/arctic.toml
//! ```

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use calyx_gen::catalog::{Catalog, DEFAULT_ROOT};
use calyx_gen::concept::{concept, Studio};
use calyx_gen::doctor::doctor;
use calyx_gen::gpu::Gpu;
use calyx_gen::image::Flux2Klein;
use calyx_gen::project::Project;
use calyx_gen::sky::sky;
use calyx_gen::stage::Stages;
use calyx_gen::texture::texture;
use clap::{Parser, Subcommand};

/// Generates game assets from words, on this PC and for any Calyx project.
#[derive(Parser)]
#[command(name = "calyx_gen")]
struct Cli {
    /// The folder of the tools, the models and the stored stages.
    #[arg(long, global = true, default_value = DEFAULT_ROOT)]
    tools: PathBuf,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Lists every tool and model, and installs the missing ones once you
    /// approve the downloads.
    Doctor,
    /// Makes concept images: one whole object on a plain background.
    Concept {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// An image the model sees beside every prompt.
        #[arg(short, long)]
        reference: Option<PathBuf>,
        /// Asset files in the project's `asset_sources` folder.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Makes tiling textures: color, height, normal, and occlusion, roughness
    /// and metalness in one image.
    Texture {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files in the project's `asset_sources` folder.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Makes skies: a panorama that lights a scene, and a light for its sun.
    Sky {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files in the project's `asset_sources` folder.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
}

fn run(cli: Cli) -> Result<(), String> {
    let catalog = Catalog::built_in();
    let mut out = std::io::stdout();
    let with_studio = |project: &Path, run: &mut dyn FnMut(&Studio) -> Result<(), String>| {
        run(&Studio {
            project: &Project::open(project)?,
            tool: &Flux2Klein::installed(&catalog, &cli.tools)?,
            gpu: &Gpu::nvidia(),
            stages: &Stages::new(&cli.tools),
        })
    };
    match cli.command {
        Action::Doctor => doctor(&catalog, &cli.tools, &mut std::io::stdin().lock(), &mut out),
        Action::Concept {
            project,
            reference,
            assets,
        } => with_studio(&project, &mut |studio| {
            concept(studio, &assets, reference.as_deref(), &mut out)
        }),
        Action::Texture { project, assets } => {
            with_studio(&project, &mut |studio| texture(studio, &assets, &mut out))
        }
        Action::Sky { project, assets } => {
            with_studio(&project, &mut |studio| sky(studio, &assets, &mut out))
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
