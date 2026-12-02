//! Update check/download/install coordination for `AppShell`.

use super::*;

impl AppShell {
    pub fn configure_updates(&mut self, enabled: bool, portable: bool, cx: &mut Context<Self>) {
        self.updates.enabled = enabled;
        self.updates.portable = portable;
        self.updates.status = if enabled {
            crate::UpdateStatusView::Checking
        } else {
            crate::UpdateStatusView::Disabled
        };
        self.sync_settings_panel(None, cx);
        cx.notify();
    }

    pub fn request_update_check(&mut self, cx: &mut Context<Self>) {
        if !self.updates.enabled
            || self.updates.pending_check.is_some()
            || self.updates.pending_download.is_some()
            || matches!(
                self.updates.status,
                crate::UpdateStatusView::Downloaded { .. }
            )
        {
            return;
        }
        let request_id = self.allocate_request_id();
        self.updates.pending_check = Some(request_id);
        self.updates.status = crate::UpdateStatusView::Checking;
        self.sync_settings_panel(None, cx);
        cx.emit(AppShellEvent::CheckForUpdatesRequested { request_id });
        cx.notify();
    }

    pub fn set_update_check_result(
        &mut self,
        request_id: RequestId,
        result: Result<Option<crate::UpdateOfferView>, String>,
        cx: &mut Context<Self>,
    ) {
        if self.updates.pending_check != Some(request_id) {
            return;
        }
        self.updates.pending_check = None;
        self.updates.status = match result {
            Ok(None) => crate::UpdateStatusView::Current,
            Ok(Some(offer)) => crate::UpdateStatusView::Available {
                version: offer.version,
                title: offer.title,
                notes: offer.notes,
                release_url: offer.release_url,
                installer_available: offer.installer_available,
            },
            Err(error) => crate::UpdateStatusView::Failed(error),
        };
        self.sync_settings_panel(None, cx);
        cx.notify();
    }

    pub fn request_update_download(&mut self, cx: &mut Context<Self>) {
        let crate::UpdateStatusView::Available {
            version,
            installer_available: true,
            ..
        } = &self.updates.status
        else {
            return;
        };
        if self.updates.portable || self.updates.pending_download.is_some() {
            return;
        }
        let version = version.clone();
        let request_id = self.allocate_request_id();
        self.updates.pending_download = Some(request_id);
        self.updates.status = crate::UpdateStatusView::Downloading {
            version,
            downloaded_bytes: 0,
            total_bytes: None,
        };
        self.sync_settings_panel(None, cx);
        cx.emit(AppShellEvent::DownloadUpdateRequested { request_id });
        cx.notify();
    }

    pub fn set_update_download_progress(
        &mut self,
        request_id: RequestId,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if self.updates.pending_download != Some(request_id) {
            return;
        }
        if let crate::UpdateStatusView::Downloading { version, .. } = &self.updates.status {
            let version = version.clone();
            self.updates.status = crate::UpdateStatusView::Downloading {
                version,
                downloaded_bytes,
                total_bytes,
            };
            self.sync_settings_panel(None, cx);
            cx.notify();
        }
    }

    pub fn set_update_download_result(
        &mut self,
        request_id: RequestId,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        if self.updates.pending_download != Some(request_id) {
            return;
        }
        self.updates.pending_download = None;
        self.updates.status = match result {
            Ok(version) => crate::UpdateStatusView::Downloaded { version },
            Err(error) => crate::UpdateStatusView::Failed(error),
        };
        self.sync_settings_panel(None, cx);
        cx.notify();
    }

    pub fn request_update_install(&mut self, cx: &mut Context<Self>) {
        if self.updates.portable
            || !matches!(
                self.updates.status,
                crate::UpdateStatusView::Downloaded { .. }
            )
        {
            return;
        }
        cx.emit(AppShellEvent::InstallUpdateRequested);
    }

    pub fn set_update_install_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.updates.status = crate::UpdateStatusView::Failed(error);
        self.sync_settings_panel(None, cx);
        cx.notify();
    }
}
