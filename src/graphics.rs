//! Per-machine graphics preferences, including choices that span multiple core devices.
use crate::settings::MachineSettings;
use iris::{
    config::{GraphicsBoard, MachineConfig},
    dev::ng1::vc2_timings::NewportResolution,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub enum GraphicsChoice {
    #[cfg(iris_modern_models)]
    #[serde(rename = "none")]
    Serial,
    #[cfg(iris_modern_models)]
    #[serde(rename = "ir2:2rm")]
    Ir2Dual,
    #[cfg(iris_modern_models)]
    #[serde(rename = "ir2e:2rm")]
    Ir2eDual,
    #[serde(untagged)]
    Board(GraphicsBoard),
}

impl TryFrom<String> for GraphicsChoice {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        // Prismatic settings also accept names used by older IRIS command lines.
        let name = value.trim().to_ascii_lowercase().replace(['_', '-'], ":");
        let model = match name.as_str() {
            #[cfg(iris_modern_models)]
            "none" => return Ok(Self::Serial),
            #[cfg(iris_modern_models)]
            "ir2:2rm" | "ir2x2" => return Ok(Self::Ir2Dual),
            #[cfg(iris_modern_models)]
            "ir2e:2rm" => return Ok(Self::Ir2eDual),
            "xl" => "newport",
            "gr2" | "gr2:xz" => "xz",
            "gr2:elan" => "elan",
            "gr2:extreme" => "extreme",
            "impact:solid" | "solid:impact" => "solidimpact",
            "impact:high" | "high:impact" => "highimpact",
            "impact:max" | "max:impact" | "maximum:impact" | "maximumimpact" => "maximpact",
            "vpro:v6" | "vpro:v8" | "vpro:v10" | "vpro:v12" => &name[5..],
            "ir2:1rm" | "infinitereality2" => "ir2",
            "infinitereality3" => "ir3",
            name => name,
        };
        Ok(Self::Board(model.parse()?))
    }
}

impl GraphicsChoice {
    pub fn label(self) -> &'static str {
        match self {
            #[cfg(iris_modern_models)]
            Self::Serial => "None",
            #[cfg(iris_modern_models)]
            Self::Ir2Dual => "InfiniteReality2 (2 RM)",
            #[cfg(iris_modern_models)]
            Self::Ir2eDual => "InfiniteReality2E (2 RM)",
            #[cfg(iris_modern_models)]
            Self::Board(GraphicsBoard::Ir2) => "InfiniteReality2 (1 RM)",
            #[cfg(iris_modern_models)]
            Self::Board(GraphicsBoard::Ir2e) => "InfiniteReality2E (1 RM)",
            #[cfg(iris_modern_models)]
            Self::Board(GraphicsBoard::Ir3) => "InfiniteReality3 (1 RM)",
            Self::Board(model) => model.label(),
        }
    }

    #[cfg(iris_board_devices)]
    fn entry(self) -> Option<iris::devices::BoardConfig> {
        use iris::devices::BoardConfig;
        let (model, raster_managers) = match self {
            Self::Serial => return None,
            Self::Ir2Dual => (GraphicsBoard::Ir2, 2),
            Self::Ir2eDual => (GraphicsBoard::Ir2e, 2),
            Self::Board(board) => (board, 1),
        };
        Some(BoardConfig {
            raster_managers,
            ..BoardConfig::new(model)
        })
    }

    #[cfg(not(iris_board_devices))]
    fn legacy(self) -> GraphicsBoard {
        match self {
            #[cfg(iris_modern_models)]
            Self::Serial => GraphicsBoard::None,
            #[cfg(iris_modern_models)]
            Self::Ir2Dual => GraphicsBoard::Ir2x2,
            #[cfg(iris_modern_models)]
            Self::Ir2eDual => GraphicsBoard::Ir2ex2,
            Self::Board(board) => board,
        }
    }
}

pub fn configure(
    config: &mut MachineConfig,
    hardware: &MachineSettings,
    resolution: NewportResolution,
    state: &Path,
) -> Result<(), String> {
    let resolution = if hardware.newport() {
        resolution
    } else {
        NewportResolution::Guest
    };
    #[cfg(iris_board_devices)]
    {
        use iris::devices::{BoardConfig, ConfiguredDevice, DeviceModel};
        // O2 drives its integrated GBE; servers may have no graphics slot at all.
        if !hardware.profile.graphics_boards().is_empty() {
            let mut board = hardware.graphics_board().and_then(GraphicsChoice::entry);
            if let Some(b) = &mut board {
                b.resolution = resolution;
                if b.model.kona().is_some() {
                    b.flash = Some(
                        state
                            .join("graphics-flash.bin")
                            .to_str()
                            .ok_or("State paths must be UTF-8")?
                            .to_owned(),
                    );
                }
            }
            config.set_graphics(board);
        }
        if hardware.heads == 2 {
            config.devices.push(ConfiguredDevice::new(
                "gio0",
                DeviceModel::Board(BoardConfig {
                    resolution,
                    ..BoardConfig::default()
                }),
            ));
        }
    }
    #[cfg(not(iris_board_devices))]
    {
        let _ = state;
        config.graphics.board = hardware.graphics_board().map(GraphicsChoice::legacy);
        config.graphics.resolution = resolution;
        config.graphics.heads = hardware.heads;
    }
    Ok(())
}

#[cfg(test)]
pub fn selection(config: &MachineConfig) -> Option<GraphicsChoice> {
    #[cfg(iris_board_devices)]
    {
        config
            .graphics_entry()
            .map(|b| match (b.model, b.raster_managers) {
                (GraphicsBoard::Ir2, 2) => GraphicsChoice::Ir2Dual,
                (GraphicsBoard::Ir2e, 2) => GraphicsChoice::Ir2eDual,
                _ => GraphicsChoice::Board(b.model),
            })
    }
    #[cfg(not(iris_board_devices))]
    {
        config.graphics.board.and_then(|b| match b {
            #[cfg(iris_modern_models)]
            GraphicsBoard::None => None,
            #[cfg(iris_modern_models)]
            GraphicsBoard::Ir2x2 => Some(GraphicsChoice::Ir2Dual),
            #[cfg(iris_modern_models)]
            GraphicsBoard::Ir2ex2 => Some(GraphicsChoice::Ir2eDual),
            _ => Some(GraphicsChoice::Board(b)),
        })
    }
}

#[cfg(test)]
pub fn resolution(config: &MachineConfig) -> NewportResolution {
    #[cfg(iris_board_devices)]
    {
        config
            .graphics_entry()
            .map_or_else(Default::default, |b| b.resolution)
    }
    #[cfg(not(iris_board_devices))]
    {
        config.graphics.resolution
    }
}

#[cfg(test)]
pub fn heads(config: &MachineConfig) -> u8 {
    #[cfg(iris_board_devices)]
    {
        1 + u8::from(config.dual_head())
    }
    #[cfg(not(iris_board_devices))]
    {
        config.graphics.heads
    }
}

#[cfg(all(test, iris_modern_models))]
mod tests {
    use super::*;

    #[test]
    fn old_graphics_preferences_keep_their_hardware_selection() {
        for (name, choice) in [
            (
                "solidimpact",
                GraphicsChoice::Board(GraphicsBoard::SolidImpact),
            ),
            ("none", GraphicsChoice::Serial),
            ("ir2:2rm", GraphicsChoice::Ir2Dual),
            ("IR2_2RM", GraphicsChoice::Ir2Dual),
            ("VPro:V12", GraphicsChoice::Board(GraphicsBoard::V12)),
            (
                "maximum-impact",
                GraphicsChoice::Board(GraphicsBoard::MaxImpact),
            ),
            ("ir2e:2rm", GraphicsChoice::Ir2eDual),
        ] {
            let machine: MachineSettings = toml::from_str(&format!("graphics = '{name}'")).unwrap();
            assert_eq!(machine.graphics, Some(choice));
            let saved = toml::to_string(&machine).unwrap();
            assert_eq!(
                toml::from_str::<MachineSettings>(&saved).unwrap().graphics,
                machine.graphics
            );
        }
    }

    #[cfg(iris_board_devices)]
    #[test]
    fn both_newports_use_the_selected_resolution_and_kona_keeps_its_flash() {
        use iris::{config::MachineProfile, topology::DevicePlacement};
        let mut machine = MachineSettings {
            heads: 2,
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let size = NewportResolution::Res1024x768;
        let mut c = MachineConfig::default();
        configure(&mut c, &machine, size, dir.path()).unwrap();
        let placed = DevicePlacement::new(&c).unwrap();
        assert_eq!(placed.board().unwrap().resolution, size);
        assert_eq!(
            placed.heads().map(|b| b.resolution).collect::<Vec<_>>(),
            [size]
        );

        machine.profile = MachineProfile::Onyx2Ip27;
        machine.heads = 1;
        machine.graphics = Some(GraphicsChoice::Ir2eDual);
        let mut c = MachineConfig::default();
        c.machine.profile = machine.profile;
        configure(&mut c, &machine, size, dir.path()).unwrap();
        let placed = DevicePlacement::new(&c).unwrap();
        let board = placed.board().unwrap();
        assert_eq!(
            (board.model, board.raster_managers),
            (GraphicsBoard::Ir2e, 2)
        );
        assert_eq!(
            board.flash.as_deref().map(Path::new).unwrap(),
            dir.path().join("graphics-flash.bin")
        );
        assert!(!c.dual_head());
    }
}
