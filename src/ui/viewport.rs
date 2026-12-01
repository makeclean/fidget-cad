use eframe::egui;
use fidget::gui::{RotateHandle, TranslateHandle, View3};
use nalgebra::{Point3, Rotation3, Vector3};

use crate::model::Axis;
use crate::render::{SlicePlane, ViewOptions};

/// Interactive state for the `fidget::gui::View3` 3D orbit/pan/zoom camera.
pub struct ViewportState {
    pub view: View3,
    pub slice: SlicePlane,
    pub options: ViewOptions,
    rotate_handle: Option<RotateHandle>,
    translate_handle: Option<TranslateHandle<3>>,
    pub is_dragging: bool,
    pub texture: Option<egui::TextureHandle>,
    pub last_size: (u32, u32),
}

impl Default for ViewportState {
    fn default() -> Self {
        Self {
            view: crate::render::compositor::default_view(11.0),
            slice: SlicePlane::default(),
            options: ViewOptions::default(),
            rotate_handle: None,
            translate_handle: None,
            is_dragging: false,
            texture: None,
            last_size: (400, 400),
        }
    }
}

impl ViewportState {
    pub fn reset_camera(&mut self, scale: f32) {
        self.view = crate::render::compositor::default_view(scale);
    }

    pub fn update_texture(&mut self, ctx: &egui::Context, w: u32, h: u32, rgba: Vec<u8>) {
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        match &mut self.texture {
            Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
            None => {
                self.texture = Some(ctx.load_texture(
                    "fidget_viewport",
                    img,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
    }
}

/// Renders the viewport toolbar and interactive 3D canvas.
/// Returns `(needs_rerender, is_draft_drag)`.
pub fn show_viewport(ui: &mut egui::Ui, vp: &mut ViewportState) -> (bool, bool) {
    let mut needs_render = false;

    // Compact viewport toolbar
    ui.horizontal_wrapped(|ui| {
        ui.label("Parent Ghost:");
        if ui
            .add(egui::Slider::new(&mut vp.options.parent_opacity, 0.0..=0.85).show_value(false))
            .changed()
        {
            needs_render = true;
        }

        ui.separator();
        if ui.checkbox(&mut vp.slice.enabled, "Slice").changed() {
            needs_render = true;
        }
        if vp.slice.enabled {
            for axis in Axis::ALL {
                if ui
                    .selectable_label(vp.slice.axis == axis, axis.label())
                    .clicked()
                {
                    vp.slice.axis = axis;
                    needs_render = true;
                }
            }
            if ui
                .add(egui::Slider::new(&mut vp.slice.position, -12.0..=12.0).fixed_decimals(2))
                .changed()
            {
                needs_render = true;
            }
            if ui.checkbox(&mut vp.slice.flip, "Flip").changed() {
                needs_render = true;
            }
        }

        ui.separator();
        if ui.checkbox(&mut vp.options.show_clashes, "Clashes").changed() {
            needs_render = true;
        }
        if vp.options.show_clashes
            && ui
                .checkbox(&mut vp.options.clash_xray, "X-Ray Clashes")
                .changed()
        {
            needs_render = true;
        }

        ui.separator();
        if ui.small_button("Reset Cam").clicked() {
            vp.reset_camera(11.0);
            needs_render = true;
        }
    });

    ui.separator();

    // Interactive 3D Canvas
    let avail = ui.available_size();
    let side = avail.x.min(avail.y).max(64.0);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(avail.x.max(64.0), avail.y.max(64.0)),
        egui::Sense::click_and_drag(),
    );

    let target_w = (rect.width() as u32).clamp(128, vp.options.max_resolution);
    let target_h = (rect.height() as u32).clamp(128, vp.options.max_resolution);
    if (target_w, target_h) != vp.last_size {
        vp.last_size = (target_w, target_h);
        needs_render = true;
    }

    // Map pointer position into [-1, 1] world coordinates for fidget::gui::View3
    let to_world = |pos: egui::Pos2| -> Point3<f32> {
        let nx = ((pos.x - rect.center().x) / (side * 0.5)).clamp(-2.0, 2.0);
        let ny = ((rect.center().y - pos.y) / (side * 0.5)).clamp(-2.0, 2.0);
        Point3::new(nx, ny, 0.0)
    };

    // Left-drag: Orbit via fidget::gui::View3::begin_rotate / rotate
    if response.drag_started_by(egui::PointerButton::Primary) {
        if let Some(pos) = response.interact_pointer_pos() {
            vp.rotate_handle = Some(vp.view.begin_rotate(to_world(pos)));
            vp.is_dragging = true;
        }
    } else if response.dragged_by(egui::PointerButton::Primary) {
        if let (Some(h), Some(pos)) = (vp.rotate_handle, response.interact_pointer_pos()) {
            if vp.view.rotate(&h, to_world(pos)) {
                needs_render = true;
            }
            vp.is_dragging = true;
        }
    } else if response.drag_stopped_by(egui::PointerButton::Primary) {
        vp.rotate_handle = None;
        vp.is_dragging = false;
        needs_render = true; // trigger full-res settle render
    }

    // Right-drag or Middle-drag: Pan via fidget::gui::View3::begin_translate / translate
    let pan_btn = response.drag_started_by(egui::PointerButton::Secondary)
        || response.drag_started_by(egui::PointerButton::Middle);
    let pan_active = response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle);
    let pan_stopped = response.drag_stopped_by(egui::PointerButton::Secondary)
        || response.drag_stopped_by(egui::PointerButton::Middle);

    if pan_btn {
        if let Some(pos) = response.interact_pointer_pos() {
            vp.translate_handle = Some(vp.view.begin_translate(to_world(pos)));
            vp.is_dragging = true;
        }
    } else if pan_active {
        if let (Some(h), Some(pos)) = (vp.translate_handle, response.interact_pointer_pos()) {
            if vp.view.translate(&h, to_world(pos)) {
                needs_render = true;
            }
            vp.is_dragging = true;
        }
    } else if pan_stopped {
        vp.translate_handle = None;
        vp.is_dragging = false;
        needs_render = true;
    }

    // Scroll wheel: Zoom via fidget::gui::View3::zoom
    if response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.1 {
            let factor = (-scroll_y * 0.0025).exp().clamp(0.75, 1.35);
            let cursor = response.hover_pos().map(to_world);
            if vp.view.zoom(factor, cursor) {
                needs_render = true;
            }
        }
    }

    // Paint rasterized texture
    if let Some(ref tex) = vp.texture {
        ui.painter().image(
            tex.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else {
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_rgb(28, 32, 40));
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Rendering Fidget F-Rep...",
            egui::FontId::proportional(15.0),
            egui::Color32::LIGHT_GRAY,
        );
    }

    // Subtle control hint overlay
    ui.painter().text(
        rect.left_bottom() + egui::vec2(8.0, -8.0),
        egui::Align2::LEFT_BOTTOM,
        "LMB: Orbit  |  RMB: Pan  |  Scroll: Zoom  |  Click Gimbal Axis: Snap",
        egui::FontId::proportional(11.0),
        egui::Color32::from_rgba_unmultiplied(210, 220, 235, 150),
    );

    // Interactive 3D XYZ orientation gimbal in the top-right corner
    if draw_xyz_gimbal(ui, rect, &mut vp.view) {
        needs_render = true;
    }

    (needs_render, vp.is_dragging)
}

/// Draws a depth-sorted 3D XYZ orientation gimbal in the top-right corner of `viewport_rect`.
/// Clicking an axis cap snaps the camera to view down that axis. Returns `true` if snapped.
fn draw_xyz_gimbal(ui: &mut egui::Ui, viewport_rect: egui::Rect, view: &mut View3) -> bool {
    let radius = 38.0;
    let arm_len = 26.0;
    let margin = 12.0;
    let center = egui::pos2(
        viewport_rect.right() - margin - radius,
        viewport_rect.top() + margin + radius,
    );

    let painter = ui.painter();

    // Subtle circular backdrop
    painter.circle_filled(
        center,
        radius,
        egui::Color32::from_rgba_unmultiplied(18, 22, 28, 195),
    );
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(90, 105, 125, 140)),
    );

    // Extract camera rotation from View3: rot_mat = RotZ(yaw) * RotX(pitch)
    // Model-to-screen rotation is rot_mat^T.
    let (cam_center, cam_scale, yaw, pitch) = view.components();
    let rot_z = Rotation3::from_axis_angle(&Vector3::z_axis(), yaw);
    let rot_x = Rotation3::from_axis_angle(&Vector3::x_axis(), pitch);
    let model_to_screen = (rot_z * rot_x).transpose();

    struct GimbalAxis {
        label: &'static str,
        dir_screen: Vector3<f32>,
        color: egui::Color32,
        positive: bool,
        snap_yaw_pitch: Option<(f32, f32)>,
    }

    let mut axes = [
        GimbalAxis {
            label: "X",
            dir_screen: model_to_screen * Vector3::x(),
            color: egui::Color32::from_rgb(235, 78, 78),
            positive: true,
            snap_yaw_pitch: Some((std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2)),
        },
        GimbalAxis {
            label: "Y",
            dir_screen: model_to_screen * Vector3::y(),
            color: egui::Color32::from_rgb(82, 215, 108),
            positive: true,
            snap_yaw_pitch: Some((std::f32::consts::PI, std::f32::consts::FRAC_PI_2)),
        },
        GimbalAxis {
            label: "Z",
            dir_screen: model_to_screen * Vector3::z(),
            color: egui::Color32::from_rgb(82, 150, 245),
            positive: true,
            snap_yaw_pitch: Some((0.0, 0.0)),
        },
        GimbalAxis {
            label: "",
            dir_screen: model_to_screen * (-Vector3::x()),
            color: egui::Color32::from_rgba_unmultiplied(180, 65, 65, 110),
            positive: false,
            snap_yaw_pitch: None,
        },
        GimbalAxis {
            label: "",
            dir_screen: model_to_screen * (-Vector3::y()),
            color: egui::Color32::from_rgba_unmultiplied(65, 165, 85, 110),
            positive: false,
            snap_yaw_pitch: None,
        },
        GimbalAxis {
            label: "",
            dir_screen: model_to_screen * (-Vector3::z()),
            color: egui::Color32::from_rgba_unmultiplied(65, 115, 185, 110),
            positive: false,
            snap_yaw_pitch: None,
        },
    ];

    // Painter's algorithm: draw farthest-from-camera axes first
    axes.sort_by(|a, b| {
        a.dir_screen
            .z
            .partial_cmp(&b.dir_screen.z)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Draw subtle center origin dot
    painter.circle_filled(center, 2.5, egui::Color32::from_rgb(190, 200, 215));

    let mut snapped = false;
    let pointer_clicked_pos = ui.input(|i| {
        if i.pointer.primary_clicked() {
            i.pointer.interact_pos()
        } else {
            None
        }
    });

    for ax in &axes {
        let len = if ax.positive { arm_len } else { arm_len * 0.55 };
        // Screen +Y is downward in egui, whereas Fidget world +Y is upward
        let tip = egui::pos2(
            center.x + ax.dir_screen.x * len,
            center.y - ax.dir_screen.y * len,
        );

        let stroke_w = if ax.positive { 2.2_f32 } else { 1.2_f32 };
        painter.line_segment([center, tip], egui::Stroke::new(stroke_w, ax.color));

        if ax.positive {
            let cap_r = 8.5;
            let hovered = ui
                .input(|i| i.pointer.hover_pos())
                .map(|p| p.distance(tip) <= cap_r + 2.0)
                .unwrap_or(false);
            let fill = if hovered {
                egui::Color32::WHITE
            } else {
                ax.color
            };
            let text_col = if hovered {
                egui::Color32::BLACK
            } else {
                egui::Color32::from_rgb(15, 18, 22)
            };

            painter.circle_filled(tip, cap_r, fill);
            painter.text(
                tip,
                egui::Align2::CENTER_CENTER,
                ax.label,
                egui::FontId::proportional(10.5),
                text_col,
            );

            if let (Some(click_pos), Some((snap_yaw, snap_pitch))) =
                (pointer_clicked_pos, ax.snap_yaw_pitch)
            {
                if click_pos.distance(tip) <= cap_r + 2.0 {
                    *view = View3::from_components(cam_center, cam_scale, snap_yaw, snap_pitch);
                    snapped = true;
                }
            }
        } else {
            painter.circle_filled(tip, 2.5, ax.color);
        }
    }

    snapped
}
