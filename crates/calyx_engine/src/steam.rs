//! The connection to Steam, in [`Resources::steam`](crate::resource::Resources::steam).
//! See `docs/design/project/standalone-player.md#steam`.

/// The player's Steam client. Only the standalone player starts it, for a
/// project with a Steam app ID and an engine with the `steam` feature.
/// Everywhere else, the editor included, Steam is unavailable.
#[derive(Default)]
pub struct Steam {
    #[cfg(feature = "steam")]
    pub(crate) client: Option<steamworks::Client>,
}

impl Steam {
    /// Connects to the running Steam client as the game `app_id`, or logs why
    /// that failed. Does nothing without an app ID.
    pub(crate) fn start(app_id: Option<u32>) -> Self {
        let mut steam = Self::default();
        if let Some(app_id) = app_id {
            steam.connect(app_id);
        }
        steam
    }

    #[cfg(feature = "steam")]
    fn connect(&mut self, app_id: u32) {
        match steamworks::Client::init_app(app_id) {
            Ok(client) => {
                log::info!("Steam started with app ID {app_id}");
                self.client = Some(client);
            }
            // Only the debug form holds the text Steam gave.
            Err(error) => {
                log::warn!("Steam did not start, so the game runs without it: {error:?}");
            }
        }
    }

    #[cfg(not(feature = "steam"))]
    fn connect(&mut self, app_id: u32) {
        log::warn!(
            "Steam did not start, so the game runs without it: the project sets Steam app ID \
             {app_id}, but the engine was built without its `steam` feature"
        );
    }

    /// Whether the game is connected to Steam.
    pub fn is_available(&self) -> bool {
        self.player_name().is_some()
    }

    /// The player's Steam name, or `None` when Steam is unavailable.
    pub fn player_name(&self) -> Option<String> {
        #[cfg(feature = "steam")]
        return self.client.as_ref().map(|client| client.friends().name());
        #[cfg(not(feature = "steam"))]
        None
    }

    /// Handles what Steam sent since the last frame.
    pub(crate) fn run_callbacks(&self) {
        #[cfg(feature = "steam")]
        if let Some(client) = &self.client {
            client.run_callbacks();
        }
    }
}

#[cfg(test)]
mod tests;
