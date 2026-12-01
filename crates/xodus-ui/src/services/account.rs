use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use xodus::models::secrets::Token;
use xodus::tokens::TokenManager;
use serde_json::Value;

// WIP, BellezaEmporium 2026.
// Part of the Xodus UI & the Xodus Game Launcher, for Linux & macOS.

// Talks to the xodus crate directly. The interactive Microsoft sign-in still
// goes through `xodus-cli login` (its webview needs its own event loop, which
// cannot share a process with egui), but both programs read and write the same
// keychain entries through `TokenManager`, so everything after that is shared.

const SISU_CLIENT_ID: &str = "000000004424da1f";
const SISU_TITLE_ID: i64 = 704208617;

/// Relying party whose XSTS token carries the gamertag (`gtg`) claim.
const GAMERTAG_RELYING_PARTY: &str = "http://xboxlive.com";
const PROFILE_SETTINGS_URL: &str = 
    "https://profile.xboxlive.com/users/me/profile/settings?settings=Gamertag";

/// Opens the system keychain and returns the shared token manager.
pub(crate) fn open_token_manager() -> Result<TokenManager, String> {
    xodus::secrets::init_secrets()
        .map_err(|error| format!("Could not open the system keychain: {error}"))?;
    Ok(TokenManager::with_keychain_and_memory())
}

/// Microsoft account name of the stored login, if the keychain holds a session.
pub(crate) fn stored_account(tokens: &TokenManager) -> Option<String> {
    tokens.get_user_sts_token().ok()?;
    tokens.get_user().ok().map(|user| user.username)
}

/// Removes the stored login. The device identity is kept so signing in again is quick.
pub(crate) fn logout(tokens: &TokenManager) -> Result<(), String> {
    tokens
        .remove_persistent()
        .map_err(|error| format!("Could not log out: {error}"))
}

/// Looks the gamertag up on a worker thread and wakes egui when it is done.
pub(crate) fn spawn_gamertag_lookup(
    tokens: TokenManager,
    ctx: egui::Context,
) -> Receiver<Result<String, String>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(lookup_gamertag(&tokens));
        ctx.request_repaint();
    });
    receiver
}

fn lookup_gamertag(tokens: &TokenManager) -> Result<String, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;

    runtime.block_on(async {
        let client = reqwest::Client::builder()
            .user_agent(format!("xodus-ui/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| error.to_string())?;

        xodus::tokens::device::ensure_device_credentials(&client, tokens)
            .await
            .map_err(|error| format!("device credentials: {error}"))?;

        let (_, sisu, _) = xodus::auth::do_sisu(&client, tokens, SISU_CLIENT_ID, SISU_TITLE_ID)
            .await
            .map_err(|error| format!("Xbox sign-in: {error}"))?;

        let xsts = sisu.authorization_token;
        let claims = xsts
            .display_claims
            .as_ref()
            .and_then(|claims| claims.xui.first())
            .ok_or_else(|| "the Xbox token carries no user claims".to_owned())?;

        if let Some(gamertag) = claims.get("gtg").or_else(|| claims.get("mgt")) {
            return Ok(gamertag.clone());
        }

        // The XSTS token carries no `gtg` claim, so ask the profile service instead.
        // No gamertag claim in the token, so ask the profile service instead.
        let user_hash = claims
            .get("uhs")
            .ok_or_else(|| "the Xbox token carries no user hash".to_owned())?;
        let response = client
            .get(PROFILE_SETTINGS_URL)
            .header("Authorization", format!("XBL3.0 x={user_hash};{}", xsts.token))
            .header("x-xbl-contract-version", "2")
            .send()
            .await
            .map_err(|error| format!("profile request: {error}"))?
            .error_for_status()
            .map_err(|error| format!("profile request: {error}"))?;
        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|error| format!("profile response: {error}"))?;

        body.pointer("/profileUsers/0/settings")
            .and_then(serde_json::Value::as_array)
            .and_then(|settings| settings.iter().find(|setting| setting["id"] == "Gamertag"))
            .and_then(|setting| setting["value"].as_str())
            .map(str::to_owned)
            .ok_or_else(|| "the profile response has no Gamertag setting".to_owned())
    })
}
