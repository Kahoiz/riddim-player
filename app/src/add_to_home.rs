//! The entry in the menus of songs and lists that puts them on the front page.
//! It is in many places, so it talks to the page through the context.

use std::sync::Arc;

use eframe::egui::{Context, Id, Ui};

use crate::home::{Home, Item, Kind};

#[derive(Clone, Default)]
pub struct Addition {
    pub items: Vec<Item>,
    /// `None` for a new one.
    pub module: Option<u64>,
}

fn home_id() -> Id {
    Id::unique("add to home")
}

fn addition_id() -> Id {
    Id::unique("added to home")
}

/// Every frame, for the menus to know the modules.
pub fn offer(context: &Context, home: &Arc<Home>) {
    context.data_mut(|data| data.insert_temp(home_id(), Arc::clone(home)));
}

/// What was chosen in a menu just now.
pub fn take(context: &Context) -> Option<Addition> {
    context.data_mut(|data| data.remove_temp(addition_id()))
}

/// `items` are all of this `kind`.
pub fn menu(ui: &mut Ui, kind: Kind, items: impl Fn() -> Vec<Item>) {
    let home: Arc<Home> = ui.data(|data| data.get_temp(home_id())).unwrap_or_default();
    ui.menu_button("Add to Home", |ui| {
        let mut chosen = None;
        let modules = home.modules.iter().filter(|module| module.kind == kind);
        for module in modules {
            let name = match module.name.as_str() {
                "" => kind.name(),
                name => name,
            };
            if ui.button(name).clicked() {
                chosen = Some(Some(module.id));
            }
        }
        if ui.button("New module").clicked() {
            chosen = Some(None);
        }
        if let Some(module) = chosen {
            let items = items();
            ui.data_mut(|data| data.insert_temp(addition_id(), Addition { items, module }));
        }
    });
}
