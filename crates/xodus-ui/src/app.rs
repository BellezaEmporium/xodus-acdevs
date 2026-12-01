use eframe::egui::{self, TextureHandle};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use xodus::tokens::TokenManager;

use crate::models::game::Game;
use crate::models::session::{Session, User};
use crate::sections::Page;
use crate::services::account;
use crate::services::assets::{load_svg_texture, load_texture};
use crate::services::covers::CoverLoader;
use crate::services::games::{discover_games, launch_game};
use crate::state::auth::AuthState;
use crate::state::settings::{Settings, load_settings, save_settings};
use crate::theme::*;

pub struct GameLauncher {
    pub(crate) user: Option<User>,
    pub(crate) page: Page,
    pub(crate) auth: AuthState,
    pub(crate) login_background: Option<TextureHandle>,
    pub(crate) login_logo: Option<TextureHandle>,
    pub(crate) login_result: Option<Receiver<Result<(), String>>>,
    /// Shared keychain access; `None` when the system keychain could not be opened.
    pub(crate) tokens: Option<TokenManager>,
    pub(crate) covers: CoverLoader,
    pub(crate) gamertag_result: Option<Receiver<Result<String, String>>>,
    /// Why the gamertag could not be loaded; the account name is shown instead.
    pub(crate) gamertag_error: Option<String>,
    pub(crate) operation_result: Option<Receiver<Result<String, String>>>,
    pub(crate) icons: HashMap<&'static str, TextureHandle>,
    pub(crate) games: Vec<Game>,
    pub(crate) selected_game: Option<PathBuf>,
    pub(crate) games_directory: String,
    pub(crate) wine_path: String,
    pub(crate) wine_prefix: String,
    pub(crate) last_played: Option<PathBuf>,
    pub(crate) settings_feedback: Option<Result<String, String>>,
    pub(crate) pending_game: Option<PathBuf>,
}

impl GameLauncher {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Assets are embedded so the binary does not depend on the working directory.
        let icons = [
            (ICON_HOME, include_bytes!("../../../assets/Icon/home.svg") as &[u8]),
            (ICON_LIBRARY, include_bytes!("../../../assets/Icon/library.svg")),
            (ICON_GAME_PASS, include_bytes!("../../../assets/Icon/game-pass.svg")),
            (ICON_STORE, include_bytes!("../../../assets/Icon/store.svg")),
            (ICON_SETTINGS, include_bytes!("../../../assets/Icon/settings.svg")),
        ]
        .into_iter()
        .filter_map(|(key, bytes)| {
            load_svg_texture(&cc.egui_ctx, key, bytes).map(|texture| (key, texture))
        })
        .collect();

        let login_background = load_texture(
            &cc.egui_ctx,
            "login-background",
            include_bytes!("../../../assets/SocialCard/SocialCard1280.jpg"),
        );
        let login_logo = load_texture(
            &cc.egui_ctx,
            "login-logo",
            include_bytes!("../../../assets/Icon/Icon256.png"),
        );
        let (settings, settings_feedback) = match load_settings() {
            Ok(settings) => (settings, None),
            Err(error) => (
                Settings::defaults(),
                Some(Err(format!("Could not load settings: {error}"))),
            ),
        };
        let (games, settings_feedback) = match discover_games(Path::new(&settings.games_directory))
        {
            Ok(games) => (games, settings_feedback),
            Err(error) => (
                Vec::new(),
                Some(Err(format!("Could not read games folder: {error}"))),
            ),
        };

        let (tokens, keychain_error) = match account::open_token_manager() {
            Ok(tokens) => (Some(tokens), None),
            Err(error) => (None, Some(error)),
        };
        let stored_account = tokens.as_ref().and_then(account::stored_account);

        let mut launcher = Self {
            games,
            user: None,
            page: Page::Home,
            auth: AuthState::LoggedOut,
            login_background,
            login_logo,
            login_result: None,
            tokens,
            covers: CoverLoader::new(cc.egui_ctx.clone()),
            gamertag_result: None,
            gamertag_error: None,
            operation_result: None,
            icons,
            games_directory: settings.games_directory,
            wine_path: settings.wine_path,
            wine_prefix: settings.wine_prefix,
            last_played: settings.last_played,
            selected_game: None,
            settings_feedback,
            pending_game: None,
        };

        // Restore the login stored in the keychain so it survives restarts.
        if let Some(error) = keychain_error {
            launcher.auth = AuthState::Error(error);
        } else if let Some(account_name) = stored_account {
            launcher.sign_in(account_name, &cc.egui_ctx);
        }
        launcher
    }

    pub fn is_logged_in(&self) -> bool {
        matches!(self.auth, AuthState::LoggedIn(_))
    }

    /// Marks the user as signed in and starts looking up their gamertag.
    pub(crate) fn sign_in(&mut self, account_name: String, ctx: &egui::Context) {
        let user = User {
            username: account_name,
            avatar: None,
        };
        self.user = Some(user.clone());
        self.auth = AuthState::LoggedIn(Session {
            user: Some(user),
            token: None,
        });
        self.page = Page::Home;
        self.gamertag_error = None;
        if let Some(tokens) = self.tokens.clone() {
            self.gamertag_result = Some(account::spawn_gamertag_lookup(tokens, ctx.clone()));
        }
    }

    pub(crate) fn log_out(&mut self) {
        let result = match self.tokens.as_ref() {
            Some(tokens) => account::logout(tokens),
            None => Ok(()),
        };
        match result {
            Ok(()) => {
                self.user = None;
                self.gamertag_result = None;
                self.auth = AuthState::LoggedOut;
                self.page = Page::Home;
            }
            Err(error) => self.settings_feedback = Some(Err(error)),
        }
    }

    pub(crate) fn poll_gamertag_result(&mut self) {
        let result = match self.gamertag_result.as_ref() {
            Some(receiver) => match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err("the gamertag lookup ended without a result".to_owned()))
                }
            },
            None => None,
        };
        let Some(result) = result else {
            return;
        };
        self.gamertag_result = None;

        match result {
            Ok(gamertag) => {
                if let Some(user) = self.user.as_mut() {
                    user.username = gamertag.clone();
                }
                if let AuthState::LoggedIn(session) = &mut self.auth
                    && let Some(user) = session.user.as_mut()
                {
                    user.username = gamertag;
                }
            }
            // The Microsoft account name stays as the display name.
            Err(error) => {
                eprintln!("Could not load the gamertag: {error}");
                self.gamertag_error = Some(error);
            }
        }
    }

    /// Switches page and drops feedback that belonged to the previous one.
    pub fn navigate(&mut self, page: Page) {
        if self.page != page {
            self.settings_feedback = None;
        }
        self.page = page;
    }

    pub fn save_settings(&mut self) -> bool {
        if self.games_directory.trim().is_empty() {
            self.settings_feedback = Some(Err("Enter an installed games folder path.".to_owned()));
            return false;
        }
        match save_settings(&Settings {
            games_directory: self.games_directory.clone(),
            wine_path: self.wine_path.clone(),
            wine_prefix: self.wine_prefix.clone(),
            last_played: self.last_played.clone(),
        }) {
            Ok(()) => {
                self.settings_feedback = Some(Ok("Settings saved.".to_owned()));
                true
            }
            Err(error) => {
                self.settings_feedback = Some(Err(format!("Could not save settings: {error}")));
                false
            }
        }
    }

    pub fn refresh_library(&mut self) {
        match discover_games(Path::new(&self.games_directory)) {
            Ok(games) => {
                self.games = games;
                self.settings_feedback =
                    Some(Ok(format!("Found {} installed game(s).", self.games.len())));
            }
            Err(error) => {
                self.settings_feedback = Some(Err(format!("Could not read games folder: {error}")));
            }
        }
    }

    pub fn start_operation(
        &mut self,
        operation: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> bool {
        if self.operation_result.is_some() {
            return false;
        }
        let (sender, receiver) = mpsc::channel();
        self.operation_result = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(operation());
        });
        true
    }

    pub fn start_game(&mut self, path: PathBuf, executable: Option<String>) {
        let wine = self.wine_path.clone();
        let prefix = self.wine_prefix.clone();
        let path_for_command = path.clone();
        let started = self.start_operation(move || {
            launch_game(&path_for_command, executable.as_deref(), &wine, &prefix)
        });
        if started {
            self.pending_game = Some(path);
        }
    }

    pub fn poll_operation_result(&mut self) {
        let result = match self.operation_result.as_ref() {
            Some(receiver) => match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(
                    "The background operation ended without a result.".to_owned(),
                )),
            },
            None => None,
        };

        let Some(result) = result else {
            return;
        };
        self.operation_result = None;

        if result.is_ok()
            && let Some(path) = self.pending_game.take()
        {
            self.last_played = Some(path);
            if !self.save_settings() {
                return;
            }
        } else {
            self.pending_game = None;
        }
        self.settings_feedback = Some(result);
    }
}

impl eframe::App for GameLauncher {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_login_result(&ctx);
        self.poll_gamertag_result();
        self.covers.poll();
        self.poll_operation_result();

        if matches!(
            self.auth,
            AuthState::LoggingIn { .. } | AuthState::Refreshing
        ) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.operation_result.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        if !self.is_logged_in() {
            self.login_page(ui);
            return;
        }

        self.render_shell(ui);
    }
}
