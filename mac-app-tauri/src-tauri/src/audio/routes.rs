//! 设备目录只读。页面得到本次枚举的令牌，长期选择和实际设备 ID 留在本机。
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 只在用户明确选择时落盘。未知版本由 AppConfig 原样保留。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    version: u8,
    pub kind: String,
    backend: String,
    output_id: String,
    pub(super) input_id: Option<String>,
    pub display_name: String,
    /// Windows 的录音端与写入端名称不同。旧的 Mac 路由缺省为同名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Target {
    pub legacy: String,
    pub route: Option<Value>,
}

impl Target {
    pub fn saved(&self) -> Result<Option<Route>, AudioError> {
        let Some(raw) = &self.route else {
            return Ok(None);
        };
        if raw.get("kind").and_then(Value::as_str) == Some("unconfigured") {
            return Err(AudioError::Route(
                match std::env::consts::OS {
                    "linux" => "请选择 Remote Voice Mic 并点击“创建并自动启用”",
                    "windows" => "请选择 CABLE Input，未安装时请先安装 VB-CABLE 并重启",
                    _ => "请选择虚拟输出设备并点击“使用此设备”",
                }
                .into(),
            ));
        }
        let invalid = || AudioError::Route("音频路由无效，请重新选择".into());
        let route: Route = serde_json::from_value(raw.clone()).map_err(|_| invalid())?;
        if route.version != 1
            || route.output_id.is_empty()
            || !match (
                std::env::consts::OS,
                route.backend.as_str(),
                route.kind.as_str(),
            ) {
                ("macos", "coreaudio", "recommended" | "selected")
                | ("windows", "wasapi", "recommended" | "selected") => true,
                ("linux", "pulse", "managed") => route.output_id == "remote-voice-managed",
                _ => false,
            }
        {
            return Err(invalid());
        }
        Ok(Some(route))
    }

    pub fn device(&self) -> Result<cpal::Device, AudioError> {
        if let Some(saved) = self.saved()? {
            return find_saved(&saved, enumerate()?);
        }
        if !cfg!(target_os = "macos") {
            return Err(AudioError::Missing(
                "请先选择虚拟麦克风。Windows 需要安装 VB-CABLE 并启用两端".into(),
            ));
        }
        let (route, device) = legacy_output(
            enumerate()?
                .into_iter()
                .map(|(route, device)| (route.display_name.clone(), (route, device))),
            &self.legacy,
            true,
        )?;
        if route.display_name == "BlackHole 2ch" && route.input_id.is_none() {
            return Err(AudioError::Route(
                "无法核实旧 BlackHole 输入端，请重新选择".into(),
            ));
        }
        Ok(device)
    }
}

fn device_error(error: cpal::Error) -> AudioError {
    AudioError::Device(error.to_string())
}

/// 已选输出绝不回退到显示名。相同设备改名仍可用，推荐输入端丢失则停止。
fn find_saved<T>(saved: &Route, devices: Vec<(Route, T)>) -> Result<T, AudioError> {
    let mut matches = devices
        .into_iter()
        .filter(|(r, _)| r.output_id == saved.output_id);
    let (route, device) = matches
        .next()
        .ok_or_else(|| AudioError::Missing("已选设备缺失，请检查设备后重试".into()))?;
    if matches.next().is_some() {
        return Err(AudioError::Ambiguous("存在多个相同标识的输出设备".into()));
    }
    if route.input_id != saved.input_id || route.backend != saved.backend {
        return Err(AudioError::Route("音频路由已变化，请重新选择".into()));
    }
    Ok(device)
}

fn enumerate() -> Result<Vec<(Route, cpal::Device)>, AudioError> {
    if cfg!(target_os = "windows") {
        return windows_devices();
    }
    if !cfg!(target_os = "macos") {
        return Ok(vec![]);
    }
    let host = cpal::default_host();
    let inputs: Vec<_> = host
        .input_devices()
        .map_err(device_error)?
        .filter_map(|d| d.id().ok())
        .collect();
    let mut devices = Vec::new();
    for device in host.output_devices().map_err(device_error)? {
        let (Ok(id), Ok(desc)) = (device.id(), device.description()) else {
            continue;
        };
        if id.id().is_empty() || desc.name().trim().is_empty() || desc.name().chars().count() > 128
        {
            continue;
        }
        let standard = desc.name() == "BlackHole 2ch"
            && id.id() == "BlackHole2ch_UID"
            && inputs.iter().filter(|candidate| **candidate == id).count() == 1;
        devices.push((
            Route {
                version: 1,
                kind: "selected".into(),
                backend: "coreaudio".into(),
                output_id: id.to_string(),
                input_id: standard.then(|| id.to_string()),
                input_label: standard.then(|| desc.name().to_owned()),
                display_name: desc.name().to_owned(),
            },
            device,
        ));
    }
    if devices
        .iter()
        .filter(|(r, _)| r.display_name == "BlackHole 2ch")
        .count()
        == 1
    {
        for (route, _) in &mut devices {
            if route.input_id.is_some() {
                route.kind = "recommended".into();
            }
        }
    }
    Ok(devices)
}

/// 只识别标准单线缆，A/B、改名和厂商信息缺失都不自动建立两端关系。
fn vb_standard(name: &str, driver: Option<&str>, endpoint: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let driver = driver.unwrap_or_default().to_ascii_lowercase();
    (name == endpoint || name.starts_with(&format!("{endpoint} (")))
        && (name.contains("vb-audio virtual cable") || driver == "vb-audio virtual cable")
}

fn windows_devices() -> Result<Vec<(Route, cpal::Device)>, AudioError> {
    let host = cpal::default_host();
    let mut inputs = Vec::new();
    for device in host.input_devices().map_err(device_error)? {
        let (Ok(id), Ok(desc)) = (device.id(), device.description()) else {
            continue;
        };
        if vb_standard(desc.name(), desc.driver(), "cable output") {
            inputs.push((id.to_string(), desc.name().to_owned()));
        }
    }
    let mut outputs = Vec::new();
    for device in host.output_devices().map_err(device_error)? {
        let (Ok(id), Ok(desc)) = (device.id(), device.description()) else {
            continue;
        };
        if id.id().is_empty() || desc.name().trim().is_empty() || desc.name().chars().count() > 128
        {
            continue;
        }
        let standard = vb_standard(desc.name(), desc.driver(), "cable input");
        outputs.push((
            Route {
                version: 1,
                backend: "wasapi".into(),
                kind: "selected".into(),
                output_id: id.to_string(),
                display_name: desc.name().to_owned(),
                input_id: None,
                input_label: None,
            },
            device,
            standard,
        ));
    }
    let unique =
        outputs.iter().filter(|(_, _, standard)| *standard).count() == 1 && inputs.len() == 1;
    Ok(outputs
        .into_iter()
        .map(|(mut route, device, standard)| {
            if standard && unique {
                route.kind = "recommended".into();
                route.input_id = Some(inputs[0].0.clone());
                route.input_label = Some(inputs[0].1.clone());
            }
            (route, device)
        })
        .collect())
}

pub(crate) fn probe() -> Result<Vec<Route>, AudioError> {
    if cfg!(target_os = "linux") {
        return Ok(vec![Route {
            version: 1,
            backend: "pulse".into(),
            kind: "managed".into(),
            output_id: "remote-voice-managed".into(),
            display_name: "Remote Voice Mic".into(),
            input_id: Some("remote-voice-managed-mic".into()),
            input_label: Some("Remote Voice Mic".into()),
        }]);
    }
    Ok(enumerate()?.into_iter().map(|(route, _)| route).collect())
}

/// 目录项中的 route 不序列化，防止将系统标识当作客户端参数。
#[derive(Clone, Serialize)]
pub(crate) struct Candidate {
    id: String,
    label: String,
    input_label: Option<String>,
    kind: String,
    available: bool,
    needs_confirmation: bool,
    current: bool,
    #[serde(skip)]
    route: Route,
}

#[derive(Default, Clone, Serialize)]
pub(crate) struct Catalog {
    catalog_revision: u64,
    routes: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    catalog_revision: u64,
    id: String,
    kind: String,
    #[serde(default)]
    pub confirmed: bool,
    /// 独立应用路由时忽略页面旧快照中的连接与听写字段。
    #[serde(default)]
    pub audio_only: bool,
}

impl Catalog {
    pub fn refresh(&mut self, routes: Vec<Route>, target: &Target) {
        self.catalog_revision += 1;
        let current = target.saved().ok().flatten();
        self.routes = routes
            .iter()
            .map(|r| {
                let unique = routes.iter().filter(|d| d.output_id == r.output_id).count() == 1;
                let duplicate = routes
                    .iter()
                    .filter(|d| d.display_name == r.display_name)
                    .count()
                    > 1;
                let label = if duplicate {
                    use sha2::{Digest, Sha256};
                    let tag = hex::encode(Sha256::digest(r.output_id.as_bytes()));
                    format!("{} · {}", r.display_name, &tag[..6])
                } else {
                    r.display_name.clone()
                };
                Candidate {
                    id: hex::encode(rand::random::<[u8; 16]>()),
                    label,
                    kind: r.kind.clone(),
                    available: unique,
                    input_label: r.input_label.clone(),
                    needs_confirmation: r.kind != "recommended",
                    current: unique
                        && current.as_ref().is_some_and(|saved| {
                            saved.output_id == r.output_id && saved.input_id == r.input_id
                        }),
                    route: r.clone(),
                }
            })
            .collect();
    }

    pub fn resolve(
        &self,
        selection: &Selection,
        live: &[Route],
        talking: bool,
    ) -> Result<Route, &'static str> {
        let item = self
            .routes
            .iter()
            .find(|r| r.id == selection.id)
            .ok_or("catalog_changed")?;
        if self.catalog_revision != selection.catalog_revision
            || !item.available
            || item.kind != selection.kind
            || !live.contains(&item.route)
            || live
                .iter()
                .filter(|r| r.output_id == item.route.output_id)
                .count()
                != 1
        {
            return Err("catalog_changed");
        }
        if (talking || item.needs_confirmation) && !selection.confirmed {
            return Err("confirmation_required");
        }
        Ok(item.route.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn route(id: &str) -> Route {
        Route {
            version: 1,
            kind: "selected".into(),
            backend: "coreaudio".into(),
            output_id: id.into(),
            input_id: None,
            input_label: None,
            display_name: "同名".into(),
        }
    }
    #[test]
    fn catalog_rejects_stale_forged_or_unconfirmed_selection() {
        // 同名并非同设备；刷新、消失、伪造类型都不能绕过确认或把声音送给另一端。
        let mut c = Catalog::default();
        let list = vec![route("private-a"), route("private-b")];
        let target = Target {
            legacy: "同名".into(),
            route: None,
        };
        c.refresh(list.clone(), &target);
        assert_ne!(c.routes[0].label, c.routes[1].label);
        assert!(!serde_json::to_string(&c).unwrap().contains("private-"));
        let mut sel = Selection {
            catalog_revision: 1,
            id: c.routes[0].id.clone(),
            kind: "selected".into(),
            confirmed: false,
            audio_only: true,
        };
        assert_eq!(c.resolve(&sel, &list, false), Err("confirmation_required"));
        sel.confirmed = true;
        assert_eq!(c.resolve(&sel, &list, false).unwrap(), list[0]);
        assert_eq!(c.resolve(&sel, &list[1..], false), Err("catalog_changed"));
        sel.kind = "recommended".into();
        assert!(c.resolve(&sel, &list, false).is_err());
        sel.kind = "selected".into();
        c.refresh(list.clone(), &target);
        assert_eq!(c.resolve(&sel, &list, false), Err("catalog_changed"));
    }
    #[test]
    fn saved_id_never_falls_back_to_name_or_unknown_version() {
        // 名字相同、标识变化时阻断；旧版本配置保留原值供升级版本处理。
        let old = route("a");
        assert!(find_saved(&old, vec![(route("b"), 1)]).is_err());
        let mut renamed = old.clone();
        renamed.display_name = "更名".into();
        assert_eq!(find_saved(&old, vec![(renamed, 2)]).unwrap(), 2);
        let target = Target {
            legacy: "同名".into(),
            route: Some(serde_json::json!({"version":42,"extra":true})),
        };
        assert!(target.saved().is_err());
    }
}
