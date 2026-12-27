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
use std::time::Duration;

use calyx_gen::catalog::{Catalog, DEFAULT_ROOT};
use calyx_gen::colab::Colab;
use calyx_gen::colab_prop;
use calyx_gen::concept::{concept, Studio};
use calyx_gen::doctor::doctor;
use calyx_gen::editor::CalyxCtl;
use calyx_gen::gpu::{self, Gpu};
use calyx_gen::image::Flux2Klein;
use calyx_gen::image_to_3d::Trellis2;
use calyx_gen::import::import;
use calyx_gen::mesh::Blender;
use calyx_gen::model::{model, Workshop};
use calyx_gen::motion::Kimodo;
use calyx_gen::music::music;
use calyx_gen::music_tool::AceStep;
use calyx_gen::person::{person, Casting, MakeHuman};
use calyx_gen::photo::photo;
use calyx_gen::pieces::pieces;
use calyx_gen::project::Project;
use calyx_gen::queue::{Queue, Worker};
use calyx_gen::recording::Booth;
use calyx_gen::sfx::sfx;
use calyx_gen::sky::sky;
use calyx_gen::sound_tool::MossSoundEffect;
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
    /// Makes concept images: one whole object on a plain background. For the
    /// project's `vibe.toml` it makes four style sheets to choose from.
    Concept {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// An image whose style to take, in place of the chosen style sheet.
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
    /// Makes sound effects and ambience, and a page to listen to them.
    Sfx {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files in the project's `asset_sources` folder.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Makes music that plays without an end, and a page to listen to it.
    Music {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files in the project's `asset_sources` folder.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Makes a prop from each asset's concept image, with real size, few
    /// triangles and baked textures.
    Model {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Blender, which works on the meshes; defaults to the newest one
        /// installed.
        #[arg(long)]
        blender: Option<PathBuf>,
        /// Asset files with a `[model]` table.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Makes walls, corners, openings, a floor and a ceiling that fit together,
    /// as prefabs with colliders.
    Pieces {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Blender, which makes the pieces; defaults to the newest one
        /// installed.
        #[arg(long)]
        blender: Option<PathBuf>,
        /// Asset files in the project's `asset_sources` folder.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Makes people from MakeHuman's bodies and clothes, who stand and walk as
    /// a sentence says.
    Person {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Blender, which puts them together; defaults to the newest one
        /// installed.
        #[arg(long)]
        blender: Option<PathBuf>,
        /// Asset files with a `[person]` table.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Adds what `model` and `person` made to the project, as prefabs with a
    /// collider.
    Import {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files with a `[model]` table.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Photographs assets beside the approved ones, in one scene in Calyx.
    Photo {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files of finished textures and imported props.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Makes approved assets on a rented Google Colab machine, one after another.
    Queue {
        #[command(subcommand)]
        command: QueueAction,
    },
}

#[derive(Subcommand)]
enum QueueAction {
    /// Adds assets whose concept image the developer approved, also while `run`
    /// works.
    Add {
        #[command(subcommand)]
        kind: AddAction,
    },
    /// Makes everything that waits, and gives the machine back 10 minutes after
    /// the last item.
    Run,
    /// Lists what is waiting, running, finished and failed.
    Status,
}

#[derive(Subcommand)]
enum AddAction {
    /// Props, each from the concept image its asset file chooses.
    Prop {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files with a `[model]` table.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
}

/// The GPUs that fit every kind of item, the fastest first.
const COLAB_GPUS: &[&str] = &["A100", "L4"];

fn queue_action(command: QueueAction, queue: &Queue) -> Result<(), String> {
    let mut out = std::io::stdout();
    match command {
        QueueAction::Add {
            kind: AddAction::Prop { project, assets },
        } => queue.add_props(&Project::open(&project)?, &assets, &mut out),
        QueueAction::Run => {
            let worker = Worker {
                machine: &Colab::installed(COLAB_GPUS)?,
                lock_file: gpu::lock_file("colab"),
                poll: Duration::from_secs(20),
                idle: Duration::from_secs(10 * 60),
            };
            queue.run(&worker, &mut out)
        }
        QueueAction::Status => queue.status(&mut out),
    }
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
        Action::Sfx { project, assets } => {
            let booth = Booth {
                project: &Project::open(&project)?,
                tool: &MossSoundEffect::installed(&catalog, &cli.tools)? as _,
                gpu: &Gpu::nvidia(),
                stages: &Stages::new(&cli.tools),
            };
            sfx(&booth, &assets, &mut out)
        }
        Action::Music { project, assets } => {
            let booth = Booth {
                project: &Project::open(&project)?,
                tool: &AceStep::installed(&catalog, &cli.tools)? as _,
                gpu: &Gpu::nvidia(),
                stages: &Stages::new(&cli.tools),
            };
            music(&booth, &assets, &mut out)
        }
        Action::Model {
            project,
            blender,
            assets,
        } => {
            let shop = Workshop {
                project: &Project::open(&project)?,
                tool: &Trellis2::installed(&catalog, &cli.tools)?,
                mesh: &Blender::find(blender)?,
                gpu: &Gpu::nvidia(),
                stages: &Stages::new(&cli.tools),
                colab: &colab_prop::info(&catalog)?,
            };
            model(&shop, &assets, &mut out)
        }
        Action::Pieces {
            project,
            blender,
            assets,
        } => pieces(
            &Project::open(&project)?,
            &Blender::find(blender)?,
            &assets,
            &mut out,
        ),
        Action::Person {
            project,
            blender,
            assets,
        } => {
            let blender = Blender::find(blender)?;
            let cast = Casting {
                project: &Project::open(&project)?,
                body: &MakeHuman::installed(&catalog, &cli.tools, blender)?,
                motion: &Kimodo::installed(&catalog, &cli.tools)?,
                lock_file: gpu::lock_file("motion"),
                stages: &Stages::new(&cli.tools),
            };
            person(&cast, &assets, &mut out)
        }
        Action::Import { project, assets } => import(&Project::open(&project)?, &assets, &mut out),
        Action::Photo { project, assets } => {
            let ctl = CalyxCtl::build(&project, &mut out)?;
            let project = Project::open(&project)?;
            photo(&project, &ctl, &Gpu::nvidia(), &assets, &mut out)
        }
        Action::Queue { command } => {
            let stages = Stages::new(&cli.tools);
            queue_action(command, &Queue::new(&cli.tools, &catalog, &stages))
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
