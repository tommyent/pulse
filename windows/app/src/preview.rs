use crate::{Action, Dispatch};
use eframe::egui::ThemePreference;
use std::{ffi::OsStr, io::BufRead};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    Settings,
}

impl Preview {
    fn parse(stub: Option<&OsStr>, state: Option<&OsStr>) -> Option<Self> {
        stub?;
        match state?.to_str()? {
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    pub fn requested() -> Option<Self> {
        Self::parse(std::env::var_os("PULSE_STUB").as_deref(), std::env::var_os("PULSE_PREVIEW").as_deref())
    }

    pub fn open(self, dispatch: Dispatch) {
        match self {
            Self::Settings => dispatch.send(Action::Settings),
        }
        // The capture terminal controls the fixture without sending input to the desktop.
        std::thread::spawn(move || {
            for command in std::io::stdin().lock().lines().map_while(Result::ok) {
                match command.trim() {
                    "light" => dispatch.send(Action::PreviewTheme(ThemePreference::Light)),
                    "dark" => dispatch.send(Action::PreviewTheme(ThemePreference::Dark)),
                    "done" => {
                        dispatch.send(Action::PreviewTheme(ThemePreference::System));
                        dispatch.send(Action::CloseSettings);
                        break;
                    }
                    _ => {}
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
