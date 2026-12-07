use crate::{Action, Dispatch};
use eframe::egui::ThemePreference;
use std::{ffi::OsStr, io::BufRead};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    Settings,
    SettingsLook,
    More,
    About,
    Collapsed,
    Expanded,
    Card,
    CardMiddle,
    CardLast,
    KeyboardCard,
    Alert,
}

impl Preview {
    fn parse(stub: Option<&OsStr>, state: Option<&OsStr>) -> Option<Self> {
        stub?;
        Self::named(state?.to_str()?)
    }

    fn named(name: &str) -> Option<Self> {
        match name {
            "settings" => Some(Self::Settings),
            "settings-look" => Some(Self::SettingsLook),
            "more" => Some(Self::More),
            "about" => Some(Self::About),
            "rail-collapsed" => Some(Self::Collapsed),
            "rail-expanded" => Some(Self::Expanded),
            "card" => Some(Self::Card),
            "card-middle" => Some(Self::CardMiddle),
            "card-last" => Some(Self::CardLast),
            "keyboard-card" => Some(Self::KeyboardCard),
            "alert" => Some(Self::Alert),
            _ => None,
        }
    }

    pub fn card_index(self, ring_count: usize) -> Option<usize> {
        match self {
            Self::Card => Some(0),
            Self::CardMiddle => Some(ring_count / 2),
            Self::CardLast => ring_count.checked_sub(1),
            _ => None,
        }
    }

    pub fn requested() -> Option<Self> {
        Self::parse(std::env::var_os("PULSE_STUB").as_deref(), std::env::var_os("PULSE_PREVIEW").as_deref())
    }

    pub fn open(self, dispatch: Dispatch) {
        dispatch.send(Action::PreviewState(Some(self)));
        // The capture terminal controls the fixture without sending input to the desktop.
        std::thread::spawn(move || {
            for command in std::io::stdin().lock().lines().map_while(Result::ok) {
                match command.trim() {
                    "rail-top" => dispatch.send(Action::PreviewEdge(crate::dock::Edge::Top)),
                    "rail-right" => dispatch.send(Action::PreviewEdge(crate::dock::Edge::Right)),
                    "rail-left" => dispatch.send(Action::PreviewEdge(crate::dock::Edge::Left)),
                    "rail-bottom" => dispatch.send(Action::PreviewEdge(crate::dock::Edge::Bottom)),
                    "gloss" | "classic" => dispatch.send(Action::PreviewLook(crate::dock::Look::Classic)),
                    "windows" => dispatch.send(Action::PreviewLook(crate::dock::Look::Windows)),
                    "light" => dispatch.send(Action::PreviewTheme(ThemePreference::Light)),
                    "dark" => dispatch.send(Action::PreviewTheme(ThemePreference::Dark)),
                    "done" => {
                        dispatch.send(Action::PreviewLook(crate::dock::Look::Windows));
                        dispatch.send(Action::PreviewTheme(ThemePreference::System));
                        dispatch.send(Action::PreviewState(None));
                        break;
                    }
                    name => {
                        if let Some(state) = Self::named(name) {
                            dispatch.send(Action::PreviewState(Some(state)));
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_stub_can_open_a_named_state() {
        let settings = Some(OsStr::new("settings"));
        let stub = Some(OsStr::new("typical"));
        assert_eq!(Preview::parse(None, settings), None);
        assert_eq!(Preview::parse(stub, None), None);
        assert_eq!(Preview::parse(stub, Some(OsStr::new("unknown"))), None);
        assert_eq!(Preview::parse(stub, settings), Some(Preview::Settings));
    }
}
