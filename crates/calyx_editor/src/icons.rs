use re_ui::Icon;

macro_rules! icon_from_path {
    ($path:literal) => {
        Icon::new($path, include_bytes!($path))
    };
}

pub const PIN: Icon = icon_from_path!("../../../resources/icons/mdi--pin.png");
