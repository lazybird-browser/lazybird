//! Tab groups: named, colored runs of tabs in the sidebar that collapse into their header.

use gpui::{Hsla, SharedString, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GroupId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupColor {
    Grey,
    Blue,
    Red,
    Yellow,
    Green,
    Pink,
    Purple,
    Cyan,
    Orange,
}

impl GroupColor {
    pub const ALL: [GroupColor; 9] = [
        GroupColor::Grey,
        GroupColor::Blue,
        GroupColor::Red,
        GroupColor::Yellow,
        GroupColor::Green,
        GroupColor::Pink,
        GroupColor::Purple,
        GroupColor::Cyan,
        GroupColor::Orange,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GroupColor::Grey => "Grey",
            GroupColor::Blue => "Blue",
            GroupColor::Red => "Red",
            GroupColor::Yellow => "Yellow",
            GroupColor::Green => "Green",
            GroupColor::Pink => "Pink",
            GroupColor::Purple => "Purple",
            GroupColor::Cyan => "Cyan",
            GroupColor::Orange => "Orange",
        }
    }

    /// The color with this name, as `name` says it, or grey.
    pub fn from_name(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|color| color.name() == name)
            .unwrap_or(GroupColor::Grey)
    }

    pub fn hsla(self) -> Hsla {
        match self {
            GroupColor::Grey => rgb(0x8b929b),
            GroupColor::Blue => rgb(0x4c8dff),
            GroupColor::Red => rgb(0xe5534b),
            GroupColor::Yellow => rgb(0xd4a72c),
            GroupColor::Green => rgb(0x3fb950),
            GroupColor::Pink => rgb(0xdb61a2),
            GroupColor::Purple => rgb(0xa371f7),
            GroupColor::Cyan => rgb(0x39c5cf),
            GroupColor::Orange => rgb(0xf0883e),
        }
        .into()
    }
}

pub struct TabGroup {
    pub id: GroupId,
    pub name: SharedString,
    pub color: GroupColor,
    pub collapsed: bool,
}

impl TabGroup {
    pub fn display_name(&self) -> SharedString {
        if self.name.is_empty() {
            "Unnamed group".into()
        } else {
            self.name.clone()
        }
    }
}
