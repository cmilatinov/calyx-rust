//! The textures a scene's HUD paints its image widgets with.
//!
//! An image widget names a texture with a key, `ui::image(key)`. The key
//! is a texture asset's canonical name, its path under an asset root without
//! the extension (`engine/textures/red`), or its asset id. [`HudTextures`] loads the
//! asset in the background the first time a key is painted, registers a
//! premultiplied-alpha copy of it with the egui renderer once, and paints the
//! same egui texture every frame after. egui blends texture colors as
//! premultiplied alpha while a texture asset holds straight alpha, so the copy
//! keeps a transparent texel that stores white from painting white. A key
//! that names no texture paints the built-in missing texture and logs one
//! warning.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use egui::epaint;
use egui_wgpu::wgpu;
use uuid::Uuid;

use crate::assets::texture::Texture;
use crate::assets::{AssetRegistry, BackgroundLoad};
use crate::utils::TypeUuid;

/// How many HUD frames a texture stays registered after the last frame that
/// painted it. A card that leaves the hand and comes back within this many
/// frames is not uploaded again.
pub(crate) const EVICT_AFTER_FRAMES: u64 = 600;

/// Registers texture views with the egui renderer that paints the HUD, and
/// frees them.
pub(crate) trait HudTextureBackend: Send + Sync {
    /// Registers `view`, an `Rgba8UnormSrgb` view, and returns the egui id
    /// that paints it.
    fn register(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) -> egui::TextureId;
    /// Frees a texture [`HudTextureBackend::register`] returned.
    fn free(&mut self, id: egui::TextureId);
}

/// The egui-wgpu renderer of the window or offscreen pass that paints the HUD.
pub(crate) struct RendererTextures(pub Arc<epaint::mutex::RwLock<egui_wgpu::Renderer>>);

impl HudTextureBackend for RendererTextures {
    fn register(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) -> egui::TextureId {
        self.0.write().register_native_texture_with_sampler_options(
            device,
            view,
            wgpu::SamplerDescriptor {
                label: Some("hud_image"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            },
        )
    }

    fn free(&mut self, id: egui::TextureId) {
        self.0.write().free_texture(&id);
    }
}

/// Why a HUD image key paints the missing texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MissingHudImage {
    /// No asset has the key as its name or id.
    NotFound,
    /// The key names an asset that is not a texture.
    NotATexture,
    /// The texture failed to load.
    LoadFailed(String),
    /// The texture is not a single 2D image with 8-bit color channels, the
    /// only kind egui samples.
    UnsupportedFormat,
}

impl fmt::Display for MissingHudImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("no asset has this name or id"),
            Self::NotATexture => f.write_str("the asset is not a texture"),
            Self::LoadFailed(error) => write!(f, "the texture failed to load: {error}"),
            Self::UnsupportedFormat => {
                f.write_str("the texture is not a 2D image with 8-bit color channels")
            }
        }
    }
}

/// The texture asset `key` names: the asset whose canonical name is `key`,
/// or whose id `key` spells.
pub(crate) fn resolve_image_key(
    assets: &AssetRegistry,
    key: &str,
) -> Result<Uuid, MissingHudImage> {
    let id = Uuid::parse_str(key)
        .ok()
        .filter(|id| {
            let registered = assets.asset_meta_from_id(*id).is_some();
            if !registered {
                assets.report_missing_asset(*id);
            }
            registered
        })
        .or_else(|| assets.asset_id(key))
        .ok_or(MissingHudImage::NotFound)?;
    let meta = assets
        .asset_meta_from_id(id)
        .ok_or(MissingHudImage::NotFound)?;
    if meta.type_uuid != Texture::type_uuid() {
        return Err(MissingHudImage::NotATexture);
    }
    Ok(id)
}

/// Whether egui can sample `texture`: a single 2D image with 8-bit channels.
fn egui_samples(texture: &Texture) -> bool {
    texture.is_2d() && texture.srgb_view.is_some()
}

/// Registers with `backend` the premultiplied copy of `texture` egui paints,
/// and returns the copy, which must outlive the registration, with its id.
fn register(
    backend: &mut dyn HudTextureBackend,
    assets: &AssetRegistry,
    device: &wgpu::Device,
    texture: &Texture,
) -> Result<(wgpu::Texture, egui::TextureId), MissingHudImage> {
    if !egui_samples(texture) {
        return Err(MissingHudImage::UnsupportedFormat);
    }
    let copy = texture
        .premultiplied_srgb_copy(&assets.registries())
        .map_err(|error| MissingHudImage::LoadFailed(error.to_string()))?;
    let view = copy.create_view(&wgpu::TextureViewDescriptor::default());
    let id = backend.register(device, &view);
    Ok((copy, id))
}

/// What a key paints.
enum Slot {
    /// The asset `id` is loading in the background; the image paints nothing.
    Loading(Uuid),
    /// The texture's premultiplied copy, kept here while the HUD paints it, is
    /// registered with the renderer as `id`. Without a renderer there is no
    /// copy, and `id` is egui's default texture.
    Ready {
        _copy: Option<wgpu::Texture>,
        id: egui::TextureId,
    },
    /// The key paints the missing texture.
    Missing,
}

struct Entry {
    slot: Slot,
    last_used: u64,
}

/// The texture a key that names no texture paints.
struct Fallback {
    _copy: Option<wgpu::Texture>,
    id: egui::TextureId,
    /// Whether `id` is registered with the backend, rather than egui's
    /// default texture.
    registered: bool,
}

/// The texture a HUD image key paints in this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HudImage {
    /// Paint the image with this texture.
    Texture(egui::TextureId),
    /// The texture is still loading: skip the image this frame.
    Loading,
}

/// The HUD's image textures, keyed by image key. See the module docs.
#[derive(Default)]
pub(crate) struct HudTextures {
    backend: Option<Box<dyn HudTextureBackend>>,
    entries: HashMap<String, Entry>,
    /// The built-in missing texture, registered the first time a key misses.
    fallback: Option<Fallback>,
    /// The keys a warning was logged for since the asset files last changed.
    warned: HashSet<String>,
    frame: u64,
    /// The registry's meta epoch and source change count the entries were
    /// resolved under.
    epoch: Option<(u64, u64)>,
}

impl HudTextures {
    /// Whether a renderer is set to register textures with.
    pub(crate) fn has_backend(&self) -> bool {
        self.backend.is_some()
    }

    /// Registers textures with `backend` from now on, freeing what the
    /// previous backend holds.
    pub(crate) fn set_backend(&mut self, backend: Box<dyn HudTextureBackend>) {
        self.clear();
        self.backend = Some(backend);
    }

    /// Starts a HUD frame: drops every texture when the asset files changed,
    /// so an edited texture is registered again, and frees those no frame
    /// painted for [`EVICT_AFTER_FRAMES`] frames.
    pub(crate) fn begin_frame(&mut self, assets: &AssetRegistry) {
        self.frame += 1;
        let epoch = (assets.meta_epoch(), assets.source_change_count());
        if self.epoch.is_some_and(|previous| previous != epoch) {
            self.clear_entries();
            self.warned.clear();
        }
        self.epoch = Some(epoch);
        let frame = self.frame;
        let backend = &mut self.backend;
        self.entries.retain(|_, entry| {
            let keep = entry.last_used + EVICT_AFTER_FRAMES >= frame;
            if !keep {
                free_slot(backend, &entry.slot);
            }
            keep
        });
    }

    /// The texture `key` paints in this frame, loading and registering it
    /// the first time.
    pub(crate) fn image(
        &mut self,
        assets: &AssetRegistry,
        device: &wgpu::Device,
        key: &str,
    ) -> HudImage {
        let frame = self.frame;
        let entry = self.entries.entry(key.to_owned()).or_insert_with(|| {
            let slot = match resolve_image_key(assets, key) {
                Ok(id) => Slot::Loading(id),
                Err(reason) => {
                    warn_once(&mut self.warned, key, &reason);
                    Slot::Missing
                }
            };
            Entry {
                slot,
                last_used: frame,
            }
        });
        entry.last_used = frame;
        if let Slot::Loading(id) = entry.slot {
            entry.slot = match assets.load_by_id_in_background::<Texture>(id) {
                BackgroundLoad::Loading => return HudImage::Loading,
                BackgroundLoad::Failed(error) => {
                    warn_once(
                        &mut self.warned,
                        key,
                        &MissingHudImage::LoadFailed(error.to_string()),
                    );
                    Slot::Missing
                }
                BackgroundLoad::Loaded(texture) => {
                    let asset = texture.read();
                    let registered = match &mut self.backend {
                        Some(backend) => register(backend.as_mut(), assets, device, &asset)
                            .map(|(copy, id)| (Some(copy), id)),
                        None if egui_samples(&asset) => Ok((None, egui::TextureId::default())),
                        None => Err(MissingHudImage::UnsupportedFormat),
                    };
                    match registered {
                        Ok((copy, id)) => Slot::Ready { _copy: copy, id },
                        Err(reason) => {
                            warn_once(&mut self.warned, key, &reason);
                            Slot::Missing
                        }
                    }
                }
            };
        }
        match entry.slot {
            Slot::Ready { id, .. } => HudImage::Texture(id),
            Slot::Missing => HudImage::Texture(self.fallback(assets, device)),
            Slot::Loading(_) => HudImage::Loading,
        }
    }

    /// How many keys hold a registered texture.
    #[cfg(test)]
    pub(crate) fn registered_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| matches!(entry.slot, Slot::Ready { .. }))
            .count()
    }

    /// The keys a warning was logged for.
    #[cfg(test)]
    pub(crate) fn warned_keys(&self) -> &HashSet<String> {
        &self.warned
    }

    /// The built-in missing texture, registered once.
    fn fallback(&mut self, assets: &AssetRegistry, device: &wgpu::Device) -> egui::TextureId {
        if let Some(fallback) = &self.fallback {
            return fallback.id;
        }
        let texture = assets
            .missing_texture()
            .map_err(|error| log::warn!("The HUD's missing texture failed to load: {error}"))
            .ok();
        let registered = texture.as_ref().and_then(|texture| {
            let backend = self.backend.as_mut()?;
            register(backend.as_mut(), assets, device, &texture.read())
                .map_err(|error| log::warn!("The HUD's missing texture can't be painted: {error}"))
                .ok()
        });
        let id = registered
            .as_ref()
            .map_or_else(Default::default, |(_, id)| *id);
        self.fallback = Some(Fallback {
            registered: registered.is_some(),
            _copy: registered.map(|(copy, _)| copy),
            id,
        });
        id
    }

    fn clear_entries(&mut self) {
        for entry in self.entries.values() {
            free_slot(&mut self.backend, &entry.slot);
        }
        self.entries.clear();
    }

    fn clear(&mut self) {
        self.clear_entries();
        if let (Some(backend), Some(fallback)) = (&mut self.backend, self.fallback.take()) {
            if fallback.registered {
                backend.free(fallback.id);
            }
        }
        self.warned.clear();
        self.epoch = None;
    }
}

impl Drop for HudTextures {
    fn drop(&mut self) {
        self.clear();
    }
}

fn free_slot(backend: &mut Option<Box<dyn HudTextureBackend>>, slot: &Slot) {
    if let (Some(backend), Slot::Ready { id, .. }) = (backend, slot) {
        backend.free(*id);
    }
}

fn warn_once(warned: &mut HashSet<String>, key: &str, reason: &MissingHudImage) {
    if warned.insert(key.to_owned()) {
        log::warn!("HUD image `{key}` paints the missing texture: {reason}");
    }
}

#[cfg(test)]
mod tests;
