//! Palette, type and widget styles. A frith is a sanctuary, an enclosed wood: forest
//! for the frame, moss for actions, lichen for what is settled, ochre for what needs care.
use iced::widget::{button, checkbox, container, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, color, font};

pub const FOREST: Color = color!(0x1D2A21);
pub const FOREST_TEXT: Color = color!(0xA9B6A1);
pub const CANOPY: Color = color!(0x2B3F27);
pub const PAPER: Color = color!(0xF2F4F0);
pub const SLATE: Color = color!(0x2E3A3F);
pub const SLATE_SOFT: Color = color!(0x5E6B70);
pub const MOSS: Color = color!(0x4F6B3A);
pub const MOSS_DEEP: Color = color!(0x3E5530);
pub const LICHEN: Color = color!(0xB9C26A);
pub const OCHRE: Color = color!(0x8F5A1C);
pub const BRICK: Color = color!(0x9C3D2E);

pub const SANS: Font = Font::with_name("Fira Sans");
pub const MONO: Font = Font {
    family: font::Family::Name("Fira Mono"),
    weight: font::Weight::Medium,
    ..Font::DEFAULT
};

/// Type scale on a ratio of 1.25 from a 15 px body.
pub const SMALL: f32 = 13.0;
pub const BODY: f32 = 15.0;
pub const LEAD: f32 = 19.0;
pub const TITLE: f32 = 24.0;
pub const HEAD: f32 = 30.0;
pub const DISPLAY: f32 = 60.0;

pub fn theme() -> Theme {
    Theme::custom(
        "Frith",
        iced::theme::Palette {
            background: PAPER,
            text: SLATE,
            primary: MOSS,
            success: MOSS,
            warning: OCHRE,
            danger: BRICK,
        },
    )
}

fn plain() -> button::Style {
    button::Style {
        background: None,
        text_color: SLATE,
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// The one action a screen is for.
pub fn primary(_: &Theme, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed => MOSS_DEEP,
        button::Status::Disabled => SLATE_SOFT.scale_alpha(0.5),
        button::Status::Active => MOSS,
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: PAPER,
        border: Border::default().rounded(3),
        ..plain()
    }
}

/// Other actions: outlined, quieter.
pub fn secondary(_: &Theme, status: button::Status) -> button::Style {
    let edge = match status {
        button::Status::Hovered | button::Status::Pressed => SLATE,
        _ => SLATE_SOFT.scale_alpha(0.6),
    };
    button::Style {
        border: Border::default().rounded(3).width(1).color(edge),
        ..plain()
    }
}

/// One wallet in the list of wallets.
pub fn entry(_: &Theme, status: button::Status) -> button::Style {
    let (edge, width) = match status {
        button::Status::Hovered | button::Status::Pressed => (MOSS, 2),
        _ => (SLATE.scale_alpha(0.25), 1),
    };
    button::Style {
        background: Some(Background::Color(Color::WHITE.scale_alpha(0.55))),
        border: Border::default().rounded(3).width(width).color(edge),
        ..plain()
    }
}

/// A place in the side rail; the current one is marked by a lichen bar beside it.
pub fn place(current: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        text_color: match (current, status) {
            (true, _) | (_, button::Status::Hovered) => PAPER,
            _ => FOREST_TEXT,
        },
        ..plain()
    }
}

pub fn bar(current: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: current.then_some(Background::Color(LICHEN)),
        border: Border::default().rounded(2),
        ..container::Style::default()
    }
}

/// The frame of the wallet: the side rail and the opening screens.
pub fn rail(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(FOREST)),
        text_color: Some(PAPER),
        ..container::Style::default()
    }
}

/// The band that holds the balance.
pub fn canopy(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CANOPY)),
        text_color: Some(PAPER),
        ..container::Style::default()
    }
}

pub fn page(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PAPER)),
        text_color: Some(SLATE),
        ..container::Style::default()
    }
}

/// One step of a finality meter: grown in lichen, or still to come.
pub fn segment(grown: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(match grown {
            true => LICHEN,
            false => SLATE_SOFT.scale_alpha(0.18),
        })),
        border: Border::default().rounded(1),
        ..container::Style::default()
    }
}

/// A second action on a dark ground.
pub fn ghost(_: &Theme, status: button::Status) -> button::Style {
    let edge = match status {
        button::Status::Hovered | button::Status::Pressed => PAPER,
        _ => FOREST_TEXT.scale_alpha(0.6),
    };
    button::Style {
        text_color: PAPER,
        border: Border::default().rounded(3).width(1).color(edge),
        ..plain()
    }
}

/// The action on a dark ground.
pub fn bright(_: &Theme, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed => PAPER,
        button::Status::Disabled => FOREST_TEXT.scale_alpha(0.5),
        button::Status::Active => LICHEN,
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: FOREST,
        border: Border::default().rounded(3),
        ..plain()
    }
}

/// A group of characters a person compares by eye: the first and last of an address.
pub fn mark(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(LICHEN)),
        border: Border::default().rounded(2),
        ..container::Style::default()
    }
}

/// A payment under review: set apart by a single slate edge.
pub fn review(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::WHITE.scale_alpha(0.55))),
        border: Border::default()
            .rounded(6)
            .width(1)
            .color(SLATE.scale_alpha(0.25)),
        ..container::Style::default()
    }
}

/// Conditions that call for more care.
pub fn caution(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(OCHRE.scale_alpha(0.1))),
        border: Border::default()
            .rounded(4)
            .width(1)
            .color(OCHRE.scale_alpha(0.5)),
        text_color: Some(SLATE),
        ..container::Style::default()
    }
}

pub fn tick(_: &Theme, status: checkbox::Status) -> checkbox::Style {
    let (on, hover) = match status {
        checkbox::Status::Active { is_checked } | checkbox::Status::Disabled { is_checked } => {
            (is_checked, false)
        }
        checkbox::Status::Hovered { is_checked } => (is_checked, true),
    };
    let edge = match (on, hover) {
        (true, _) => MOSS,
        (_, true) => SLATE,
        _ => SLATE_SOFT.scale_alpha(0.6),
    };
    checkbox::Style {
        background: Background::Color(if on { MOSS } else { Color::WHITE }),
        icon_color: PAPER,
        border: Border::default().rounded(3).width(1).color(edge),
        text_color: Some(SLATE),
    }
}

pub fn input(_: &Theme, status: text_input::Status) -> text_input::Style {
    let edge = match status {
        text_input::Status::Focused { .. } => Border::default().rounded(3).width(2).color(MOSS),
        text_input::Status::Hovered => Border::default().rounded(3).width(1).color(SLATE),
        _ => Border::default()
            .rounded(3)
            .width(1)
            .color(SLATE_SOFT.scale_alpha(0.6)),
    };
    text_input::Style {
        background: Background::Color(Color::WHITE),
        border: edge,
        icon: SLATE_SOFT,
        placeholder: SLATE_SOFT.scale_alpha(0.7),
        value: SLATE,
        selection: LICHEN,
    }
}
