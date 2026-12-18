//! Rokori account entry point.
//!
//! This UI opens Rokori's official sign-in page in the system browser.
//! The old platform-specific login controls are not part of this panel.
//! A verified Rokori app-session callback is not implemented yet, so returning
//! from the browser must not be presented as a completed sign-in.

use egui::RichText;
use crate::app::Editor;
use crate::account::client_snapshot;
pub use crate::account::SessionState;
use crate::studio_ui::theme;

#[path = "account_destination.rs"]
mod destination;
pub(crate) use destination::Picker;

impl Editor {
    pub fn account_window(&mut self, ctx: &egui::Context) {
        if self.game.account.open || self.cloud_upload_mode().is_some() {
            self.game.account.restore();
        }
        if self.game.account.take_changed() {
            self.cloud.forget_lists();
            self.start.forget_lists();
        }
        if self.game.account.open {
            self.game.rokori_account.restore();
            self.game.rokori_account.poll();
            if self.game.rokori_account.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            self.account_popover(ctx);
        }
        self.roblox_destination_window(ctx);
    }

    /// The account dropdown under the top-right account button.
    fn account_popover(&mut self, ctx: &egui::Context) {
        const W: f32 = 300.0;
        let button = self.ui_rects.get("account").copied();
        let screen = ctx.content_rect();
        let pos = match button {
            Some(r) => egui::pos2((r.max.x - W).max(screen.min.x + 8.0), r.max.y + 6.0),
            None => egui::pos2(screen.max.x - W - 8.0, screen.min.y + 40.0),
        };
        let pal = theme::current();
        let frame = egui::Frame::new()
            .fill(pal.popup_bg)
            .stroke(egui::Stroke::new(1.0, pal.border))
            .corner_radius(10.0)
            .shadow(egui::epaint::Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: egui::Color32::from_black_alpha(if pal.is_light { 45 } else { 110 }),
            });
        let shown = egui::Popup::new(
            egui::Id::new("account_popover"), ctx.clone(), pos, egui::LayerId::background(),
        )
        .kind(egui::PopupKind::Menu)
        .align_alternatives(&[])
        .frame(frame)
        .show(|ui| {
            ui.set_width(W);
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            self.account_contents(ui);
        })
        .expect("account popup is open");

        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !shown.response.rect.contains(p) && !button.is_some_and(|b| b.contains(p))
                })
        });
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if outside || esc {
            self.game.account.open = false;
        }
    }

    fn account_contents(&mut self, ui: &mut egui::Ui) {
        let pal = theme::current();
        let status_text = self.game.rokori_account.status_label();
        let connected = self.game.rokori_account.connected();
        let mut disconnect_clicked = false;

        pad(ui, 14.0, 14.0, |ui| {
            ui.horizontal(|ui| {
                icon_plate(ui, "user", 44.0);
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.add_space(3.0);
                    ui.label(RichText::new("Rokori account").size(15.0).strong().color(pal.text));
                    ui.add_space(3.0);
                    ui.label(RichText::new(status_text).size(12.0).color(pal.text_muted));
                });
            });
        });
        divider(ui);

        pad(ui, 14.0, 12.0, |ui| {
            ui.label(RichText::new("Sign in to Rokori").size(13.0).strong().color(pal.text));
            ui.add_space(6.0);
            ui.label(
                RichText::new("Continue in your browser using the official Rokori sign-in page.")
                    .size(11.5)
                    .color(pal.text_muted),
            );
            ui.add_space(12.0);

            let sign_in = ui.add(
                egui::Button::new(
                    RichText::new("Sign in from browser").color(pal.text_on_accent),
                )
                .fill(pal.accent)
                .corner_radius(8.0)
                .min_size(egui::vec2(ui.available_width(), 34.0)),
            );

            if sign_in.clicked() {
                crate::browser::open_url(ui.ctx(), "https://www.rokori.com/welcome");
            }

            if connected {
                ui.add_space(8.0);
                if ui.button("Sign out of Rokori").clicked() {
                    disconnect_clicked = true;
                }
            } else {
                ui.add_space(10.0);
                ui.label(
                    RichText::new(
                        "Browser sign-in still needs an official app handoff before it can connect automatically.",
                    )
                    .size(11.0)
                    .color(pal.warning),
                );
            }
        });
        if disconnect_clicked {
            self.game.rokori_account.disconnect();
        }
    }

    /// Paints a neutral account icon until Rokori session support is connected.
    pub(crate) fn paint_account_avatar(&mut self, ui: &egui::Ui, r: egui::Rect) {
        let pal = theme::current();
        ui.painter().circle_filled(r.center(), r.width() * 0.5, pal.pill_bg);
        ui.painter().circle_stroke(
            r.center(),
            r.width() * 0.5,
            egui::Stroke::new(1.0, pal.border),
        );
        rustudio_engine::ti::paint(ui.painter(), r.shrink(5.0), "user", pal.text);
    }
}

/// A section with side and vertical padding.
fn pad(ui: &mut egui::Ui, x: f32, y: f32, f: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(x as i8, y as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            f(ui);
        });
}

fn divider(ui: &mut egui::Ui) {
    let pal = theme::current();
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, pal.divider);
}

/// A round plate with a neutral account icon.
fn icon_plate(ui: &mut egui::Ui, icon: &str, size: f32) {
    let pal = theme::current();
    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), size * 0.5, pal.card);
    ui.painter().circle_stroke(r.center(), size * 0.5, egui::Stroke::new(1.0, pal.border));
    rustudio_engine::ti::paint(ui.painter(), r.shrink(size * 0.25), icon, pal.text_muted);
}
