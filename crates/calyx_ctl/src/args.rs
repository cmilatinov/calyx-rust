//! The protocol's enums as command-line arguments.
//!
//! The derives live here rather than behind a feature of
//! `calyx_remote_protocol`: the engine links that crate, and a feature only
//! `calyx_ctl` turns on would give a workspace build another engine than the
//! editor's own build (`docs/design/project/project-assembly.md`).

use calyx_remote_protocol as protocol;
use clap::ValueEnum;

/// Declares each enum as a `ValueEnum` that converts into the protocol's enum
/// of the same name. The two must have the same variants to compile.
macro_rules! protocol_args {
    ($(
        $(#[$meta:meta])*
        enum $name:ident {
            $($(#[$variant_meta:meta])* $variant:ident,)*
        }
    )*) => {$(
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
        pub enum $name {
            $($(#[$variant_meta])* $variant,)*
        }

        impl From<$name> for protocol::$name {
            fn from(arg: $name) -> Self {
                match arg {
                    $($name::$variant => Self::$variant,)*
                }
            }
        }

        impl From<protocol::$name> for $name {
            fn from(value: protocol::$name) -> Self {
                match value {
                    $(protocol::$name::$variant => Self::$variant,)*
                }
            }
        }
    )*};
}

protocol_args! {
    /// Which kind of package `package` makes. Both hold the same optimized build.
    enum PackageBuild {
        /// No console, logs at `info`.
        Release,
        /// A console, logs at `debug`.
        Debug,
    }

    /// How to answer the editor's prompt about the open scene's unsaved changes.
    enum UnsavedSceneAnswer {
        /// Save the open scene to its file, then open the other scene. Refused
        /// when the open scene has no file yet.
        Save,
        /// Open the other scene without saving; the changes stay in the open
        /// scene's recovery autosave.
        Discard,
        /// Keep the open scene.
        Cancel,
    }

    /// What the editor's scene view shows, as its view mode menu lists it.
    enum SceneView {
        /// The lit, post-processed scene.
        Lit,
        /// The G-buffer's base color.
        Albedo,
        /// The G-buffer's view-space shading normals.
        Normals,
        /// The G-buffer's metallic, roughness and ambient occlusion.
        Material,
        /// The G-buffer's emission.
        Emissive,
    }

    /// Coordinate spaces for pointer coordinates.
    enum CoordSpace {
        /// Egui points in window space (what `query_panels` reports).
        Window,
        /// Normalized 0..1 within the Game panel's image rect.
        Game,
        /// Normalized 0..1 within the Viewport panel's image rect.
        Viewport,
    }

    /// Render targets for `pick`.
    enum PickTarget {
        /// The editor viewport renderer.
        Viewport,
        /// The game camera renderer.
        Game,
    }

    /// Capture targets for `screenshot`.
    enum CaptureTarget {
        /// The whole editor window including UI.
        Window,
        /// The game camera render texture.
        Game,
        /// The editor viewport render texture.
        Viewport,
    }

    /// Pointer buttons for synthetic pointer events.
    enum PointerButtonSpec {
        /// Left mouse button.
        Primary,
        /// Right mouse button.
        Secondary,
        /// Middle mouse button.
        Middle,
    }
}
