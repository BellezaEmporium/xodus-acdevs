use crate::app::GameLauncher;
use crate::models::game::Game;
use crate::sections::Page;
use crate::services::covers::Cover;
use crate::theme::{
    CARD_BORDER, CARD_FILL, GREEN, ICON_GAME_PASS, ICON_LIBRARY, ICON_STORE, MUTED, TEXT,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Image, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};

// WIP, BellezaEmporium 2026.
// Part of the Xodus UI & the Xodus Game Launcher, for Linux & macOS.

/// Mirrors the left padding added in `main_content`, so the page is centred in the free space.
const PAGE_PADDING: f32 = 44.0;
const CONTENT_MAX_WIDTH: f32 = 720.0;
const LOGO_SIZE: f32 = 96.0;
const TILE_GAP: f32 = 16.0;
const TILE_HEIGHT: f32 = 84.0;
const RESUME_HEIGHT: f32 = 132.0;
const CARD_RADIUS: u8 = 14;

impl GameLauncher {
    pub(crate) fn home_page(&mut self, ui: &mut egui::Ui) {
        ui.set_width((ui.available_width() - PAGE_PADDING).max(0.0));
        let top_space = (ui.ctx().content_rect().height() * 0.06).clamp(8.0, 64.0);

        ui.vertical_centered(|ui| {
            ui.add_space(top_space);
            self.home_hero(ui);

            let width = ui.available_width().min(CONTENT_MAX_WIDTH);
            ui.add_space(36.0);
            let resume = self
                .last_played
                .as_ref()
                .and_then(|path| self.games.iter().find(|game| &game.path == path))
                .cloned();
            match resume {
                Some(game) => {
                    if self.resume_card(ui, &game, width).clicked() {
                        self.selected_game = Some(game.path.clone());
                        self.navigate(Page::GameDetails);
                    }
                    ui.add_space(TILE_GAP);
                }
                None => {
                    ui.label(
                        RichText::new("Pick a game from your Library to get started.")
                            .size(15.0)
                            .color(MUTED),
                    );
                    ui.add_space(20.0);
                }
            }
            self.home_tiles(ui, width);
            ui.add_space(36.0);
        });
    }

    /// Logo over a soft green glow, the welcome title and the signed-in name.
    fn home_hero(&self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(LOGO_SIZE * 1.9), Sense::hover());
        let center = rect.center();
        // Stacked translucent discs approximate a radial glow.
        for step in 0..8 {
            let radius = LOGO_SIZE * 0.5 + 6.0 + step as f32 * 7.0;
            let alpha = 9 - step.min(8) as u8;
            ui.painter().circle_filled(
                center,
                radius,
                Color32::from_rgba_unmultiplied(105, 177, 62, alpha),
            );
        }
        if let Some(logo) = &self.login_logo {
            Image::new(logo).paint_at(ui, Rect::from_center_size(center, Vec2::splat(LOGO_SIZE)));
        }

        ui.add_space(4.0);
        ui.label(
            RichText::new("Welcome to Xodus")
                .font(FontId::proportional(40.0))
                .strong()
                .color(TEXT),
        );
        if let Some(user) = &self.user {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("Signed in as {}", user.username))
                    .size(16.0)
                    .color(MUTED),
            );
        }
    }

    /// "Continue playing" card: cover thumbnail, title, provider.
    fn resume_card(&mut self, ui: &mut egui::Ui, game: &Game, width: f32) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, RESUME_HEIGHT), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        let radius = CornerRadius::same(CARD_RADIUS);
        let painter = ui.painter().clone();

        painter.rect_filled(rect, radius, CARD_FILL);

        let inset = 14.0;
        let cover_rect = Rect::from_min_size(
            rect.min + Vec2::splat(inset),
            Vec2::new((RESUME_HEIGHT - inset * 2.0) / 1.5, RESUME_HEIGHT - inset * 2.0),
        );
        let cover_radius = CornerRadius::same(8);
        painter.rect_filled(cover_rect, cover_radius, Color32::from_rgb(46, 48, 52));
        let mut drawn = false;
        if let Some(source) = game.cover.as_deref()
            && let Cover::Ready(texture) = self.covers.get(source)
        {
            let size = texture.resolution_vec2();
            let scale = (cover_rect.width() / size.x).max(cover_rect.height() / size.y);
            let uv = Rect::from_center_size(
                egui::pos2(0.5, 0.5),
                cover_rect.size() / scale / size,
            );
            Image::new(texture)
                .uv(uv)
                .corner_radius(cover_radius)
                .paint_at(ui, cover_rect);
            drawn = true;
        }
        if !drawn {
            let initial = game
                .title
                .chars()
                .next()
                .map(|letter| letter.to_uppercase().to_string())
                .unwrap_or_default();
            painter.text(
                cover_rect.center(),
                Align2::CENTER_CENTER,
                initial,
                FontId::proportional(28.0),
                MUTED,
            );
        }

        let text_left = cover_rect.right() + 18.0;
        let text_width = (rect.right() - text_left - 110.0).max(40.0);
        painter.text(
            egui::pos2(text_left, cover_rect.top() + 8.0),
            Align2::LEFT_TOP,
            "CONTINUE PLAYING",
            FontId::proportional(12.0),
            GREEN,
        );
        let mut title = egui::text::LayoutJob::single_section(
            game.title.clone(),
            egui::text::TextFormat::simple(FontId::proportional(24.0), TEXT),
        );
        title.wrap.max_width = text_width;
        title.wrap.max_rows = 1;
        title.wrap.break_anywhere = true;
        let title = painter.layout_job(title);
        let title_pos = egui::pos2(text_left, cover_rect.top() + 30.0);
        let title_height = title.size().y;
        painter.galley(title_pos, title, TEXT);
        painter.text(
            title_pos + Vec2::new(0.0, title_height + 4.0),
            Align2::LEFT_TOP,
            game.provider.display_name(),
            FontId::proportional(14.0),
            MUTED,
        );

        // Pill on the right; the whole card is the click target.
        let pill = Rect::from_center_size(
            egui::pos2(rect.right() - 14.0 - 40.0, rect.center().y),
            Vec2::new(80.0, 34.0),
        );
        let pill_fill = if response.hovered() {
            GREEN
        } else {
            Color32::from_rgba_unmultiplied(105, 177, 62, 48)
        };
        let pill_text = if response.hovered() { Color32::BLACK } else { GREEN };
        painter.rect_filled(pill, CornerRadius::same(17), pill_fill);
        painter.text(
            pill.center(),
            Align2::CENTER_CENTER,
            "Open",
            FontId::proportional(14.0),
            pill_text,
        );

        let border = if response.hovered() { GREEN } else { CARD_BORDER };
        painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
        response
    }

    /// Quick links to the main sections, laid out as equal tiles.
    fn home_tiles(&mut self, ui: &mut egui::Ui, width: f32) {
        let installed = match self.games.len() {
            1 => "1 installed game".to_owned(),
            count => format!("{count} installed games"),
        };
        let tiles = [
            (ICON_LIBRARY, "Library", installed, Page::Library),
            (ICON_GAME_PASS, "Game Pass", "Not connected yet".to_owned(), Page::GamePass),
            (ICON_STORE, "Store", "Not connected yet".to_owned(), Page::Store),
        ];

        let (row, _) = ui.allocate_exact_size(Vec2::new(width, TILE_HEIGHT), Sense::hover());
        let tile_width = (width - TILE_GAP * (tiles.len() - 1) as f32) / tiles.len() as f32;
        let radius = CornerRadius::same(CARD_RADIUS);

        for (index, (icon, title, caption, page)) in tiles.into_iter().enumerate() {
            let rect = Rect::from_min_size(
                row.min + Vec2::new(index as f32 * (tile_width + TILE_GAP), 0.0),
                Vec2::new(tile_width, TILE_HEIGHT),
            );
            let response = ui
                .interact(rect, ui.scope_id().with(("home-tile", index)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let hovered = response.hovered();

            ui.painter().rect_filled(rect, radius, CARD_FILL);
            let icon_color = if hovered { GREEN } else { MUTED };
            if let Some(texture) = self.icons.get(icon) {
                Image::new(texture).tint(icon_color).paint_at(
                    ui,
                    Rect::from_center_size(
                        egui::pos2(rect.left() + 34.0, rect.center().y),
                        Vec2::splat(24.0),
                    ),
                );
            }
            ui.painter().text(
                egui::pos2(rect.left() + 62.0, rect.center().y - 2.0),
                Align2::LEFT_BOTTOM,
                title,
                FontId::proportional(17.0),
                TEXT,
            );
            ui.painter().text(
                egui::pos2(rect.left() + 62.0, rect.center().y + 2.0),
                Align2::LEFT_TOP,
                caption,
                FontId::proportional(12.5),
                MUTED,
            );
            let border = if hovered { GREEN } else { CARD_BORDER };
            ui.painter()
                .rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);

            if response.clicked() {
                self.navigate(page);
                if page == Page::Library {
                    self.refresh_library();
                }
            }
        }
    }
}
