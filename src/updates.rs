use eframe::egui;
use serde::Deserialize;
use std::{
    process::Command,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

const DEFAULT_UPDATE_URL: &str = "https://freeloid.com/api/v1/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: u32,
    pub tag: String,
    pub download_url: String,
    pub release_url: Option<String>,
    pub release_notes: Option<String>,
}

#[derive(Deserialize)]
struct LatestResponse {
    version: u32,
    #[serde(default)]
    tag: String,
    download_url: String,
    #[serde(default)]
    release_url: Option<String>,
    #[serde(default)]
    release_notes: Option<String>,
}

pub fn app_version() -> u32 {
    env!("FREELOID_VERSION")
        .parse()
        .expect("FREELOID_VERSION must be a positive integer")
}

fn update_url() -> String {
    std::env::var("FREELOID_UPDATE_URL")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_UPDATE_URL.to_owned())
}

fn platform_name() -> Option<&'static str> {
    match std::env::consts::OS {
        "linux" => Some("linux"),
        "windows" => Some("windows"),
        _ => None,
    }
}

fn parse_latest_response(body: &str, current: u32) -> Result<Option<UpdateInfo>, String> {
    let payload: LatestResponse = serde_json::from_str(body)
        .map_err(|error| crate::i18n::trf("Upd.InvalidResponse", &[&error.to_string()]))?;
    let download_url = payload.download_url.trim().to_owned();
    if download_url.is_empty() {
        return Err(crate::i18n::tr("Upd.EmptyDownloadUrl").into());
    }
    if !(download_url.starts_with("https://") || download_url.starts_with("http://")) {
        return Err(crate::i18n::tr("Upd.UnsupportedDownloadUrl").into());
    }
    let info = UpdateInfo {
        version: payload.version,
        tag: payload.tag,
        download_url,
        release_url: payload
            .release_url
            .map(|url| url.trim().to_owned())
            .filter(|url| url.starts_with("https://") || url.starts_with("http://")),
        release_notes: payload
            .release_notes
            .map(|notes| notes.trim().to_owned())
            .filter(|notes| !notes.is_empty()),
    };
    Ok((info.version > current).then_some(info))
}

pub fn check_for_update(current: u32) -> Result<Option<UpdateInfo>, String> {
    if std::env::var_os("FREELOID_DISABLE_UPDATE_CHECK").is_some() {
        return Ok(None);
    }
    let Some(platform) = platform_name() else {
        return Ok(None);
    };
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|error| crate::i18n::trf("Upd.ClientFailed", &[&error.to_string()]))?;
    let response = client
        .get(update_url())
        .query(&[
            ("platform", platform),
            ("arch", std::env::consts::ARCH),
            ("channel", "stable"),
        ])
        .header("Accept", "application/json")
        .header("User-Agent", format!("Freeloid/{}", app_version()))
        .send()
        .map_err(|error| crate::i18n::trf("Upd.NetworkError", &[&error.to_string()]))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(crate::i18n::trf(
            "Upd.HttpStatus",
            &[&response.status().to_string()],
        ));
    }
    let body = response
        .text()
        .map_err(|error| crate::i18n::trf("Upd.ReadResponse", &[&error.to_string()]))?;
    parse_latest_response(&body, current)
}

fn open_external_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(crate::i18n::tr("Upd.RefuseNonHttp").into());
    }
    let mut command = if cfg!(target_os = "windows") {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", url]);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(url);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Error(String),
}

impl Default for UpdateState {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Default)]
pub struct UpdateChecker {
    receiver: Option<Receiver<Result<Option<UpdateInfo>, String>>>,
    state: UpdateState,
    window_open: bool,
    manual_pending: bool,
}

impl UpdateChecker {
    pub fn start(&mut self, manual: bool) {
        if self.receiver.is_some() {
            self.manual_pending |= manual;
            if manual {
                self.state = UpdateState::Checking;
            }
            return;
        }
        self.manual_pending = manual;
        self.state = UpdateState::Checking;
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        crate::platform::spawn_worker("update-check", move || {
            crate::platform::delay_automatic_update_check(manual);
            let result = check_for_update(app_version());
            let _ = sender.send(result);
        });
    }

    pub fn open_window(&mut self) {
        self.window_open = true;
        self.start(true);
    }

    pub fn poll(&mut self, ctx: &egui::Context, status: &mut String) {
        let Some(receiver) = self.receiver.as_ref() else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(crate::i18n::tr("Upd.WorkerStopped").into()))
            }
        };
        let Some(result) = result else {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        };
        self.receiver = None;
        let manual = std::mem::take(&mut self.manual_pending);
        match result {
            Ok(Some(info)) => {
                if manual {
                    *status = crate::i18n::trf("Upd.StatusAvailable", &[&info.version.to_string()]);
                }
                self.state = UpdateState::Available(info);
                self.window_open = true;
            }
            Ok(None) => {
                if manual {
                    *status = crate::i18n::trf("Upd.StatusUpToDate", &[&app_version().to_string()]);
                }
                self.state = UpdateState::UpToDate;
            }
            Err(error) => {
                if manual {
                    *status = crate::i18n::tr("Upd.StatusCheckFailed").into();
                }
                if self.window_open || manual {
                    self.state = UpdateState::Error(error);
                } else {
                    self.state = UpdateState::Idle;
                }
            }
        }
    }

    pub fn show_window(&mut self, ctx: &egui::Context, status: &mut String) {
        if !self.window_open {
            return;
        }
        let mut close = false;
        let mut request_check = false;
        let mut download_url = None;
        let mut release_url = None;
        egui::Window::new(crate::i18n::tr("Upd.Title"))
            .id(egui::Id::unique("updates_modal"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(430.)
            .show(ctx, |ui| {
                ui.set_min_width(410.);
                ui.horizontal(|ui| {
                    ui.heading(crate::i18n::tr("Upd.Title"));
                    let button_size = egui::vec2(32., 32.);
                    ui.add_space((ui.available_width() - button_size.x).max(0.));
                    if ui
                        .add_sized(
                            button_size,
                            egui::Button::new(egui::RichText::new("×").size(24.))
                                .corner_radius(egui::CornerRadius::same(7)),
                        )
                        .on_hover_text(crate::i18n::tr("App.Close"))
                        .clicked()
                    {
                        close = true;
                    }
                });
                ui.separator();
                ui.label(crate::i18n::trf(
                    "Upd.InstalledVersion",
                    &[&app_version().to_string()],
                ));
                ui.add_space(10.);
                match &self.state {
                    UpdateState::Idle => {
                        ui.label(crate::i18n::tr("Upd.Idle"));
                    }
                    UpdateState::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(crate::i18n::tr("Upd.Checking"));
                        });
                    }
                    UpdateState::UpToDate => {
                        ui.label(
                            egui::RichText::new(crate::i18n::trf(
                                "Upd.UpToDate",
                                &[&app_version().to_string()],
                            ))
                            .strong(),
                        );
                    }
                    UpdateState::Available(info) => {
                        ui.label(
                            egui::RichText::new(crate::i18n::trf(
                                "Upd.Available",
                                &[&info.version.to_string()],
                            ))
                            .strong(),
                        );
                        ui.label(crate::i18n::trf(
                            "Upd.InstalledNew",
                            &[&app_version().to_string(), &info.version.to_string()],
                        ));
                        if let Some(notes) = info.release_notes.as_deref() {
                            let mut preview: String =
                                notes.lines().take(4).collect::<Vec<_>>().join("\n");
                            if preview.chars().count() > 240 {
                                preview = preview.chars().take(240).collect::<String>() + "…";
                            }
                            if !preview.is_empty() {
                                ui.add_space(4.);
                                ui.label(egui::RichText::new(preview).small());
                            }
                        }
                        ui.add_space(8.);
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::tr("Upd.Download")).clicked() {
                                download_url = Some(info.download_url.clone());
                                close = true;
                            }
                            if info.release_url.is_some()
                                && ui.button(crate::i18n::tr("Upd.ReleaseNotes")).clicked()
                            {
                                release_url = info.release_url.clone();
                            }
                        });
                    }
                    UpdateState::Error(error) => {
                        ui.colored_label(
                            egui::Color32::from_rgb(0xF2, 0xC9, 0x4C),
                            crate::i18n::tr("Upd.CouldNotCheck"),
                        );
                        ui.label(crate::i18n::tr("Upd.CheckInternet"));
                        ui.add_space(4.);
                        ui.label(
                            egui::RichText::new(crate::i18n::error_text(error))
                                .small()
                                .weak(),
                        );
                    }
                }
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !matches!(self.state, UpdateState::Checking),
                            egui::Button::new(crate::i18n::tr("Upd.CheckButton")),
                        )
                        .clicked()
                    {
                        request_check = true;
                    }
                    if ui.button(crate::i18n::tr("App.Close")).clicked() {
                        close = true;
                    }
                });
            });
        if let Some(url) = download_url
            && let Err(error) = open_external_url(&url)
        {
            let detail = crate::i18n::error_text(&error);
            *status = crate::i18n::trf("Upd.StatusDownloadPage", &[&detail]);
        }
        if let Some(url) = release_url
            && let Err(error) = open_external_url(&url)
        {
            let detail = crate::i18n::error_text(&error);
            *status = crate::i18n::trf("Upd.StatusReleasePage", &[&detail]);
        }
        if request_check {
            self.start(true);
            *status = crate::i18n::tr("Upd.Checking").into();
        }
        if close {
            self.window_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_versions_compare_as_plain_integers() {
        assert_eq!(app_version(), 1);
        let newer = parse_latest_response(
            r#"{"version": 2, "tag": "v2", "download_url": "https://freeloid.com/download/linux-latest"}"#,
            1,
        )
        .unwrap();
        assert_eq!(newer.unwrap().version, 2);
        assert!(
            parse_latest_response(
                r#"{"version": 1, "tag": "v1", "download_url": "https://freeloid.com/download/linux-latest"}"#,
                1,
            )
            .unwrap()
            .is_none()
        );
        assert!(
            parse_latest_response(
                r#"{"version": 123, "tag": "v123", "download_url": "https://freeloid.com/download/linux-latest"}"#,
                1,
            )
            .unwrap()
            .is_some()
        );
    }

    #[test]
    fn update_response_rejects_bad_download_urls() {
        assert!(
            parse_latest_response(
                r#"{"version": 2, "download_url": "javascript:alert(1)"}"#,
                1
            )
            .is_err()
        );
        assert!(parse_latest_response(r#"{"version": 2}"#, 1).is_err());
    }
}
