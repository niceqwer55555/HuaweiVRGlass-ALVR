use alvr_gui_common::theme;
use alvr_packets::{FirewallRulesAction, ServerRequest};
use eframe::{
    egui::{Grid, Layout, RichText, Ui},
    emath::Align,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const DRIVER_UPDATE_INTERVAL: Duration = Duration::from_secs(1);

pub enum InstallationTabRequest {
    OpenSetupWizard,
    ServerRequest(ServerRequest),
}

pub struct InstallationTab {
    drivers: Vec<PathBuf>,
    last_update_instant: Instant,
    bundled_driver_status: Option<String>,
}

impl InstallationTab {
    pub fn new() -> Self {
        Self {
            drivers: vec![],
            last_update_instant: Instant::now(),
            bundled_driver_status: None,
        }
    }

    pub fn update_drivers(&mut self, list: Vec<PathBuf>) {
        self.drivers = list;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_bundled_driver_status(&mut self, status: crate::steamvr_launcher::BundledDriverStatus) {
        self.bundled_driver_status = Some(if status.is_healthy() {
            format!("[正常] {}", status.describe())
        } else {
            format!("[注意] {}", status.describe())
        });
    }

    pub fn ui(&mut self, ui: &mut Ui) -> Vec<InstallationTabRequest> {
        let mut requests = vec![];

        let now = Instant::now();
        if now > self.last_update_instant + DRIVER_UPDATE_INTERVAL {
            requests.push(InstallationTabRequest::ServerRequest(
                ServerRequest::GetDriverList,
            ));

            self.last_update_instant = now;
        }

        ui.vertical_centered_justified(|ui| {
            if ui.button("运行设置向导").clicked() {
                requests.push(InstallationTabRequest::OpenSetupWizard);
            }
            ui.columns(2, |ui| {
                if ui[0].button("添加防火墙规则").clicked() {
                    requests.push(InstallationTabRequest::ServerRequest(
                        ServerRequest::FirewallRules(FirewallRulesAction::Add),
                    ));
                }
                if ui[1].button("移除防火墙规则").clicked() {
                    requests.push(InstallationTabRequest::ServerRequest(
                        ServerRequest::FirewallRules(FirewallRulesAction::Remove),
                    ));
                }
            });

            theme::card_frame(ui.ctx())
                .fill(theme::palette(ui.ctx()).surface)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(5.0);
                        ui.label(RichText::new("已注册的 SteamVR 驱动").size(18.0));
                    });

                    Grid::new(0).num_columns(2).show(ui, |ui| {
                        for driver_path in &self.drivers {
                            ui.horizontal(|ui| {
                                ui.add_space(5.0);
                                ui.label(driver_path.to_string_lossy());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("移除").clicked() {
                                    requests.push(InstallationTabRequest::ServerRequest(
                                        ServerRequest::UnregisterDriver(driver_path.clone()),
                                    ));
                                }
                            });
                            ui.end_row();
                        }
                    });

                    if ui.button("注册 ALVR 驱动").clicked() {
                        requests.push(InstallationTabRequest::ServerRequest(
                            ServerRequest::RegisterAlvrDriver,
                        ));
                    }
                });

                #[cfg(not(target_arch = "wasm32"))]
                theme::card_frame(ui.ctx())
                    .fill(theme::palette(ui.ctx()).surface)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(5.0);
                            ui.label(RichText::new("驱动冲突检查").size(18.0));
                            ui.label(
                                "SteamVR 运行时自带的旧 ALVR 驱动会抢在外置驱动前面加载，导致服务端无法启动。",
                            );
                        });
                        ui.vertical_centered(|ui| {
                            if let Some(status) = &self.bundled_driver_status {
                                ui.label(RichText::new(status).size(13.0));
                            }
                            if ui.button("检查并修复驱动冲突").clicked() {
                                self.set_bundled_driver_status(
                                    crate::steamvr_launcher::reconcile_bundled_alvr_driver(),
                                );
                            }
                        });
                    });
        });

        requests
    }
}
