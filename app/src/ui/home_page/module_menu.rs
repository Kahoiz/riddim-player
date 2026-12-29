//! What is seldom changed about a module: its name, how it looks, and whether
//! it is there at all.

use eframe::egui::{CollapsingHeader, Id, Sense, TextEdit, Ui, vec2};

use crate::{
    color_picker,
    home::{Background, Kind, Look, Module, Recents},
    stars,
    widgets::pressed,
};

const WIDTH: f32 = 200.0;
const LONGEST_NAME: usize = 60;
const STARS_HEIGHT: f32 = 24.0;

/// Whether it is to be removed.
pub(super) fn show(ui: &mut Ui, id: Id, module: &mut Module) -> bool {
    ui.set_width(WIDTH);
    ui.add(
        TextEdit::singleline(&mut module.name)
            .hint_text("Name")
            .char_limit(LONGEST_NAME)
            .margin(vec2(10.0, 5.0))
            .desired_width(f32::INFINITY),
    );
    ui.add_space(4.0);
    let looks = [(Look::Covers, "Covers"), (Look::Rows, "Rows")];
    choices(ui, &mut module.look, &looks);
    ui.add_space(4.0);
    if module.kind == Kind::Recents {
        CollapsingHeader::new("Show")
            .id_salt(id.with("recent"))
            .show(ui, |ui| recent(ui, module));
    }
    if module.kind == Kind::Rated {
        CollapsingHeader::new("Stars")
            .id_salt(id.with("rule"))
            .default_open(true)
            .show(ui, |ui| rule(ui, id, module));
    }
    CollapsingHeader::new("Background color")
        .id_salt(id)
        .show(ui, |ui| background(ui, id, module));
    ui.separator();
    ui.button("Remove").clicked()
}

fn recent(ui: &mut Ui, module: &mut Module) {
    let mut recent = module.recent;
    let kinds = Recents::KINDS.map(|kind| (kind, kind.name()));
    choices(ui, &mut recent, &kinds);
    if recent != module.recent {
        module.show_recent(recent);
    }
}

fn rule(ui: &mut Ui, id: Id, module: &mut Module) {
    let mut rule = module.rule;
    let size = vec2(stars::WIDTH, STARS_HEIGHT);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let click = stars::show(ui, id.with("stars"), area, Some(rule.stars), true, false);
    // The stars it has stay: a rule cannot be without any.
    if let Some(stars::Click::Rate(stars)) = click {
        rule.stars = stars;
    }
    ui.add_space(4.0);
    choices(ui, &mut rule.is_exact, &[(false, "And up"), (true, "Only")]);
    if rule != module.rule {
        module.set_rule(rule);
    }
}

/// As under Options, with a swatch at the end for a colour of one's own. Its
/// picker is shown below, as a menu within this menu would close it.
fn background(ui: &mut Ui, id: Id, module: &mut Module) {
    let named = [
        (None, "Default"),
        (Some(Background::None), "None"),
        (Some(Background::Panel), "Panel"),
        (Some(Background::FromCovers), "From covers"),
    ];
    ui.horizontal_wrapped(|ui| {
        options(ui, &mut module.background, &named);
        let own = match module.background {
            Some(Background::Own(own)) => Some(own),
            _ => None,
        };
        let swatch = color_picker::custom_swatch(ui, own);
        if pressed(ui, &swatch) && own.is_none() {
            let first = ui.visuals().panel_fill.into();
            module.background = Some(Background::Own(first));
        }
    });
    if let Some(Background::Own(color)) = &mut module.background {
        ui.add_space(4.0);
        color_picker::show(ui, id.with("color"), color);
    }
}

fn choices<T: Copy + PartialEq>(ui: &mut Ui, chosen: &mut T, all: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| options(ui, chosen, all));
}

fn options<T: Copy + PartialEq>(ui: &mut Ui, chosen: &mut T, all: &[(T, &str)]) {
    for (value, name) in all {
        let response = ui.selectable_label(*chosen == *value, *name);
        if pressed(ui, &response) {
            *chosen = *value;
        }
    }
}
