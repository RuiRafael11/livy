//! Options that apply to every page, and removal of stored data.
use super::*;
use std::collections::HashSet;
use webview2_com::{
    ClearBrowsingDataCompletedHandler, GetNonDefaultPermissionSettingsCompletedHandler,
    SetPermissionStateCompletedHandler, take_pwstr,
};

pub struct Shared {
    pub protection: Cell<bool>,
    /// Sites where the user turned blocking off.
    pub exceptions: RefCell<HashSet<String>>,
    pub reputation: Cell<bool>,
    pub passwords: Cell<bool>,
    pub blocked: Cell<u64>,
    /// Hosts that presented an invalid certificate since Livy started.
    pub invalid: RefCell<HashSet<String>>,
}
impl Default for Shared {
    fn default() -> Self {
        Self {
            protection: Cell::new(true),
            exceptions: Default::default(),
            reputation: Cell::new(true),
            passwords: Cell::new(false),
            blocked: Cell::new(0),
            invalid: Default::default(),
        }
    }
}
pub fn host(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_owned)
}
impl Shared {
    pub fn load(&self, data: &Value) {
        self.protection.set(data["protection"] != false);
        self.reputation.set(data["reputation"] != false);
        self.passwords.set(data["passwords"] == true);
        *self.exceptions.borrow_mut() = data["exceptions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
    }
    pub fn shielded(&self, site: &str) -> bool {
        self.protection.get() && {
            let list = self.exceptions.borrow();
            list.is_empty() || !host(site).is_some_and(|h| list.contains(&h))
        }
    }
    pub fn certificate_failed(&self, url: &str) -> bool {
        let list = self.invalid.borrow();
        !list.is_empty() && host(url).is_some_and(|h| list.contains(&h))
    }
    pub fn apply(&self, view: &WebView) -> windows_core::Result<()> {
        unsafe {
            let settings = view.webview().Settings()?;
            settings
                .cast::<ICoreWebView2Settings4>()?
                .SetIsPasswordAutosaveEnabled(self.passwords.get())?;
            settings
                .cast::<ICoreWebView2Settings8>()?
                .SetIsReputationCheckingRequired(self.reputation.get())
        }
    }
}
/// Removes site data, cache and permissions, or only the saved passwords.
pub fn clear(view: &WebView, bus: Bus, passwords: bool) -> windows_core::Result<()> {
    let kinds = if passwords {
        COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE.0
    } else {
        COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0
    };
    unsafe {
        let profile = view.webview().cast::<ICoreWebView2_13>()?.Profile()?;
        if !passwords {
            let owner = profile.cast::<ICoreWebView2Profile4>()?;
            owner.clone().GetNonDefaultPermissionSettings(
                &GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(
                    move |_, list| {
                        let Some(list) = list else { return Ok(()) };
                        let mut n = 0;
                        list.Count(&mut n)?;
                        for i in 0..n {
                            let item = list.GetValueAtIndex(i)?;
                            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                            item.PermissionKind(&mut kind)?;
                            let mut origin = Default::default();
                            item.PermissionOrigin(&mut origin)?;
                            owner.SetPermissionState(
                                kind,
                                &windows_core::HSTRING::from(take_pwstr(origin)),
                                COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                                &SetPermissionStateCompletedHandler::create(Box::new(|_| Ok(()))),
                            )?;
                        }
                        Ok(())
                    },
                )),
            )?;
        }
        profile.cast::<ICoreWebView2Profile2>()?.ClearBrowsingData(
            COREWEBVIEW2_BROWSING_DATA_KINDS(kinds),
            &ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
                let _ = bus.send_event(json!(["cleared", passwords, result.is_ok()]));
                Ok(())
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exceptions_match_the_exact_site() {
        let s = Shared::default();
        assert!(s.shielded("https://example.org/"));
        s.load(&json!({"exceptions": ["example.org", 3]}));
        assert!(!s.shielded("https://example.org/a"));
        assert!(s.shielded("https://example.org.evil.test/"));
        assert!(s.shielded("https://evil.test/?example.org"));
        s.load(&json!({"protection": false}));
        assert!(!s.shielded("https://evil.test/"));
    }
    #[test]
    fn safe_defaults() {
        let s = Shared::default();
        s.load(&Value::Null);
        assert!(s.protection.get() && s.reputation.get() && !s.passwords.get());
    }
}
