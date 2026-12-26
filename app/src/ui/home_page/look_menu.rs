//! The name of a module, how it shows what is in it, and what is behind that.

use eframe::egui::{Id, TextEdit, Ui, vec2};

use crate::{
    color_picker,
    home::{Background, Kind, Look, Module, Recents},
    rgb::Rgb,
    widgets::pressed,
};

const WIDTH: f32 = 200.0;
const LONGEST_NAME: usize = 60;
const FIRST_COLOR: Rgb = Rgb([38, 70, 83]);

pub(super) fn show(ui: &mut Ui, id: Id, module: &mut Module) {
    ui.set_width(WIDTH);
    ui.add(
        TextEdit::singleline(&mut module.name)
            .hint_text("Name")
            .char_limit(LONGEST_NAME)
            .margin(vec2(10.0, 5.0))
            .desired_width(f32::INFINITY),
    );
    ui.add_space(4.0);
    if module.kind == Kind::Recents {
        let mut recent = module.recent;
        choices(
            ui,
            &mut recent,
            &Recents::KINDS.map(|kind| (kind, kind.name())),
        );
        if recent != module.recent {
            module.show_recent(recent);
        }
        ui.add_space(4.0);
        ui.weak("Show as");
    }
    let looks = [(Look::Covers, "Covers"), (Look::Rows, "Rows")];
    choices(ui, &mut module.look, &looks);
    ui.add_space(4.0);
    ui.weak("Background");
    let own = match module.background {
        Some(Background::Own(own)) => own,
        _ => FIRST_COLOR,
    };
    choices(
        ui,
        &mut module.background,
        &[
            (None, "Default"),
            (Some(Background::None), "None"),
            (Some(Background::Panel), "Panel"),
            (Some(Background::FromCovers), "From covers"),
            (Some(Background::Own(own)), "Color"),
        ],
    );
    if let Some(Background::Own(color)) = &mut module.background {
        ui.add_space(4.0);
        color_picker::show(ui, id.with("color"), color);
    }
}

fn choices<T: Copy + PartialEq>(ui: &mut Ui, chosen: &mut T, all: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for (value, name) in all {
            let response = ui.selectable_label(*chosen == *value, *name);
            if pressed(ui, &response) {
                *chosen = *value;
            }
        }
    });
}
