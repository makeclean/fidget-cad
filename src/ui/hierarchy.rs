use eframe::egui;
use uuid::Uuid;

use crate::eval::ClashReport;
use crate::model::{Assembly, FrepExpr, Material, Volume};

/// User actions emitted by the Geant4 Hierarchy panel.
pub enum HierarchyAction {
    None,
    Select(Uuid),
    DrillInto(Uuid),
    AddChild { parent_id: Uuid },
    Delete(Uuid),
    Modified,
}

/// Renders the recursive Geant4-style parent-child volume hierarchy tree.
pub fn show_hierarchy_panel(
    ui: &mut egui::Ui,
    assembly: &mut Assembly,
    active_parent_id: Uuid,
    selected_volume_id: Uuid,
    clash_report: &ClashReport,
) -> HierarchyAction {
    let mut action = HierarchyAction::None;

    ui.heading("Volume Hierarchy");
    ui.label(
        egui::RichText::new("Geant4 parent-child containment tree")
            .small()
            .weak(),
    );
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("hierarchy_scroll")
        .show(ui, |ui| {
            let world_id = assembly.world.id;
            render_volume_node(
                ui,
                &mut assembly.world,
                world_id,
                active_parent_id,
                selected_volume_id,
                clash_report,
                &mut action,
            );
        });

    action
}

fn render_volume_node(
    ui: &mut egui::Ui,
    vol: &mut Volume,
    world_id: Uuid,
    active_parent_id: Uuid,
    selected_volume_id: Uuid,
    clash_report: &ClashReport,
    action: &mut HierarchyAction,
) {
    let is_selected = vol.id == selected_volume_id;
    let is_active_parent = vol.id == active_parent_id;
    let has_overlap = clash_report.has_overlap(vol.id);
    let has_protrusion = clash_report.has_protrusion(vol.id);

    let header_id = ui.make_persistent_id(vol.id);
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), header_id, true)
        .show_header(ui, |ui| {
            ui.horizontal(|ui| {
                // Visibility toggle
                let eye = if vol.visible { "👁" } else { "○" };
                if ui
                    .small_button(eye)
                    .on_hover_text("Toggle visibility")
                    .clicked()
                {
                    vol.visible = !vol.visible;
                    *action = HierarchyAction::Modified;
                }

                // Material swatch
                let c = vol.material.color;
                let swatch = egui::Color32::from_rgb(
                    (c[0] * 255.0) as u8,
                    (c[1] * 255.0) as u8,
                    (c[2] * 255.0) as u8,
                );
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2.0, swatch);

                // Volume name (click to select, double-click to drill into)
                let mut label_text = egui::RichText::new(&vol.name);
                if is_active_parent {
                    label_text = label_text.strong().color(egui::Color32::from_rgb(120, 220, 210));
                }
                let resp = ui.selectable_label(is_selected, label_text);
                if resp.clicked() {
                    *action = HierarchyAction::Select(vol.id);
                }
                if resp.double_clicked() {
                    *action = HierarchyAction::DrillInto(vol.id);
                }

                // Clash badges
                if has_overlap {
                    ui.label(
                        egui::RichText::new("●")
                            .color(egui::Color32::from_rgb(255, 65, 65))
                            .strong(),
                    )
                    .on_hover_text("Sibling-sibling overlap detected");
                }
                if has_protrusion {
                    ui.label(
                        egui::RichText::new("▲")
                            .color(egui::Color32::from_rgb(255, 85, 220))
                            .strong(),
                    )
                    .on_hover_text("Protrudes outside parent container");
                }

                // Quick actions: Drill into & + Child
                if !is_active_parent
                    && ui
                        .small_button("⌖")
                        .on_hover_text("Drill into container (show parent transparently)")
                        .clicked()
                {
                    *action = HierarchyAction::DrillInto(vol.id);
                }
                if ui
                    .small_button("+")
                    .on_hover_text("Add child volume inside this container")
                    .clicked()
                {
                    *action = HierarchyAction::AddChild { parent_id: vol.id };
                }
                if vol.id != world_id
                    && ui
                        .small_button("×")
                        .on_hover_text("Delete volume")
                        .clicked()
                {
                    *action = HierarchyAction::Delete(vol.id);
                }
            });
        })
        .body(|ui| {
            for child in &mut vol.children {
                render_volume_node(
                    ui,
                    child,
                    world_id,
                    active_parent_id,
                    selected_volume_id,
                    clash_report,
                    action,
                );
            }
        });
}

/// Creates a sensible default child volume with a distinct pastel color.
pub fn make_default_child(existing_count: usize) -> Volume {
    let palette: [[f32; 4]; 6] = [
        [0.88, 0.48, 0.30, 1.0],
        [0.32, 0.72, 0.90, 1.0],
        [0.45, 0.82, 0.48, 1.0],
        [0.88, 0.75, 0.30, 1.0],
        [0.74, 0.50, 0.90, 1.0],
        [0.90, 0.45, 0.65, 1.0],
    ];
    let color = palette[existing_count % palette.len()];
    let offset_x = if existing_count == 0 {
        0.0
    } else {
        (existing_count as f32) * 1.5
    };
    Volume::new(
        format!("Child {}", existing_count + 1),
        FrepExpr::Sphere { radius: 2.0 },
        Material::new(format!("Mat {}", existing_count + 1), color),
    )
    .with_translation(offset_x, 0.0, 0.0)
}
