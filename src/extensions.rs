use super::*;
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
    take_pwstr,
};
use windows_core::HSTRING;

fn done(bus: &Bus, ok: bool) {
    let _ = bus.send_event(if ok {
        json!(["refresh"])
    } else {
        json!(["error", "O WebView2 recusou a alteração da extensão."])
    });
}
pub fn command(view: &WebView, bus: Bus, msg: Value) -> windows_core::Result<()> {
    unsafe {
        let profile = view
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?;
        if msg[0] == "install" || msg[0] == "review" {
            let path = PathBuf::from(msg[1].as_str().unwrap_or("").trim().trim_matches('"'));
            if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
                || !path.is_absolute()
                || !path.join("manifest.json").is_file()
            {
                let _ = bus.send_event(json!([
                    "error",
                    "Indica uma pasta local com manifest.json."
                ]));
                return Ok(());
            }
            let manifest = path.join("manifest.json");
            let parsed = fs::metadata(&manifest)
                .ok()
                .filter(|info| info.len() <= 1024 * 1024)
                .and_then(|_| fs::read(manifest).ok())
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
            let Some(data) = parsed.filter(|d| d["manifest_version"] == 3) else {
                let _ = bus.send_event(json!([
                    "error",
                    "É necessário um manifest.json válido, versão 3."
                ]));
                return Ok(());
            };
            let mut permissions = Vec::new();
            for key in [
                "permissions",
                "optional_permissions",
                "host_permissions",
                "optional_host_permissions",
            ] {
                if let Some(items) = data[key].as_array() {
                    permissions.extend(items.iter().filter_map(Value::as_str))
                }
            }
            if let Some(scripts) = data["content_scripts"].as_array() {
                for script in scripts {
                    if let Some(items) = script["matches"].as_array() {
                        permissions.extend(items.iter().filter_map(Value::as_str))
                    }
                }
            }
            let summary = json!([data["name"], data["version"], permissions]);
            if msg[0] == "review" {
                let _ = bus.send_event(json!(["manifest", msg[1], summary]));
                return Ok(());
            }
            if msg[2] != summary {
                let _ = bus.send_event(json!(["error", "As permissões mudaram. Revê a extensão."]));
                return Ok(());
            }
            return profile.AddBrowserExtension(
                &HSTRING::from(path.as_path()),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
                    move |result, ext| {
                        done(&bus, result.is_ok() && ext.is_some());
                        Ok(())
                    },
                )),
            );
        }
        profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
            Box::new(move |result, list| {
                if result.is_err() || list.is_none() {
                    done(&bus, false);
                    return Ok(());
                }
                let list = list.unwrap();
                let mut n = 0;
                list.Count(&mut n)?;
                let mut rows = vec![];
                for i in 0..n {
                    let ext = list.GetValueAtIndex(i)?;
                    let mut ptr = Default::default();
                    ext.Id(&mut ptr)?;
                    let id = take_pwstr(ptr);
                    ext.Name(&mut ptr)?;
                    let name = take_pwstr(ptr);
                    // WebView2 also enumerates its own internal PDF and clipboard components.
                    if matches!(
                        name.as_str(),
                        "Microsoft Clipboard Extension" | "Microsoft Edge PDF Viewer"
                    ) {
                        continue;
                    }
                    let mut on = Default::default();
                    ext.IsEnabled(&mut on)?;
                    if msg[1] == id {
                        let callback = bus.clone();
                        if msg[0] == "remove" {
                            return ext.Remove(&BrowserExtensionRemoveCompletedHandler::create(
                                Box::new(move |r| {
                                    done(&callback, r.is_ok());
                                    Ok(())
                                }),
                            ));
                        }
                        if msg[0] == "enable" {
                            return ext.Enable(
                                msg[2] == true,
                                &BrowserExtensionEnableCompletedHandler::create(Box::new(
                                    move |r| {
                                        done(&callback, r.is_ok());
                                        Ok(())
                                    },
                                )),
                            );
                        }
                    }
                    rows.push(json!([id, name, on.as_bool()]));
                }
                let _ = bus.send_event(json!(["extensions", rows]));
                Ok(())
            }),
        ))
    }
}
