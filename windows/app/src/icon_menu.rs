//! The menu a right-click on the notification-area icon opens. Windows opens it without asking Pulse first, so its checks
//! and dimming are set whenever what they show changes.

use crate::{Action, dock::Dock};
use tray_icon::menu::{self, CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
#[cfg(windows)]
use tray_icon::menu::{ContextMenu, MenuItemKind};

pub struct IconMenu {
    items: Vec<Box<dyn IsMenuItem>>,
    rings: CheckMenuItem,
    tucked: CheckMenuItem,
    /// Left out where no feature can check for updates.
    updates: Option<MenuItem>,
    #[cfg(windows)]
    menu: Option<Menu>,
}

impl IconMenu {
    pub fn new(dock: Dock, updates: Option<bool>) -> Self {
        let item = |id: &str, text: &str| Box::new(MenuItem::with_id(id, text, true, None));
        let line = || Box::new(PredefinedMenuItem::separator());
        let rings = CheckMenuItem::with_id("rings", "Show rings on desktop", true, dock.show, None);
        let tucked = CheckMenuItem::with_id("tucked", "Minimize rings to edge", dock.show, dock.tucked, None);
        let updates = updates.map(|enabled| MenuItem::with_id("updates", "Check for Updates…", enabled, None));
        let mut items: Vec<Box<dyn IsMenuItem>> = vec![
            item("usage", "Show usage"),
            line(),
            Box::new(rings.clone()),
            Box::new(tucked.clone()),
            line(),
            item("settings", "Settings…"),
            item("about", "About Pulse"),
        ];
        if let Some(updates) = &updates {
            items.push(Box::new(updates.clone()));
        }
        items.push(line());
        items.push(item("quit", "Quit Pulse"));
        Self {
            items,
            rings,
            tucked,
            updates,
            #[cfg(windows)]
            menu: None,
        }
    }

    /// The menu for the icon.
    pub fn build(&mut self) -> menu::Result<Menu> {
        let menu = Menu::with_items(&self.items.iter().map(|item| &**item).collect::<Vec<_>>())?;
        #[cfg(windows)]
        {
            self.menu = Some(menu.clone());
        }
        Ok(menu)
    }

    /// A click flips an item's own check, so this compares with the item and not with what was set last.
    pub fn sync(&self, dock: Dock, updates: Option<bool>) {
        for (item, on) in [(&self.rings, dock.show), (&self.tucked, dock.tucked)] {
            if item.is_checked() != on {
                item.set_checked(on);
            }
        }
        if self.tucked.is_enabled() != dock.show {
            self.tucked.set_enabled(dock.show);
            self.dim();
        }
        let updates = updates == Some(true);
        if let Some(item) = &self.updates
            && item.is_enabled() != updates
        {
            item.set_enabled(updates);
            self.dim();
        }
    }

    fn dim(&self) {
        #[cfg(windows)]
        if let Some(menu) = &self.menu {
            for (position, item) in self.items.iter().enumerate() {
                let off = match item.kind() {
                    MenuItemKind::MenuItem(item) => !item.is_enabled(),
                    MenuItemKind::Check(item) => !item.is_enabled(),
                    _ => false,
                };
                if off {
                    crate::platform::dim_menu_item(menu.hpopupmenu(), position);
                }
            }
        }
    }
}

/// What the item with this id does.
pub fn action(id: &str) -> Option<Action> {
    Some(match id {
        "usage" => Action::Usage { anchor: None, card: None, about: false },
        "rings" => Action::ShowRings,
        "tucked" => Action::TuckRings,
        "settings" => Action::Settings(None),
        "about" => Action::Usage { anchor: None, card: None, about: true },
        "updates" => Action::CheckForUpdates,
        "quit" => Action::Quit,
        _ => return None,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use tray_icon::menu::MenuItemKind;

    /// Each line as it reads: "-" for a line between groups, "✓" before a checked one, brackets around a dimmed one.
    pub fn lines(menu: &IconMenu) -> Vec<String> {
        let line = |kind| {
            let (text, enabled) = match kind {
                MenuItemKind::MenuItem(item) => (item.text(), item.is_enabled()),
                MenuItemKind::Check(item) => {
                    (format!("{}{}", if item.is_checked() { "✓ " } else { "" }, item.text()), item.is_enabled())
                }
                _ => ("-".into(), true),
            };
            if enabled { text } else { format!("({text})") }
        };
        menu.items.iter().map(|item| line(item.kind())).collect()
    }

    /// Chooses a line as Windows does: a check flips by itself, then its id is sent.
    pub fn choose(menu: &IconMenu, title: &str) -> Action {
        let kind = menu.items.iter().map(|item| item.kind()).find(|kind| match kind {
            MenuItemKind::MenuItem(item) => item.text() == title,
            MenuItemKind::Check(item) => item.text() == title,
            _ => false,
        });
        let kind = kind.unwrap_or_else(|| panic!("no {title}"));
        if let MenuItemKind::Check(item) = &kind {
            item.set_checked(!item.is_checked());
        }
        action(kind.id().as_ref()).unwrap()
    }

    #[test]
    fn it_holds_every_command_in_order_and_leaves_updates_out_where_none_can_be_checked() {
        let shown = Dock { show: true, tucked: false, ..Dock::default() };
        let all = [
            "Show usage",
            "-",
            "✓ Show rings on desktop",
            "Minimize rings to edge",
            "-",
            "Settings…",
            "About Pulse",
            "Check for Updates…",
            "-",
            "Quit Pulse",
        ];
        let menu = IconMenu::new(shown, Some(true));
        assert_eq!(lines(&menu), all);
        menu.sync(Dock { show: false, tucked: true, ..shown }, Some(false));
        let mut dimmed = all;
        (dimmed[2], dimmed[3]) = ("Show rings on desktop", "(✓ Minimize rings to edge)");
        dimmed[7] = "(Check for Updates…)";
        assert_eq!(lines(&menu), dimmed);
        assert_eq!(lines(&IconMenu::new(Dock { show: false, tucked: true, ..shown }, Some(false))), dimmed);
        let without: Vec<_> = all.into_iter().filter(|line| *line != "Check for Updates…").collect();
        assert_eq!(lines(&IconMenu::new(shown, None)), without);
    }
}
