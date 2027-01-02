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

use calyx_authoring::tools;
use calyx_gen::build::build;
use calyx_gen::catalog::Catalog;
use calyx_gen::character::character;
use calyx_gen::clip::{motion, Animator};
use calyx_gen::colab::Colab;
use calyx_gen::colab_music;
use calyx_gen::colab_object;
use calyx_gen::colab_sound;
use calyx_gen::concept::{concept, Studio};
use calyx_gen::doctor::doctor;
use calyx_gen::editor::CalyxCtl;
use calyx_gen::gpu::{self, Gpu};
use calyx_gen::image::{Flux2Klein, Flux3Klein};
use calyx_gen::image_to_3d::TrellisCli;
use calyx_gen::import::import;
use calyx_gen::measure::{measure, Subject};
use calyx_gen::mesh::Blender;
use calyx_gen::model::{self, model, Workshop};
use calyx_gen::motion::{Kimodo, Recorder};
use calyx_gen::music::music;
use calyx_gen::music_tool::AceStep;
use calyx_gen::person::{person, Casting, MakeHuman};
use calyx_gen::photo::photo;
use calyx_gen::pieces::pieces;
use calyx_gen::project::Project;
use calyx_gen::queue::{Kind, Queue, Worker};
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
    #[arg(long, global = true, default_value_os_t = tools::default_folder())]
    tools: PathBuf,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Lists every tool and model, and installs the missing ones once you
    /// approve the downloads.
    Doctor {
        /// Installs also what only some assets need.
        #[arg(long)]
        all: bool,
    },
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
    /// Photographs a generated object straight from every side with rulers over
    /// it, to model a clean one from.
    Measure {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Blender, which takes the pictures; defaults to the newest one
        /// installed.
        #[arg(long)]
        blender: Option<PathBuf>,
        /// The object, a GLB; made from the concept image when left out.
        #[arg(long)]
        object: Option<PathBuf>,
        /// Degrees to turn it to the left as seen from above, so that it looks
        /// at the camera in `front.png`.
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        turn: f64,
        /// An asset file with a `[model]` table.
        asset: PathBuf,
    },
    /// Makes a prop with the Blender script beside each asset file, which has
    /// the same name and ends in `.py`.
    Build {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Blender, which runs the scripts; defaults to the newest one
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
    /// Makes animation clips for any rigged character, from a sentence, from key
    /// poses, or from both, with pictures, a film and what is wrong with them.
    Motion {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Blender, which moves the character; defaults to the newest one
        /// installed.
        #[arg(long)]
        blender: Option<PathBuf>,
        /// Asset files with a `[motion]` table.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Joins the clips that `motion` made of a character who stands and who walks, for
    /// `import`.
    Character {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Blender, which joins them; defaults to the newest one installed.
        #[arg(long)]
        blender: Option<PathBuf>,
        /// Asset files with a `[character]` table.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Adds what `model`, `build`, `person` and `character` made to the project, as prefabs with a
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
    /// Adds assets whose image, or whose description of a sound, the developer
    /// approved, also while `run` works.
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
    /// People, each from the concept image its asset file chooses.
    Person {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files with a `[body]` table.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Textures that `texture` made, enlarged to 2048 x 2048 with better maps.
    Texture {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files of finished textures.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Skies that `sky` made, with the real brightness of their sun.
    Sky {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files of finished skies.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Sound effects, each in as many takes as its asset file says.
    Sfx {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files as `sfx` takes them.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
    /// Music, each track in as many takes as its asset file says.
    Music {
        /// The game's folder, which has a `project.toml`.
        #[arg(long)]
        project: PathBuf,
        /// Asset files as `music` takes them, with a `bpm` and a `key`.
        #[arg(required = true)]
        assets: Vec<PathBuf>,
    },
}

/// The GPUs that fit every kind of item, in the order they are asked for. The T4 is the
/// slowest, and the one that Colab has when the others are taken.
const COLAB_GPUS: &[&str] = &["A100", "G4", "L4", "H100", "T4"];

fn queue_action(command: QueueAction, queue: &Queue) -> Result<(), String> {
    let mut out = std::io::stdout();
    match command {
        QueueAction::Add { kind } => {
            let (kind, project, assets) = match kind {
                AddAction::Prop { project, assets } => (Kind::Prop, project, assets),
                AddAction::Person { project, assets } => (Kind::Person, project, assets),
                AddAction::Texture { project, assets } => (Kind::Texture, project, assets),
                AddAction::Sky { project, assets } => (Kind::Sky, project, assets),
                AddAction::Sfx { project, assets } => (Kind::Sfx, project, assets),
                AddAction::Music { project, assets } => (Kind::Music, project, assets),
            };
            queue.add(kind, &Project::open(&project)?, &assets, &mut out)
        }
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
        let flux3 = Flux3Klein::installed(&catalog, &cli.tools);
        run(&Studio {
            project: &Project::open(project)?,
            tool: &Flux2Klein::installed(&catalog, &cli.tools)?,
            flux3: flux3.as_ref().map(|tool| tool as _).map_err(String::clone),
            gpu: &Gpu::of_this_pc(),
            stages: &Stages::new(&cli.tools),
        })
    };
    match cli.command {
        Action::Doctor { all } => {
            let mut input = std::io::stdin().lock();
            doctor(&catalog, &cli.tools, all, &mut input, &mut out)
        }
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
            let tool = MossSoundEffect::installed(&catalog, &cli.tools);
            let booth = Booth {
                project: &Project::open(&project)?,
                tool: tool.as_ref().map(|tool| tool as _).map_err(String::clone),
                gpu: &Gpu::of_this_pc(),
                stages: &Stages::new(&cli.tools),
            };
            sfx(&booth, &colab_sound::info(&catalog)?, &assets, &mut out)
        }
        Action::Music { project, assets } => {
            let tool = AceStep::installed(&catalog, &cli.tools);
            let booth = Booth {
                project: &Project::open(&project)?,
                tool: tool.as_ref().map(|tool| tool as _).map_err(String::clone),
                gpu: &Gpu::of_this_pc(),
                stages: &Stages::new(&cli.tools),
            };
            music(&booth, &colab_music::info(&catalog)?, &assets, &mut out)
        }
        Action::Model {
            project,
            blender,
            assets,
        } => {
            let pixal3d = TrellisCli::pixal3d(&catalog, &cli.tools);
            let shop = Workshop {
                project: &Project::open(&project)?,
                tool: &TrellisCli::trellis2(&catalog, &cli.tools)?,
                pixal3d: pixal3d
                    .as_ref()
                    .map(|tool| tool as _)
                    .map_err(String::clone),
                mesh: &Blender::find(blender, &cli.tools)?,
                gpu: &Gpu::of_this_pc(),
                stages: &Stages::new(&cli.tools),
                colab: &colab_object::info(&catalog, &colab_object::PROP)?,
            };
            model(&shop, &assets, &mut out)
        }
        Action::Measure {
            project,
            blender,
            object,
            turn,
            asset,
        } => {
            let project = Project::open(&project)?;
            let blender = Blender::find(blender, &cli.tools)?;
            let subject = match object {
                Some(object) => Subject { object, tilt: 0.0 },
                None => {
                    let pixal3d = TrellisCli::pixal3d(&catalog, &cli.tools);
                    let shop = Workshop {
                        project: &project,
                        tool: &TrellisCli::trellis2(&catalog, &cli.tools)?,
                        pixal3d: pixal3d
                            .as_ref()
                            .map(|tool| tool as _)
                            .map_err(String::clone),
                        mesh: &blender,
                        gpu: &Gpu::of_this_pc(),
                        stages: &Stages::new(&cli.tools),
                        colab: &colab_object::info(&catalog, &colab_object::PROP)?,
                    };
                    model::rough(&shop, &asset, &mut out)?
                }
            };
            measure(&project, &blender, &asset, &subject, turn, &mut out)
        }
        Action::Build {
            project,
            blender,
            assets,
        } => build(
            &Project::open(&project)?,
            &Blender::find(blender, &cli.tools)?,
            &assets,
            &mut out,
        ),
        Action::Pieces {
            project,
            blender,
            assets,
        } => pieces(
            &Project::open(&project)?,
            &Blender::find(blender, &cli.tools)?,
            &assets,
            &mut out,
        ),
        Action::Person {
            project,
            blender,
            assets,
        } => {
            let blender = Blender::find(blender, &cli.tools)?;
            let cast = Casting {
                project: &Project::open(&project)?,
                body: &MakeHuman::installed(&catalog, &cli.tools, blender)?,
                motion: Recorder {
                    tool: &Kimodo::installed(&catalog, &cli.tools)?,
                    lock_file: gpu::lock_file("motion"),
                    stages: &Stages::new(&cli.tools),
                },
            };
            person(&cast, &assets, &mut out)
        }
        Action::Motion {
            project,
            blender,
            assets,
        } => {
            let kimodo = Kimodo::installed(&catalog, &cli.tools);
            let stages = Stages::new(&cli.tools);
            let animator = Animator {
                project: &Project::open(&project)?,
                tool: &Blender::find(blender, &cli.tools)?,
                motion: match &kimodo {
                    Ok(tool) => Ok(Recorder {
                        tool,
                        lock_file: gpu::lock_file("motion"),
                        stages: &stages,
                    }),
                    Err(err) => Err(err.clone()),
                },
            };
            motion(&animator, &assets, &mut out)
        }
        Action::Character {
            project,
            blender,
            assets,
        } => character(
            &Project::open(&project)?,
            &Blender::find(blender, &cli.tools)?,
            &assets,
            &mut out,
        ),
        Action::Import { project, assets } => import(&Project::open(&project)?, &assets, &mut out),
        Action::Photo { project, assets } => {
            let ctl = CalyxCtl::build(&project, &mut out)?;
            let project = Project::open(&project)?;
            photo(&project, &ctl, &Gpu::of_this_pc(), &assets, &mut out)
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
