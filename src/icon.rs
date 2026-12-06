//! Lucide icons (ISC, see `assets/icons/LICENSE`), embedded and tinted at draw time.

use iced::widget::{svg, Svg};
use iced::Color;

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum Icon {
    Brand,
    Chevron,
    ChevronDown,
    ChevronUp,
    Close,
    Copy,
    Download,
    File,
    Folder,
    FolderOpen,
    Plus,
    Refresh,
    Server,
    Settings,
    Share,
    Trash,
    Up,
}

impl Icon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Brand => include_bytes!("../assets/icons/sinkd-white-icon.svg"),
            Icon::Chevron => include_bytes!("../assets/icons/chevron-right.svg"),
            Icon::ChevronDown => include_bytes!("../assets/icons/chevron-down.svg"),
            Icon::ChevronUp => include_bytes!("../assets/icons/chevron-up.svg"),
            Icon::Close => include_bytes!("../assets/icons/x.svg"),
            Icon::Copy => include_bytes!("../assets/icons/copy.svg"),
            Icon::Download => include_bytes!("../assets/icons/download.svg"),
            Icon::File => include_bytes!("../assets/icons/file.svg"),
            Icon::Folder => include_bytes!("../assets/icons/folder.svg"),
            Icon::FolderOpen => include_bytes!("../assets/icons/folder-open.svg"),
            Icon::Plus => include_bytes!("../assets/icons/plus.svg"),
            Icon::Refresh => include_bytes!("../assets/icons/refresh-cw.svg"),
            Icon::Server => include_bytes!("../assets/icons/server.svg"),
            Icon::Settings => include_bytes!("../assets/icons/settings.svg"),
            Icon::Share => include_bytes!("../assets/icons/share-2.svg"),
            Icon::Trash => include_bytes!("../assets/icons/trash.svg"),
            Icon::Up => include_bytes!("../assets/icons/arrow-up.svg"),
        }
    }
}

pub fn icon<'a>(icon: Icon, size: f32, color: Color) -> Svg<'a> {
    svg(svg::Handle::from_memory(icon.bytes()))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
}
