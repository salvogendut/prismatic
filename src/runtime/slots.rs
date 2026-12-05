//! Translate saved Prismatic expansion preferences into IRIS device placements.
use super::{RuntimeSettings, Value};
use iris::{
    config::{MachineConfig, MachineProfile, NvmeConfig, ScsiDeviceConfig},
    dev::xio_pci::Kind,
    devices::{ConfiguredDevice, DeviceModel},
};

pub(super) fn owns(key: &str) -> bool {
    key == "tezro.audio"
        || ["xio_board.", "nvme.", "fibre_channel."]
            .iter()
            .any(|p| key.starts_with(p))
}

fn device(model: DeviceModel, at: Option<String>, name: Option<String>) -> ConfiguredDevice {
    ConfiguredDevice {
        device: model,
        at,
        name,
        default: false,
    }
}

// Read placements directly: older slot-based cores expose nvme(), whereas
// newer cores expose nvmes(). Every configured disk still needs validation.
pub(super) fn nvmes(cfg: &MachineConfig) -> impl Iterator<Item = &NvmeConfig> {
    cfg.devices.iter().filter_map(|entry| match &entry.device {
        DeviceModel::Nvme(disk) => Some(disk),
        _ => None,
    })
}

impl RuntimeSettings {
    fn number(&self, key: &str) -> i64 {
        match self.0.get(key) {
            Some(Value::Int(n)) => *n,
            _ => 0,
        }
    }

    fn disk_flags(&self, key: &str) -> (bool, bool) {
        let on = |suffix| self.0.get(&format!("{key}.{suffix}")) != Some(&Value::Bool(false));
        (on("overlay"), on("write_cache"))
    }

    fn card_slot(&self, cfg: &mut MachineConfig, key: &str) -> String {
        let board = self.number(&format!("{key}.board"));
        let slot = self.number(&format!("{key}.slot"));
        let mut at = format!("board{board}/pci0");
        if slot != 0 {
            at.push_str(&format!("/{slot}"));
        }
        if self.enabled(&format!("{key}.bridge")) {
            let name = format!("{key}_bridge");
            cfg.devices
                .push(device(DeviceModel::PciBridge, Some(at), Some(name.clone())));
            at = format!("{name}/pci0/0");
        }
        at
    }

    pub(super) fn apply_slots(&self, cfg: &mut MachineConfig) -> Result<(), String> {
        let profile = cfg.machine.profile;
        let octane = profile == MachineProfile::OctaneIp30;
        if profile == MachineProfile::TezroIp53 && self.enabled("tezro.audio") {
            cfg.set_device("ice1724", true);
        }
        if octane {
            let mut boards = 0;
            for i in 0..5 {
                let prefix = format!("xio_board.{i}");
                let kind = match self.text(&format!("{prefix}.kind")) {
                    "" | "off" => continue,
                    "pci-shoehorn" => Kind::Shoehorn,
                    "pci-cage" => Kind::Cage,
                    value => return Err(format!("Unknown XIO board {value}")),
                };
                if boards != i {
                    return Err("Populate XIO boards in order".into());
                }
                boards += 1;
                let widget = self.number(&format!("{prefix}.widget"));
                let at = (widget != 0).then(|| format!("xio{widget}"));
                cfg.devices.push(device(
                    DeviceModel::XioBoard(kind),
                    at,
                    Some(format!("board{i}")),
                ));
            }
        }
        let path = self.text("nvme.path");
        if !path.is_empty() && (octane || profile == MachineProfile::O2Ip32) {
            let at = octane.then(|| self.card_slot(cfg, "nvme"));
            let (overlay, write_cache) = self.disk_flags("nvme");
            let nvme = NvmeConfig {
                path: path.into(),
                overlay,
                write_cache,
            };
            cfg.devices.push(device(DeviceModel::Nvme(nvme), at, None));
        }
        if octane
            || matches!(
                profile,
                MachineProfile::Origin3200Ip35 | MachineProfile::Onyx3000Ip35
            )
        {
            let mut fc_added = false;
            for id in 0..=125 {
                let prefix = format!("fibre_channel.disk.{id}");
                let path = self.text(&format!("{prefix}.path"));
                if path.is_empty() {
                    continue;
                }
                if octane && !fc_added {
                    let at = self.card_slot(cfg, "fibre_channel");
                    cfg.devices
                        .push(device(DeviceModel::Qla2200, Some(at), Some("fc".into())));
                    fc_added = true;
                }
                let card = if octane { "fc" } else { "xio15/pci0/1" };
                let (overlay, write_cache) = self.disk_flags(&prefix);
                let disk = ScsiDeviceConfig {
                    path: path.into(),
                    overlay,
                    write_cache,
                    ..Default::default()
                };
                #[cfg(iris_loop_slot_path)]
                let slot = iris::slot_path::MachineSlotPath::root()
                    .loop_id(id)
                    .to_string();
                #[cfg(not(iris_loop_slot_path))]
                let slot = format!("l{id}");
                cfg.devices.push(device(
                    DeviceModel::Scsi(disk),
                    Some(format!("{card}/{slot}")),
                    None,
                ));
            }
        }
        Ok(())
    }
}
