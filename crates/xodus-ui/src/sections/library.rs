use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Image, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
    text::{LayoutJob, TextFormat},
};

use crate::app::GameLauncher;
use crate::models::game::Game;
use crate::sections::Page;
use crate::services::covers::{Cover, CoverLoader};
use crate::theme::{CARD_BORDER, CARD_FILL, GREEN, MUTED, TEXT};

// WIP, BellezaEmporium 2026.
// Part of the Xodus UI & the Xodus Game Launcher, for Linux & macOS.

const CARD_GAP: f32 = 20.0;
const CARD_MIN_WIDTH: f32 = 200.0;
/// Cover height / width. Xbox poster art is 2:3 (1.5); use 1.0 for square box art.
const COVER_ASPECT: f32 = 1.5;
const CARD_RADIUS: u8 = 10;
const CARD_CAPTION_HEIGHT: f32 = 46.0;
/// Space kept free on the right of the grid (the page already pads the left).
const PAGE_RIGHT_PADDING: f32 = 44.0;

impl GameLauncher {
    pub(crate) fn library_page(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Library")
                .font(FontId::proportional(36.0))
                .strong()
                .color(TEXT),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("Installed games in {}", self.games_directory))
                .size(14.0)
                .color(MUTED),
        );
        ui.add_space(20.0);

        if self.games.is_empty() {
            ui.label(
                RichText::new("No installed games found.")
                    .size(18.0)
                    .color(TEXT),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("Remote Xbox ownership is not connected yet. Xodus games are detected when their folder contains .xodus-streaming.msixvc.")
                    .size(14.0)
                    .color(MUTED),
            );
        }

        let available = (ui.available_width() - PAGE_RIGHT_PADDING).max(CARD_MIN_WIDTH);
        let columns =
            (((available + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).floor() as usize).max(1);
        let card_width = (available - CARD_GAP * (columns - 1) as f32) / columns as f32;
        let cover_height = card_width * COVER_ASPECT;

        let mut opened = None;
        for row in self.games.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = CARD_GAP;
                for game in row {
                    let response =
                        game_card(ui, &mut self.covers, game, card_width, cover_height);
                    if response.clicked() {
                        opened = Some(game.path.clone());
                    }
                }
            });
            ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
        }
        if let Some(path) = opened {
            self.selected_game = Some(path);
            self.navigate(Page::GameDetails);
        }

        if let Some(Err(message)) = &self.settings_feedback {
            ui.label(
                RichText::new(message)
                    .size(14.0)
                    .color(Color32::from_rgb(255, 130, 130)),
            );
        }
    }
}

/// One cover card: the cover art with rounded corners, the title and provider underneath.
fn game_card(
    ui: &mut egui::Ui,
    covers: &mut CoverLoader,
    game: &Game,
    width: f32,
    cover_height: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, cover_height + CARD_CAPTION_HEIGHT),
        Sense::click(),
    );
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let cover_rect = Rect::from_min_size(rect.min, Vec2::new(width, cover_height));
    let radius = CornerRadius::same(CARD_RADIUS);

    ui.painter().rect_filled(cover_rect, radius, CARD_FILL);

    let mut load_error = None;
    let mut cover_drawn = false;
    if let Some(source) = game.cover.as_deref() {
        match covers.get(source) {
            Cover::Ready(texture) => {
                // Fill the card and crop the overflow, so any art ratio looks right.
                let texture_size = texture.resolution_vec2();
                let scale = (cover_rect.width() / texture_size.x)
                    .max(cover_rect.height() / texture_size.y);
                let uv = Rect::from_center_size(
                    egui::pos2(0.5, 0.5),
                    cover_rect.size() / scale / texture_size,
                );
                Image::new(texture)
                    .uv(uv)
                    .corner_radius(radius)
                    .paint_at(ui, cover_rect);
                cover_drawn = true;
            }
            Cover::Loading => {}
            Cover::Failed(error) => load_error = Some(error.to_owned()),
        }
    }
    if !cover_drawn {
        // Placeholder: the title's first letter until the art arrives (or if it never does).
        let initial = game
            .title
            .chars()
            .next()
            .map(|letter| letter.to_uppercase().to_string())
            .unwrap_or_default();
        ui.painter().text(
            cover_rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(48.0),
            MUTED,
        );
    }

    let border = if response.hovered() { GREEN } else { CARD_BORDER };
    ui.painter().rect_stroke(
        cover_rect,
        radius,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let mut title = LayoutJob::single_section(
        game.title.clone(),
        TextFormat::simple(FontId::proportional(15.0), TEXT),
    );
    title.wrap.max_width = width;
    title.wrap.max_rows = 1;
    title.wrap.break_anywhere = true;
    let title = ui.painter().layout_job(title);
    let caption_top = cover_rect.left_bottom() + Vec2::new(2.0, 10.0);
    let provider_top = caption_top + Vec2::new(0.0, title.size().y + 2.0);
    ui.painter().galley(caption_top, title, TEXT);
    ui.painter().text(
        provider_top,
        Align2::LEFT_TOP,
        game.provider.display_name(),
        FontId::proportional(12.0),
        MUTED,
    );

    match load_error {
        Some(error) => response.on_hover_text(format!("Could not load the cover: {error}")),
        None => response,
    }
}
