//! The `queue` command: makes approved assets on a rented machine, one after
//! another.
//!
//! Every item is a folder in the Calyx Tools folder, so `add` can run while
//! `run` works. An item holds a copy of what was approved:
//!
//! ```text
//! <tools>/queue/<number>/item.json    what to make and how far it is
//! <tools>/queue/<number>/image.png    the approved image, unless it is a sound or music
//! ```

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::Catalog;
use crate::colab::{Job, Machine};
use crate::colab_object::{self, Recipe, MACHINE, PERSON, PROP};
use crate::concept::copy_unchanged;
use crate::glb::Glb;
use crate::gpu::take_turn;
use crate::hash;
use crate::image::{Flux2Klein, Reference, ToolInfo};
use crate::model::{self, object_stage};
use crate::music::{self, MusicFile};
use crate::project::Project;
use crate::sfx::{self, SoundFile};
use crate::sky::{self, SkyFile};
use crate::stage::{Stage, Stages};
use crate::texture::{self, Origin, TextureFile};
use crate::{colab_music, colab_skeleton, colab_sky, colab_sound, colab_texture};

const ITEM: &str = "item.json";
const IMAGE: &str = "image.png";

/// How often an item is tried when its machine disappears.
const TRIES: u32 = 2;

/// Where the queue is and what it works with.
pub struct Queue<'a> {
    pub folder: PathBuf,
    pub catalog: &'a Catalog,
    pub stages: &'a Stages,
}

/// What `run` needs beside the queue.
pub struct Worker<'a> {
    pub machine: &'a dyn Machine,
    /// The file whose lock allows one `run` at a time.
    pub lock_file: PathBuf,
    /// How long to wait before looking again for a free machine or a new item.
    pub poll: Duration,
    /// How long to keep the machine after the last item.
    pub idle: Duration,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Prop,
    Person,
    Texture,
    Sky,
    Sfx,
    Music,
}

#[derive(Debug, Deserialize, Serialize)]
struct Item {
    /// The game's folder.
    project: PathBuf,
    asset: String,
    #[serde(flatten)]
    order: Order,
    state: State,
}

/// What to make, with a copy of all that was approved.
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Order {
    Prop(Figure),
    Person(Figure),
    Texture(Surface),
    Sky(Panorama),
    Sfx { sound: SoundFile },
    Music { track: MusicFile },
}

/// A prop or a person.
#[derive(Debug, Deserialize, Serialize)]
struct Figure {
    /// The approved image, without its place.
    image_sha256: String,
    seed: u32,
    /// How tall a person is, in meters.
    #[serde(default)]
    height: Option<f64>,
    /// Where the image came from, for the record.
    concept: Value,
}

#[derive(Debug, Deserialize, Serialize)]
struct Surface {
    /// The approved picture, without its place.
    image_sha256: String,
    texture: TextureFile,
    /// What the picture was made from and with, for the record.
    request: Value,
    picture_tool: ToolInfo,
}

#[derive(Debug, Deserialize, Serialize)]
struct Panorama {
    /// The approved picture, without its place.
    image_sha256: String,
    sky: SkyFile,
    /// What the picture was made from and with, for the record.
    request: Value,
    picture_tool: ToolInfo,
}

impl Order {
    fn kind(&self) -> Kind {
        match self {
            Self::Prop(_) => Kind::Prop,
            Self::Person(_) => Kind::Person,
            Self::Texture(_) => Kind::Texture,
            Self::Sky(_) => Kind::Sky,
            Self::Sfx { .. } => Kind::Sfx,
            Self::Music { .. } => Kind::Music,
        }
    }
}

/// An item to add, with its image.
struct New {
    asset: String,
    image: Option<Reference>,
    order: Order,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Waiting,
    Running,
    /// With the units it used, when they are known.
    Finished(Option<f64>),
    Failed {
        reason: String,
        /// What it used, when it is known.
        units: Option<f64>,
    },
}

/// A result's `colab-record.json`.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    #[serde(flatten)]
    tool: &'a crate::image::ToolInfo,
    seed: u32,
    /// The Colab units it used.
    units: Option<f64>,
    concept: &'a Value,
}

/// What one item's jobs share.
struct Bench<'a> {
    worker: &'a Worker<'a>,
    rented: &'a mut Option<Rented>,
    kind: Kind,
    /// What the item used, also when it fails.
    units: Option<f64>,
}

/// The rented machine while it runs, with the kinds it is set up for.
struct Rented {
    since: Instant,
    /// How many units it uses in an hour, once Colab said so.
    per_hour: Option<f64>,
    /// Whether another session of the account was seen, whose units are in there too.
    shared: bool,
    set_up: Vec<Kind>,
}

impl Queue<'_> {
    pub fn new<'a>(tools: &Path, catalog: &'a Catalog, stages: &'a Stages) -> Queue<'a> {
        Queue {
            folder: tools.join("queue"),
            catalog,
            stages,
        }
    }

    /// Adds what the developer approved of `assets` to the end: the image, or the
    /// description of a sound or track. An asset that waits already, or that failed, is replaced.
    pub fn add(
        &self,
        kind: Kind,
        project: &Project,
        assets: &[PathBuf],
        out: &mut dyn Write,
    ) -> Result<(), String> {
        // A mistake in any file shows before the first one is added.
        let approved = assets
            .iter()
            .map(|path| self.approved(kind, project, path))
            .collect::<Result<Vec<_>, _>>()?;
        let old = self.items()?;
        // A new batch starts with an empty list.
        let new_batch = !old
            .iter()
            .any(|(_, item)| matches!(item.state, State::Waiting | State::Running));
        for (place, item) in &old {
            let again = item.order.kind() == kind
                && item.project == project.folder()
                && approved.iter().any(|new| new.asset == item.asset);
            let done = matches!(item.state, State::Finished(_));
            if item.state != State::Running && (again || new_batch && done) {
                remove(place)?;
            }
        }
        for new in approved {
            let place = self.new_place()?;
            if let Some(image) = &new.image {
                copy_unchanged(image, &place).and_then(|copy| {
                    std::fs::rename(copy, place.join(IMAGE)).map_err(|err| err.to_string())
                })?;
            }
            let item = Item {
                project: project.folder().to_path_buf(),
                asset: new.asset,
                order: new.order,
                state: State::Waiting,
            };
            item.write(&place)?;
            let _ = writeln!(out, "Added {} as {}", item.asset, number(&place));
        }
        Ok(())
    }

    /// What the asset file at `path` asks for.
    fn approved(&self, kind: Kind, project: &Project, path: &Path) -> Result<New, String> {
        if let Kind::Prop | Kind::Person = kind {
            let is_person = kind == Kind::Person;
            let approved = model::approved(project, path, is_person)?;
            let figure = Figure {
                image_sha256: approved.image.sha256.clone(),
                seed: approved.seed,
                height: approved.height,
                concept: approved.concept,
            };
            return Ok(New {
                asset: approved.name,
                image: Some(approved.image),
                order: match is_person {
                    true => Order::Person(figure),
                    false => Order::Prop(figure),
                },
            });
        }
        if kind == Kind::Sfx {
            let (asset, sound) = project.asset::<SoundFile>(path)?;
            sound
                .request(1, colab_sound::LONGEST_SECONDS)
                .map_err(|err| format!("{}: {err}", path.display()))?;
            return Ok(New {
                asset,
                image: None,
                order: Order::Sfx { sound },
            });
        }
        if kind == Kind::Music {
            let (asset, track) = project.asset::<MusicFile>(path)?;
            track
                .full_request(1)
                .map_err(|err| format!("{}: {err}", path.display()))?;
            return Ok(New {
                asset,
                image: None,
                order: Order::Music { track },
            });
        }
        let picture_tool = Flux2Klein::pinned(self.catalog)?;
        if kind == Kind::Sky {
            let approved = sky::approved(project, self.stages, &picture_tool, path)?;
            return Ok(New {
                asset: approved.name,
                order: Order::Sky(Panorama {
                    image_sha256: approved.picture.sha256.clone(),
                    sky: approved.asset,
                    request: approved.request,
                    picture_tool,
                }),
                image: Some(approved.picture),
            });
        }
        let approved = texture::approved(project, self.stages, &picture_tool, path)?;
        Ok(New {
            asset: approved.name,
            order: Order::Texture(Surface {
                image_sha256: approved.picture.sha256.clone(),
                texture: approved.asset,
                request: approved.request,
                picture_tool,
            }),
            image: Some(approved.picture),
        })
    }

    /// Lists every item and how far it is.
    pub fn status(&self, out: &mut dyn Write) -> Result<(), String> {
        let items = self.items()?;
        if items.is_empty() {
            let _ = writeln!(out, "The queue is empty");
        }
        for (place, item) in &items {
            let state = match &item.state {
                State::Waiting => "waiting".to_string(),
                State::Running => "running".to_string(),
                State::Finished(units) => format!("finished, {}", used(*units)),
                State::Failed { reason, units } => format!("failed, {}: {reason}", used(*units)),
            };
            let _ = writeln!(out, "{} {}: {state}", number(place), item.asset);
        }
        Ok(())
    }

    /// Makes every waiting item, also those added meanwhile, and gives the
    /// machine back at the end.
    pub fn run(&self, worker: &Worker, out: &mut dyn Write) -> Result<(), String> {
        let _turn = take_turn(&worker.lock_file, worker.poll, out)?;
        // Nobody else runs, so these are left from a run that was killed.
        for (place, mut item) in self.items()? {
            if item.state == State::Running {
                item.set(State::Waiting, &place)?;
            }
        }
        if worker.machine.is_running()? {
            let _ = writeln!(out, "Stopping the Colab machine that an earlier run left");
            worker.machine.stop()?;
        }
        let mut rented = None;
        let result = self.work(worker, &mut rented, out);
        if let Some(mut rented) = rented {
            let units = rented.spent(worker, rented.since, out);
            until_it_answers(worker, out, || {
                // Colab may have ended it by itself.
                if worker.machine.is_running()? {
                    worker.machine.stop()?;
                }
                Ok(())
            });
            let _ = writeln!(
                out,
                "Stopped the Colab machine, {} with setup and waiting",
                used(units)
            );
        }
        result
    }

    fn work(
        &self,
        worker: &Worker,
        rented: &mut Option<Rented>,
        out: &mut dyn Write,
    ) -> Result<(), String> {
        let mut idle: Option<Instant> = None;
        loop {
            let next = self.items()?.into_iter();
            let next = next
                .into_iter()
                .find(|(_, item)| item.state == State::Waiting);
            if let Some((place, item)) = next {
                idle = None;
                self.make(worker, rented, &place, item, out)?;
                continue;
            }
            if rented.is_none() {
                return Ok(());
            }
            let since = *idle.get_or_insert_with(|| {
                let minutes = worker.idle.as_secs() / 60;
                let _ = writeln!(
                    out,
                    "Nothing is waiting. Looking for new items for {minutes} min"
                );
                Instant::now()
            });
            if since.elapsed() >= worker.idle {
                return Ok(());
            }
            std::thread::sleep(worker.poll);
        }
    }

    /// Makes one item. An error stops the queue, and a failed item does not.
    fn make(
        &self,
        worker: &Worker,
        rented: &mut Option<Rented>,
        place: &Path,
        mut item: Item,
        out: &mut dyn Write,
    ) -> Result<(), String> {
        let _ = writeln!(out, "{}:", item.asset);
        item.set(State::Running, place)?;
        let mut bench = Bench {
            worker,
            rented,
            kind: item.order.kind(),
            units: Some(0.0),
        };
        let made = self.result(&mut bench, place, &item, out);
        let units = bench.units;
        match made {
            Ok(file) => {
                let _ = writeln!(out, "  finished, {}: {}", used(units), file.display());
                item.set(State::Finished(units), place)
            }
            Err(reason) => {
                let _ = writeln!(out, "  failed, {}: {reason}", used(units));
                item.set(State::Failed { reason, units }, place)
            }
        }
    }

    /// Makes `item` and writes it to the project. Returns the file to look at.
    fn result(
        &self,
        bench: &mut Bench,
        place: &Path,
        item: &Item,
        out: &mut dyn Write,
    ) -> Result<PathBuf, String> {
        let image = |sha256: &str| Reference {
            path: place.join(IMAGE),
            sha256: sha256.to_string(),
        };
        match &item.order {
            Order::Prop(prop) => {
                let image = image(&prop.image_sha256);
                let object = self.object(bench, &PROP, &image, prop.seed, out)?;
                let tool = colab_object::info(self.catalog, &PROP)?;
                self.deliver_figure(item, prop, &tool, &object, bench.units)
            }
            Order::Person(person) => {
                let image = image(&person.image_sha256);
                let object = self.object(bench, &PERSON, &image, person.seed, out)?;
                let skeleton = colab_skeleton::info(self.catalog)?;
                let decides = (hash::of_file(&object)?, person.seed, skeleton.versions());
                let stage = self.stages.stage("skeleton", &decides);
                let made = self.on_machine(bench, &stage, out, |folder| {
                    let skinned = folder.join(model::GENERATED);
                    Ok(colab_skeleton::job(&object, person.seed, &skinned))
                })?;
                let mut tool = colab_object::info(self.catalog, &PERSON)?;
                tool.parts.extend(skeleton.parts);
                let skinned = made.join(model::GENERATED);
                self.deliver_figure(item, person, &tool, &skinned, bench.units)
            }
            Order::Texture(surface) => {
                let picture = image(&surface.image_sha256);
                let tool = colab_texture::info(self.catalog)?;
                let decides = (&picture, &tool.arguments, tool.versions());
                let stage = self.stages.stage("texture-maps", &decides);
                let maps = self.on_machine(bench, &stage, out, |folder| {
                    Ok(colab_texture::job(&picture.path, folder))
                })?;
                let origin = Origin {
                    tool: &tool,
                    picture_tool: Some(&surface.picture_tool),
                    units: bench.units,
                    request: &surface.request,
                };
                let project = Project::open(&item.project)?;
                texture::finish(&project, &item.asset, &surface.texture, &origin, &maps)
            }
            Order::Sky(panorama) => {
                let picture = image(&panorama.image_sha256);
                let tool = colab_sky::info(self.catalog)?;
                let sky = &panorama.sky;
                let decides = (&picture, sky, tool.versions());
                let stage = self.stages.stage("sky-light", &decides);
                let made = self.on_machine(bench, &stage, out, |folder| {
                    let level = folder.join("panorama.png");
                    sky::write_level(&picture.path, sky, &level)?;
                    let light = folder.join(sky::LIGHT);
                    Ok(colab_sky::job(&level, &sky.description, sky.seed, &light))
                })?;
                let origin = Origin {
                    tool: &tool,
                    picture_tool: Some(&panorama.picture_tool),
                    units: bench.units,
                    request: &panorama.request,
                };
                let project = Project::open(&item.project)?;
                sky::finish(
                    &project,
                    &item.asset,
                    &picture.path,
                    sky,
                    &origin,
                    &made,
                    out,
                )
            }
            Order::Sfx { sound } => {
                let tool = colab_sound::info(self.catalog)?;
                for number in 1..=sound.takes.get() {
                    let request = sound.request(number, colab_sound::LONGEST_SECONDS)?;
                    let stage = sfx::sound_stage(self.stages, &tool, &request);
                    self.on_machine(bench, &stage, out, |folder| {
                        Ok(colab_sound::job(&request, &folder.join(sfx::SOUND)))
                    })?;
                }
                let takes = sfx::stored_takes(self.stages, &tool, sound)?;
                let project = Project::open(&item.project)?;
                let (asset, units) = (&item.asset, bench.units);
                sfx::write_takes(&project, asset, sound, &tool, units, takes, out)
            }
            Order::Music { track } => {
                let tool = colab_music::info(self.catalog)?;
                for number in 1..=track.takes.get() {
                    let request = track.full_request(number)?;
                    let stage = music::music_stage(self.stages, &tool, &request);
                    self.on_machine(bench, &stage, out, |folder| {
                        Ok(colab_music::job(&request, &folder.join(music::MUSIC)))
                    })?;
                }
                let takes = music::stored_takes(self.stages, &tool, track)?;
                let project = Project::open(&item.project)?;
                let (asset, units) = (&item.asset, bench.units);
                music::write_takes(&project, asset, track, &tool, units, takes, out)
            }
        }
    }

    /// The object in `image`, made now unless an earlier run made it.
    fn object(
        &self,
        bench: &mut Bench,
        recipe: &Recipe,
        image: &Reference,
        seed: u32,
        out: &mut dyn Write,
    ) -> Result<PathBuf, String> {
        let info = colab_object::info(self.catalog, recipe)?;
        let stage = object_stage(self.stages, &info, image, seed);
        let folder = self.on_machine(bench, &stage, out, |folder| {
            let object = folder.join(model::GENERATED);
            colab_object::job(self.catalog, recipe, &image.path, seed, &object)
        })?;
        Ok(folder.join(model::GENERATED))
    }

    /// The folder of `stage`, which `job` fills on the machine unless an earlier run did.
    fn on_machine(
        &self,
        bench: &mut Bench,
        stage: &Stage,
        out: &mut dyn Write,
        job: impl Fn(&Path) -> Result<Job, String>,
    ) -> Result<PathBuf, String> {
        if let Some(folder) = stage.finished() {
            return Ok(folder);
        }
        let worker = bench.worker;
        let mut attempt = 1;
        loop {
            let ready = self.set_up(worker, bench.rented, bench.kind, out);
            let started = ready.is_ok().then(Instant::now);
            let made = ready.and_then(|()| stage.run(|folder| worker.machine.run(&job(folder)?)));
            if let (Some(rented), Some(started)) = (bench.rented.as_mut(), started) {
                let used = rented.spent(worker, started, out);
                bench.units = bench.units.zip(used).map(|(sum, used)| sum + used);
            }
            // Without an answer the machine may run and use units, so it counts as
            // gone only once Colab says so.
            let is_running =
                made.is_ok() || until_it_answers(worker, out, || worker.machine.is_running());
            let reason = match made {
                Ok(folder) => return Ok(folder),
                Err(reason) => reason,
            };
            if is_running {
                return Err(reason);
            }
            *bench.rented = None;
            if attempt == TRIES {
                return Err(reason);
            }
            attempt += 1;
            let _ = writeln!(
                out,
                "  the Colab machine is gone, trying again on a new one"
            );
        }
    }

    /// Rents the machine unless it runs, and prepares it for items of `kind`.
    fn set_up(
        &self,
        worker: &Worker,
        rented: &mut Option<Rented>,
        kind: Kind,
        out: &mut dyn Write,
    ) -> Result<(), String> {
        if rented.is_none() {
            let mut said = String::new();
            loop {
                let reason = match worker.machine.start() {
                    Ok(Some(gpu)) => {
                        let _ = writeln!(out, "  rented a machine with a {gpu}");
                        break;
                    }
                    Ok(None) => "Colab gives no GPU now. Asking again until there is one. It \
                                 allows one at a time, so another session of yours may have it"
                        .to_string(),
                    // It may have started although the answer was lost.
                    Err(_) if until_it_answers(worker, out, || worker.machine.is_running()) => {
                        break
                    }
                    Err(reason) => {
                        format!("Colab could not be asked for a machine. Trying again. {reason}")
                    }
                };
                if reason != said {
                    let _ = writeln!(out, "  {reason}");
                    said = reason;
                }
                std::thread::sleep(worker.poll);
            }
            *rented = Some(Rented {
                since: Instant::now(),
                per_hour: None,
                shared: false,
                set_up: Vec::new(),
            });
        }
        let rented = rented.as_mut().expect("it was just rented");
        if !rented.set_up.contains(&kind) {
            // Afterwards the machine may be gone, and Colab says 0 then.
            rented.ask_speed(worker, out);
            let started = Instant::now();
            let mut jobs = self.setup_jobs(kind)?.into_iter();
            let done = jobs.try_for_each(|job| worker.machine.run(&job));
            let units = used(rented.spent(worker, started, out));
            let what = if done.is_ok() { "set" } else { "could not set" };
            let _ = writeln!(out, "  {what} the machine up, {units}");
            done?;
            rented.set_up.push(kind);
        }
        Ok(())
    }

    /// What the machine needs for items of `kind`.
    fn setup_jobs(&self, kind: Kind) -> Result<Vec<Job>, String> {
        Ok(match kind {
            Kind::Prop => vec![colab_object::setup(self.catalog, &PROP)?],
            Kind::Person => vec![
                colab_object::setup(self.catalog, &PERSON)?,
                colab_skeleton::setup(self.catalog)?,
            ],
            Kind::Texture => vec![colab_texture::setup(self.catalog)?],
            Kind::Sky => vec![colab_sky::setup(self.catalog)?],
            Kind::Sfx => vec![colab_sound::setup(self.catalog)?],
            Kind::Music => vec![colab_music::setup(self.catalog)?],
        })
    }

    /// Writes the `object` of a prop or person and its record to the asset's output
    /// folder.
    fn deliver_figure(
        &self,
        item: &Item,
        figure: &Figure,
        tool: &ToolInfo,
        object: &Path,
        units: Option<f64>,
    ) -> Result<PathBuf, String> {
        let folder = Project::open(&item.project)?.output(&item.asset)?;
        let leaf = item.asset.rsplit('/').next().unwrap_or(&item.asset);
        let file = folder.join(format!("{leaf}_colab.glb"));
        let record = Record {
            asset: &item.asset,
            tool,
            seed: figure.seed,
            units,
            concept: &figure.concept,
        };
        let record = serde_json::to_string_pretty(&record).expect("records serialize");
        let mut made = std::fs::read(object)
            .map_err(|err| format!("cannot read {}: {err}", object.display()))?;
        if let Some(height) = figure.height {
            let mut person = Glb::read(&made)?;
            person.stand(height)?;
            made = person.write();
        }
        std::fs::write(&file, made)
            .and_then(|()| std::fs::write(folder.join("colab-record.json"), record))
            .map_err(|err| format!("cannot write {}: {err}", file.display()))?;
        Ok(file)
    }

    /// The items in the order they were added.
    fn items(&self) -> Result<Vec<(PathBuf, Item)>, String> {
        let mut items = Vec::new();
        for place in self.places()? {
            // A folder without one is being filled by `add`, or was just removed.
            let Ok(text) = std::fs::read(place.join(ITEM)) else {
                continue;
            };
            let item = serde_json::from_slice(&text)
                .map_err(|err| format!("cannot read {}: {err}", place.join(ITEM).display()))?;
            items.push((place, item));
        }
        Ok(items)
    }

    fn places(&self) -> Result<Vec<PathBuf>, String> {
        let failed = |err| format!("cannot read {}: {err}", self.folder.display());
        std::fs::create_dir_all(&self.folder).map_err(failed)?;
        let mut places = std::fs::read_dir(&self.folder)
            .map_err(failed)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(failed)?;
        places.sort();
        Ok(places)
    }

    /// An empty folder after all others.
    fn new_place(&self) -> Result<PathBuf, String> {
        let last = self
            .places()?
            .last()
            .and_then(|place| number(place).parse().ok());
        let mut next: u32 = last.unwrap_or(0) + 1;
        loop {
            let place = self.folder.join(format!("{next:06}"));
            match std::fs::create_dir(&place) {
                Ok(()) => return Ok(place),
                // Another `add` took it.
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => next += 1,
                Err(err) => return Err(format!("cannot create {}: {err}", place.display())),
            }
        }
    }
}

impl Rented {
    /// Asks how many units Colab takes in an hour now, for all sessions of the account.
    fn ask_speed(&mut self, worker: &Worker, out: &mut dyn Write) {
        let Ok(units) = worker.machine.units() else {
            return;
        };
        if units.per_hour > 0.0 {
            self.per_hour = Some(units.per_hour);
            if units.sessions > 1 && !self.shared {
                self.shared = true;
                let _ = writeln!(
                    out,
                    "  another Colab session of yours runs too, so the units include it"
                );
            }
        }
    }

    /// The units used since `start`.
    fn spent(&mut self, worker: &Worker, start: Instant, out: &mut dyn Write) -> Option<f64> {
        let hours = start.elapsed().as_secs_f64() / 3600.0;
        self.ask_speed(worker, out);
        Some((self.per_hour? * hours * 100.0).round() / 100.0)
    }
}

impl Item {
    fn set(&mut self, state: State, place: &Path) -> Result<(), String> {
        self.state = state;
        self.write(place)
    }

    /// Replaces the file at once, since another process may read it.
    fn write(&self, place: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).expect("items serialize");
        let new = place.join("item.new");
        std::fs::write(&new, text)
            .and_then(|()| std::fs::rename(&new, place.join(ITEM)))
            .map_err(|err| format!("cannot write {}: {err}", place.join(ITEM).display()))
    }
}

fn number(place: &Path) -> String {
    let name = place.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn remove(place: &Path) -> Result<(), String> {
    std::fs::remove_dir_all(place)
        .map_err(|err| format!("cannot remove {}: {err}", place.display()))
}

/// Asks Colab with `ask` until there is an answer, as after a network outage. A
/// machine that runs meanwhile must not be forgotten.
fn until_it_answers<T>(
    worker: &Worker,
    out: &mut dyn Write,
    ask: impl Fn() -> Result<T, String>,
) -> T {
    let mut said = false;
    loop {
        match ask() {
            Ok(answer) => return answer,
            Err(_) if said => {}
            Err(err) => {
                let _ = writeln!(
                    out,
                    "  Colab does not answer, and its machine may still use units. Asking \
                     again until it does: {err}"
                );
                said = true;
            }
        }
        std::thread::sleep(worker.poll);
    }
}

fn used(units: Option<f64>) -> String {
    match units {
        Some(units) => format!("{units:.2} units"),
        None => "unknown units".to_string(),
    }
}

/// Makes one job for the machine from the parts of a script and its settings,
/// which the script reads as `JOB`. What every script uses comes first.
pub(crate) fn script(settings: &Value, parts: &[&str]) -> String {
    // The text of a JSON string is a Python string too.
    let settings = Value::String(settings.to_string()).to_string();
    format!(
        "import json\nJOB = json.loads({settings})\n{MACHINE}\n{}",
        parts.join("\n")
    )
}

/// A job without files, which prepares the machine.
pub(crate) fn setup_job(script: String) -> Job {
    Job {
        script,
        inputs: Vec::new(),
        outputs: Vec::new(),
    }
}
