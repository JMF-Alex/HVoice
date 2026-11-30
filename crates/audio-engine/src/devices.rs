use cpal::traits::{DeviceTrait, HostTrait};

use crate::EngineError;

/// A device as shown to the user. `id` is cpal's stable `DeviceId` string, safe to persist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub fn list_input_devices() -> Result<Vec<DeviceInfo>, EngineError> {
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.id().ok());
    Ok(collect(host.input_devices()?, default))
}

pub fn list_output_devices() -> Result<Vec<DeviceInfo>, EngineError> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| d.id().ok());
    Ok(collect(host.output_devices()?, default))
}

fn collect(
    devices: impl Iterator<Item = cpal::Device>,
    default: Option<cpal::DeviceId>,
) -> Vec<DeviceInfo> {
    devices
        // A device that vanishes mid-enumeration is skipped, not fatal.
        .filter_map(|d| {
            let id = d.id().ok()?;
            let name = device_name(&d);
            Some(DeviceInfo {
                is_default: default.as_ref() == Some(&id),
                id: id.to_string(),
                name,
            })
        })
        .collect()
}

/// `None` means the system default device.
pub(crate) fn find_device(
    host: &cpal::Host,
    id: Option<&str>,
    input: bool,
) -> Result<cpal::Device, EngineError> {
    match id {
        Some(id) => id
            .parse::<cpal::DeviceId>()
            .ok()
            .and_then(|parsed| host.device_by_id(&parsed))
            .ok_or_else(|| EngineError::DeviceNotFound(id.to_string())),
        None if input => {
            let default = host
                .default_input_device()
                .ok_or(EngineError::NoDefaultDevice("input"))?;
            if !is_virtual_cable(&device_name(&default)) {
                return Ok(default);
            }
            // Recording the cable we write into would loop the mix back on itself
            // (VB-CABLE's installer makes itself the default mic).
            let real = host
                .input_devices()?
                .find(|d| !is_virtual_cable(&device_name(d)));
            log::warn!("default mic is the virtual cable; using a real mic instead");
            real.ok_or(EngineError::NoDefaultDevice("input"))
        }
        None => host
            .default_output_device()
            .ok_or(EngineError::NoDefaultDevice("output")),
    }
}

fn device_name(d: &cpal::Device) -> String {
    d.description()
        .map(|desc| desc.name().to_string())
        .or_else(|_| d.id().map(|id| id.to_string()))
        .unwrap_or_default()
}

/// VB-CABLE endpoints ("CABLE Output (VB-Audio Virtual Cable)" etc.).
pub fn is_virtual_cable(name: &str) -> bool {
    name.contains("VB-Audio")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vb_cable() {
        assert!(is_virtual_cable("CABLE Output (VB-Audio Virtual Cable)"));
        assert!(!is_virtual_cable("Micrófono (Realtek(R) Audio)"));
    }
}
