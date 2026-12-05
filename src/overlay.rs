use crate::checkpoints::Operation as CheckpointOperation;
#[cfg(iris_slot_devices)]
use crate::compat::ScsiTopology;
use crate::disk_image::{Format as DiskFormat, Request as DiskRequest};
use crate::expert::{Field as ExpertField, Page};
use crate::extensions::{Field as ExtensionsField, Page as ExtensionsPage};
use crate::media::{MediaKind, Medium};
use crate::network::{Field, Folder, Interface, Page as NetworkPage};
use crate::settings::{Settings, WindowScale};
use crate::storage::{Action, Operation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    NextMachine,
    Reset,
    Backspace,
    SelectAll,
    Options,
    Escape,
    Enter,
    Left,
    Right,
    PreviousTopic,
    NextTopic,
    Up,
    Down,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Media,
    Advanced,
    Network,
    Extensions,
    About,
}

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Media => "Media",
            Self::Advanced => "Advanced",
            Self::Network => "Network",
            Self::Extensions => "Extensions",
            Self::About => "About",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    Unsaved {
        choice: usize,
    }, // Save, Discard, Cancel
    Quit {
        confirm: bool,
    },
    Restart {
        confirm: bool,
    },
    Media {
        id: u8,
        choice: usize,
    },
    Firmware {
        choice: usize,
    }, // Choose, Clear, Cancel
    Reset {
        confirm: bool,
    },
    Folder {
        folder: Folder,
        choice: usize,
    },
    Storage {
        slot: u8,
        cd: bool,
        choice: usize,
    },
    Checkpoint {
        operation: CheckpointOperation,
        confirm: bool,
    },
    Action {
        operation: Operation,
        confirm: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Save(Settings),
    Restart(Settings),
    Pick { id: u8, kind: MediaKind },
    PickDiskDestination,
    CreateDisk(DiskRequest),
    CancelDiskCreation,
    PickProm,
    PickUrl { id: u8, url: String },
    CancelMedia,
    Quit,
    Reset,
    PickFolder(Folder),
    ListInterfaces,
    Storage(Operation),
    RunAction(Action),
    RuntimeStatus,
    Checkpoint(CheckpointOperation, String),
}

pub struct Session {
    pub draft: Settings,
    original: Settings,
    pub tab: Tab,
    pub row: usize,
    media_controller: u8,
    storage_index: usize,
    pub runtime_index: usize,
    pub advanced_page: Page,
    pub extensions_page: ExtensionsPage,
    pub checkpoint: String,
    pub network_page: NetworkPage,
}

impl Session {
    pub fn subtabs(&self) -> Vec<(&'static str, bool)> {
        match self.tab {
            Tab::Network => NetworkPage::ALL
                .iter()
                .map(|&page| (page.label(), page == self.network_page))
                .collect(),
            Tab::Advanced => Page::ALL
                .iter()
                .map(|&page| (page.label(), page == self.advanced_page))
                .collect(),
            Tab::Extensions => ExtensionsPage::ALL
                .iter()
                .map(|&page| (page.label(), page == self.extensions_page))
                .collect(),
            _ => vec![],
        }
    }

    fn select_subtab(&mut self, index: usize) -> bool {
        let changed = match self.tab {
            Tab::Network => NetworkPage::ALL.get(index).is_some_and(|&page| {
                let changed = self.network_page != page;
                self.network_page = page;
                changed
            }),
            Tab::Advanced => Page::ALL.get(index).is_some_and(|&page| {
                let changed = self.advanced_page != page;
                self.advanced_page = page;
                changed
            }),
            Tab::Extensions => ExtensionsPage::ALL.get(index).is_some_and(|&page| {
                let changed = self.extensions_page != page;
                self.extensions_page = page;
                changed
            }),
            _ => false,
        };
        if changed {
            self.runtime_index = 0;
            self.row = 0;
        }
        changed
    }

    pub fn dirty(&self) -> bool {
        self.draft != self.original
    }

    pub fn tabs(&self) -> Vec<Tab> {
        if self.draft.tinker {
            vec![
                Tab::General,
                Tab::Media,
                Tab::Advanced,
                Tab::Network,
                Tab::Extensions,
                Tab::About,
            ]
        } else {
            vec![Tab::General, Tab::Media, Tab::About]
        }
    }

    fn media_controllers(&self) -> u8 {
        self.draft.machine.profile.scsi_controllers().max(
            if self.draft.media.devices.keys().any(|&slot| slot >= 17) {
                2
            } else {
                1
            },
        )
    }

    fn media_targets(&self) -> u8 {
        self.draft
            .media
            .devices
            .keys()
            .filter(|&&slot| slot / 16 == self.media_controller)
            .map(|&slot| slot % 16)
            .max()
            .unwrap_or(0)
            .max(self.draft.machine.profile.max_scsi_id())
    }

    pub fn media_slot(&self) -> Option<u8> {
        (self.row < self.media_targets() as usize)
            .then_some(self.media_controller * 16 + self.row as u8 + 1)
    }

    /// Indy factory placement is a guide, independent of the attached media type.
    pub fn media_placement_hint(&self) -> &'static str {
        match self.media_slot() {
            Some(1) => {
                "Indy convention: primary system disk; the usual IRIX boot target is dksc(0,1,0)."
            }
            Some(2) => "Indy convention: second hard disk for additional data or scratch storage.",
            Some(3) => {
                "Indy convention: optional 21 MB floptical drive. Floptical emulation is not available; disk/CD images can use this ID."
            }
            Some(4) => {
                "Indy convention: tape backup drive. Tape emulation is not available; disk/CD images can use this ID."
            }
            Some(5) => {
                "Indy convention: open for additional storage or other supported SCSI devices."
            }
            Some(6) => "Indy convention: CD-ROM drive for IRIX installation and recovery media.",
            Some(7) => {
                "Indy convention: usually unused. The controller uses ID 0; ID 7 remains available for a device."
            }
            Some(_) => {
                "No fixed role on this target. Choose any supported device on an unused ID on this bus."
            }
            None => "Each controller has its own target IDs. Enter switches the bus shown above.",
        }
    }

    pub fn storage_slot(&self) -> Option<u8> {
        let count = self.draft.media.devices.len();
        if count == 0 {
            None
        } else {
            self.draft
                .media
                .devices
                .keys()
                .nth(self.storage_index % count)
                .copied()
        }
    }

    /// One policy for drawing and input: unavailable rows remain navigable so
    /// their explanation is visible, but cannot change drafts or launch actions.
    pub fn unavailable(&self, row: usize) -> Option<&'static str> {
        use crate::compat as c;
        if self.tab == Tab::Extensions
            && let ExtensionsPage::Runtime(topic) = self.extensions_page
        {
            return crate::runtime::fields(topic, self.runtime_index, &self.draft.machine)
                .get(row)
                .and_then(|f| f.unavailable);
        }
        if self.tab == Tab::Media
            && self.draft.machine.fibre_only()
            && self.draft.media.devices.is_empty()
        {
            return Some(
                "This platform uses Fibre Channel; configure it in Extensions > Disks (enable Tinker first).",
            );
        }
        if self.tab == Tab::Extensions
            && self.extensions_page == ExtensionsPage::Storage
            && self.draft.machine.native_storage()
        {
            return Some(
                "Live storage/scratch operations require Iris frontend bus hooks; configure boot media in Media.",
            );
        }
        if self.tab == Tab::Extensions
            && self.extensions_page == ExtensionsPage::Storage
            && row == 8
            && (!cfg!(iris_scsi_write_cache)
                || self
                    .storage_slot()
                    .is_none_or(|id| self.draft.media.devices[&id].kind != MediaKind::Disk))
        {
            return Some("Select a hard disk on a core with write-cache support.");
        }
        match (self.tab, row) {
            (Tab::General, 12 | 13)
                if !crate::settings::MachineSettings::LEGACY_PROFILES
                    .contains(&self.draft.machine.profile) =>
            {
                Some(
                    "PROM environment presets are not available for this platform. Use its firmware console; saved preferences are retained.",
                )
            }
            (Tab::Extensions, 3)
                if self.extensions_page == ExtensionsPage::Hardware && !cfg!(iris_cpu_parts) =>
            {
                Some("Exact processor parts require a newer Iris core.")
            }
            (Tab::Extensions, 4)
                if self.extensions_page == ExtensionsPage::Hardware
                    && !self.draft.machine.numa() =>
            {
                Some("Node population is fixed on this platform.")
            }
            #[cfg(iris_vino_device)]
            (Tab::Extensions, 0..=2)
                if self.extensions_page == ExtensionsPage::Devices
                    && self.draft.machine.profile != iris::config::MachineProfile::IndyIp24
                    && self.draft.advanced.extensions.vino == crate::extensions::Source::Off =>
            {
                Some("Select Indy to attach a camera to the VINO video input.")
            }
            (Tab::Extensions, _)
                if self.extensions_page == ExtensionsPage::Devices
                    && !self.draft.machine.legacy_devices() =>
            {
                Some("Choose Indy for VINO capture, or Indy or Indigo2 for DaynaPort and Ultra64.")
            }
            (Tab::General, 14 | 15) if !crate::headless::AVAILABLE => {
                Some("Headless guests require Unix and IRIS's headless-device and serial APIs.")
            }
            (Tab::General, 3 | 13) if self.draft.machine.headless => {
                Some("Headless guests have no keyboard and always use the serial console.")
            }
            (Tab::General, 10 | 11) if !c::AUDIO => Some(
                "This Iris build has no frontend audio output API. Saved audio preferences are retained.",
            ),
            (Tab::General, 12 | 13) if !c::PROM => Some(
                "This Iris build has no PROM preset API. Use the PROM command monitor; saved presets are retained.",
            ),
            (Tab::Advanced, 6) if self.advanced_page == Page::Core && !c::DIAGNOSTICS => Some(
                "This Iris build writes diagnostics directly to the console; screen/off routing is unavailable.",
            ),
            (Tab::Advanced, row) if self.advanced_page == Page::Performance => match row {
                1 if !iris::build_features::IDLE_PAUSE => {
                    Some("Idle parking requires an Iris build with idle-pause.")
                }
                2..=5 if !c::AFFINITY => Some(
                    "This Iris build has no per-machine host affinity API. Saved core preferences are retained.",
                ),
                6 if !iris::build_features::JITV2 => {
                    Some("JIT compiler workers require a build with jitv2.")
                }
                7 if !c::JIT_CACHE => {
                    Some("JIT disk caching requires jitv2 and Iris's per-machine cache API.")
                }
                8 if !c::SGIEMU_OPTIMIZATIONS => Some(
                    "This Iris build has no SGIEmu optimization toggle. The saved preference is retained.",
                ),
                _ => None,
            },
            (Tab::Advanced, row) if self.advanced_page == Page::Connections => match row {
                9 | 11 | 13 if !cfg!(iris_platform_serial) => {
                    Some("This Iris core lacks frontend routing for platform serial ports.")
                }
                9..=14 if (row - 9) / 2 >= self.draft.machine.platform_serial_lines() => {
                    Some("This serial connection is not fitted to the selected model.")
                }
                1 | 3
                    if !c::SERIAL
                        || (!cfg!(iris_platform_serial)
                            && self.draft.machine.platform_serial_lines() > 0) =>
                {
                    Some(
                        "This Iris build supports TCP serial only. PTY/Off preferences are retained; unsupported routes use TCP at the saved ports (0 for automatic).",
                    )
                }
                5 if !c::GDB => Some(
                    "This Iris build has no owned GDB service API, or was built with lightning.",
                ),
                6 | 7 if !c::VNC => Some(
                    "This Iris build has no VNC service lifecycle API suitable for embedded machines.",
                ),
                _ => None,
            },
            (Tab::Advanced, 1..=3) if self.advanced_page == Page::Developer && !c::TRACE => {
                Some("Boot tracing requires perfetto and Iris's owned tracing lifecycle API.")
            }
            (Tab::Extensions, 0..=6)
                if self.extensions_page == ExtensionsPage::Devices && !c::DEVICES =>
            {
                Some(
                    "This Iris build lacks the optional-device lifecycle APIs needed by Prismatic.",
                )
            }
            (Tab::Extensions, 2 | 3)
                if self.extensions_page == ExtensionsPage::Checkpoints
                    && self.draft.network.mode == crate::network::NetMode::Stream =>
            {
                Some(
                    "Checkpoints cannot restore a private network peer; return to NAT after installation.",
                )
            }
            (Tab::Extensions, 2 | 3)
                if self.extensions_page == ExtensionsPage::Checkpoints && !c::CHECKPOINTS =>
            {
                Some("This Iris build has no safe paused checkpoint API.")
            }
            (Tab::Network, _)
                if self.network_page == NetworkPage::Installation && !c::STREAM_NETWORK =>
            {
                Some(
                    "This Iris build has no private stream network API. Saved installation settings are retained.",
                )
            }
            (Tab::Network, 11)
                if self.network_page == NetworkPage::Connection && !c::STREAM_NETWORK =>
            {
                Some("Private stream networking is unavailable in this Iris build.")
            }
            (Tab::Network, 2 | 5)
                if self.network_page == NetworkPage::Connection && !cfg!(feature = "pcap") =>
            {
                Some("PCAP interfaces require a build with the pcap feature.")
            }
            _ => None,
        }
    }

    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let on_off = |value| if value { "On".into() } else { "Off".into() };
        if self.tab == Tab::Extensions
            && let ExtensionsPage::Runtime(topic) = self.extensions_page
        {
            return crate::runtime::fields(topic, self.runtime_index, &self.draft.machine)
                .iter()
                .map(|f| {
                    (
                        f.label,
                        f.value(&self.draft.advanced.runtime, self.runtime_index),
                    )
                })
                .collect();
        }
        if self.tab == Tab::Media
            && self.draft.machine.fibre_only()
            && self.draft.media.devices.is_empty()
        {
            return vec![(
                "Storage controller",
                "Fibre Channel: Extensions > Disks".into(),
            )];
        }
        match self.tab {
            Tab::General => vec![
                ("Machine", self.draft.machine.profile.label().into()),
                (
                    if self.draft.machine.node_count() > 1 {
                        "RAM per node"
                    } else {
                        "RAM"
                    },
                    format!("{} MB", self.draft.machine.ram_mb),
                ),
                (
                    "CPU",
                    if self.draft.machine.cpu.iris().is_err() {
                        format!("{} (unavailable)", self.draft.machine.cpu.label())
                    } else if self
                        .draft
                        .machine
                        .cpus()
                        .iter()
                        .filter(|cpu| cpu.iris().is_ok())
                        .count()
                        == 1
                    {
                        format!("{} (fixed)", self.draft.machine.cpu.label())
                    } else {
                        self.draft.machine.cpu.label().into()
                    },
                ),
                (
                    "Keyboard",
                    if self.draft.machine.headless {
                        "Disconnected".into()
                    } else {
                        self.draft.machine.keyboard.label().into()
                    },
                ),
                ("CRT scanlines", on_off(self.draft.scanlines)),
                ("Status strip", on_off(self.draft.show_status)),
                ("Tinker", on_off(self.draft.tinker)),
                ("PROM firmware", self.draft.machine.prom_label()),
                (
                    "Machine label",
                    self.draft
                        .machine_label
                        .clone()
                        .unwrap_or_else(|| "Unnamed - use Save machine as".into()),
                ),
                ("Save machine as...", "Enter a new label".into()),
                ("Guest audio", on_off(!self.draft.audio.muted)),
                ("Guest volume", format!("{}%", self.draft.audio.volume)),
                ("PROM boot", self.draft.machine.prom_boot.label().into()),
                (
                    "PROM console",
                    if self.draft.machine.headless {
                        "Serial (headless)".into()
                    } else {
                        self.draft.machine.prom_console.label().into()
                    },
                ),
                ("Headless guest", on_off(self.draft.machine.headless)),
                (
                    "Serial PTY alias",
                    if self.draft.machine.serial_pty_link.is_empty() {
                        "Automatic /dev/pts path".into()
                    } else {
                        self.draft.machine.serial_pty_link.clone()
                    },
                ),
            ],
            Tab::Advanced if self.advanced_page == Page::Capture => vec![
                ("GIF resolution", self.draft.gif.resolution_label()),
                ("GIF frame rate", format!("{} fps", self.draft.gif.fps)),
                ("GIF encoder", self.draft.gif.encoder.label().into()),
            ],
            Tab::Advanced if self.advanced_page != Page::Core => {
                self.draft.advanced.expert.rows(self.advanced_page)
            }
            Tab::Advanced => vec![
                (
                    "Guest resolution",
                    if self.draft.machine.newport() {
                        self.draft.advanced.resolution.label().replace('×', "x")
                    } else {
                        "Guest controlled".into()
                    },
                ),
                (
                    "CPU cache model",
                    if self.draft.machine.newport() {
                        self.draft.advanced.cache_label()
                    } else {
                        "Shadow (fixed)"
                    }
                    .into(),
                ),
                (
                    "Guest clock offset",
                    if !self.draft.machine.legacy_devices() {
                        "Host time (fixed)".into()
                    } else {
                        self.draft.advanced.clock_label()
                    },
                ),
                (
                    "SCSI interrupt timing",
                    if !self.draft.machine.legacy_devices() {
                        "Managed by SCSI controller"
                    } else if self.draft.advanced.scsi_deferred_interrupts {
                        "Deferred (default)"
                    } else {
                        "Immediate"
                    }
                    .into(),
                ),
                (
                    "Serial console log",
                    self.draft.advanced.serial_logging.label().into(),
                ),
                ("Bilinear filtering", on_off(self.draft.smoothing)),
                ("Debug output", self.draft.debug_output.label().into()),
            ],
            Tab::Extensions if self.extensions_page == ExtensionsPage::Devices => {
                let s = &self.draft.advanced.extensions;
                vec![
                    ("VINO source", s.vino.label().into()),
                    (
                        "Video standard",
                        if s.pal {
                            "PAL (768x576)"
                        } else {
                            "NTSC (640x486)"
                        }
                        .into(),
                    ),
                    ("Camera index", s.camera_index.to_string()),
                    (
                        "DaynaPort target",
                        s.daynaport.map_or_else(
                            || "Off".into(),
                            |slot| format!("SCSI {}:{}", slot / 16, slot % 16),
                        ),
                    ),
                    (
                        "DaynaPort MAC",
                        if s.dayna_mac.is_empty() {
                            "Auto (based on target)".into()
                        } else {
                            s.dayna_mac.clone()
                        },
                    ),
                    ("DaynaPort NAT subnet", s.dayna_subnet.clone()),
                    ("Ultra64 development board", on_off(s.ultra64)),
                    ("Device status", "View running device status".into()),
                ]
            }
            Tab::Extensions if self.extensions_page == ExtensionsPage::Checkpoints => vec![
                (
                    "Native checkpoint support",
                    crate::checkpoints::capability(
                        &self.draft.machine,
                        &self.draft.media,
                        &self.draft.advanced,
                        &self.draft.network,
                    )
                    .map_or_else(
                        |e| e,
                        |()| "Experimental; raw COW disks checked on action".into(),
                    ),
                ),
                ("Checkpoint name", self.checkpoint.clone()),
                (
                    "Save checkpoint...",
                    "New name required; preserves run/pause state".into(),
                ),
                (
                    "Restore checkpoint...",
                    "Exact build/config/disks; leaves PAUSED".into(),
                ),
                ("List checkpoints", "Saved for this machine label".into()),
            ],
            Tab::Extensions if self.extensions_page == ExtensionsPage::Hardware => vec![
                (
                    "Graphics board",
                    self.draft
                        .machine
                        .graphics_board()
                        .map_or("Integrated GBE (fixed)", |board| board.label())
                        .into(),
                ),
                (
                    "Display heads",
                    if self.draft.machine.newport() {
                        self.draft.machine.heads.to_string()
                    } else {
                        "1 (fixed)".into()
                    },
                ),
                (
                    "CPU count",
                    if self.draft.machine.cpu_counts().len() > 1 {
                        self.draft.machine.cpus.to_string()
                    } else {
                        format!(
                            "{} (fixed by platform)",
                            self.draft.machine.processor_count()
                        )
                    },
                ),
                (
                    "Processor part",
                    self.draft
                        .machine
                        .cpu_part
                        .clone()
                        .unwrap_or_else(|| "Default for CPU family".into()),
                ),
                (
                    "Nodes / C-bricks",
                    self.draft.machine.node_count().to_string(),
                ),
            ],
            Tab::Extensions => vec![
                (
                    "Scratch target",
                    self.draft.media.scratch.slot.map_or_else(
                        || "Off".into(),
                        |slot| format!("SCSI 0:{slot} (must be unused)"),
                    ),
                ),
                (
                    "Scratch size",
                    format!("{} MB", self.draft.media.scratch.size_mb),
                ),
                (
                    "Storage action target",
                    self.storage_slot().map_or_else(
                        || "No media configured".into(),
                        |slot| {
                            format!(
                                "SCSI {}:{} - {}",
                                slot / 16,
                                slot % 16,
                                self.draft.media.row_value(slot)
                            )
                        },
                    ),
                ),
                (
                    "Add CD to changer...",
                    "Choose an image for the saved queue".into(),
                ),
                (
                    "Clear queued CDs",
                    format!(
                        "{} queued images",
                        self.storage_slot()
                            .and_then(|slot| self.draft.media.cd_changers.get(&slot))
                            .map_or(0, Vec::len)
                    ),
                ),
                (
                    "Storage actions...",
                    "Status / CD tray / offline disk commit or reset".into(),
                ),
                (
                    "Import scratch payload...",
                    "Choose host file (overwrites payload)".into(),
                ),
                (
                    "Export scratch payload...",
                    "Save full payload to a new host file".into(),
                ),
                (
                    "Disk write cache",
                    on_off(
                        self.storage_slot()
                            .and_then(|id| self.draft.media.write_cache.get(&id))
                            .copied()
                            .unwrap_or(false),
                    ),
                ),
            ],
            Tab::Media => {
                const LABELS: [&str; 32] = [
                    "",
                    "SCSI 0:1 - System disk",
                    "SCSI 0:2 - Second disk",
                    "SCSI 0:3 - Floptical",
                    "SCSI 0:4 - Tape",
                    "SCSI 0:5 - General use",
                    "SCSI 0:6 - CD-ROM",
                    "SCSI 0:7 - Spare",
                    "SCSI 0:8 - General use",
                    "SCSI 0:9 - General use",
                    "SCSI 0:10 - General use",
                    "SCSI 0:11 - General use",
                    "SCSI 0:12 - General use",
                    "SCSI 0:13 - General use",
                    "SCSI 0:14 - General use",
                    "SCSI 0:15 - General use",
                    "",
                    "SCSI 1:1 - General use",
                    "SCSI 1:2 - General use",
                    "SCSI 1:3 - General use",
                    "SCSI 1:4 - General use",
                    "SCSI 1:5 - General use",
                    "SCSI 1:6 - General use",
                    "SCSI 1:7 - General use",
                    "SCSI 1:8 - General use",
                    "SCSI 1:9 - General use",
                    "SCSI 1:10 - General use",
                    "SCSI 1:11 - General use",
                    "SCSI 1:12 - General use",
                    "SCSI 1:13 - General use",
                    "SCSI 1:14 - General use",
                    "SCSI 1:15 - General use",
                ];
                let mut rows: Vec<_> = (1..=self.media_targets())
                    .map(|id| {
                        let slot = self.media_controller * 16 + id;
                        let mut value = if self.draft.advanced.extensions.daynaport == Some(slot) {
                            "DaynaPort Ethernet (Extensions)".into()
                        } else {
                            self.draft.media.row_value(slot)
                        };
                        if self.media_controller >= self.draft.machine.profile.scsi_controllers()
                            || id > self.draft.machine.profile.max_scsi_id()
                        {
                            value = format!("Unavailable: {value}");
                        }
                        (LABELS[slot as usize], value)
                    })
                    .collect();
                if self.media_controllers() > 1 {
                    rows.push((
                        "SCSI controller",
                        format!("{} (Enter to switch bus)", self.media_controller),
                    ));
                }
                rows
            }
            Tab::About => vec![],
            Tab::Network if self.network_page == NetworkPage::Installation => {
                self.draft.network.installation.rows()
            }
            Tab::Network => self.draft.network.rows(),
        }
    }
}

#[derive(Default)]
pub struct Overlay {
    pub session: Option<Session>,
    pub dialog: Option<Dialog>,
    pub busy: bool,
    pub text_edit: Option<TextEdit>,
    pub interfaces: Option<InterfacePicker>,
    pub action: Option<Action>,
    pub action_busy: bool,
    pub report: Option<Vec<String>>,
    pub report_offset: usize,
    pub disk_create: Option<DiskCreate>,
}

pub struct DiskCreate {
    pub id: u8,
    pub format: DiskFormat,
    pub size_mib: u64,
    pub path: Option<std::path::PathBuf>,
    pub row: usize,
    pub error: Option<String>,
    pub progress: Option<u8>,
    pub cancelling: bool,
}

impl DiskCreate {
    fn new(id: u8) -> Self {
        Self {
            id,
            format: DiskFormat::Raw,
            size_mib: 4096,
            path: None,
            row: 0,
            error: None,
            progress: None,
            cancelling: false,
        }
    }
}

#[derive(Clone, Copy)]
pub enum TextField {
    SerialPty,
    DiskSize,
    Label,
    Network(Field),
    Expert(ExpertField),
    Extensions(ExtensionsField),
    CdUrl(u8),
    CheckpointName,
    Runtime(crate::runtime::Topic, usize, usize),
}

pub struct TextEdit {
    pub text: String,
    pub error: Option<String>,
    pub field: TextField,
    pub selected: bool,
}

pub struct InterfacePicker {
    pub choices: Vec<Interface>,
    pub row: usize,
}

impl Overlay {
    pub fn disk_destination_picked(&mut self, path: std::path::PathBuf) {
        self.busy = false;
        if let Some(form) = &mut self.disk_create {
            form.path = Some(path);
            form.error = None;
            form.row = 3;
        }
    }

    pub fn disk_created(&mut self, result: Result<Option<Medium>, String>) {
        let Some(form) = &mut self.disk_create else {
            return;
        };
        form.progress = None;
        form.cancelling = false;
        match result {
            Ok(Some(medium)) => {
                let id = form.id;
                self.disk_create = None;
                self.picked(id, medium);
            }
            Ok(None) => form.error = Some("Creation cancelled; no disk attached.".into()),
            Err(error) => form.error = Some(error),
        }
    }

    pub fn action_picked(&mut self, action: Action) {
        self.busy = false;
        if let Operation::QueueCd(slot) = action.operation {
            if let Some(session) = &mut self.session
                && let Some(path) = action.path.and_then(|p| p.to_str().map(str::to_owned))
            {
                session
                    .draft
                    .media
                    .cd_changers
                    .entry(slot)
                    .or_default()
                    .push(path);
            }
        } else {
            self.dialog = Some(Dialog::Action {
                operation: action.operation,
                confirm: false,
            });
            self.action = Some(action);
        }
    }
    pub fn show_report(&mut self, message: String) {
        self.busy = false;
        self.action_busy = false;
        self.action = None;
        self.dialog = None;
        self.report = Some(
            message
                .lines()
                .flat_map(|line| {
                    let chars: Vec<_> = line.chars().collect();
                    chars
                        .chunks(96)
                        .map(|chunk| chunk.iter().collect::<String>())
                        .collect::<Vec<_>>()
                })
                .collect(),
        );
        self.report_offset = 0;
    }

    pub fn folder_picked(&mut self, folder: Folder, path: String) {
        if let Some(session) = &mut self.session {
            folder.set(&mut session.draft.network, Some(path));
        }
        self.busy = false;
    }
    pub fn interfaces_listed(&mut self, choices: Vec<Interface>) {
        self.busy = false;
        self.interfaces = Some(InterfacePicker { choices, row: 0 });
    }
    fn edit_network(&mut self, field: Field) {
        self.text_edit = Some(TextEdit {
            text: field.value(&self.session.as_ref().unwrap().draft.network),
            field: TextField::Network(field),
            error: None,
            selected: true,
        });
    }
    /// A separately saved window preference must survive Save and Discard,
    /// without changing whether the rest of this session has unsaved edits.
    pub fn window_scale_saved(&mut self, scale: WindowScale) {
        if let Some(session) = &mut self.session {
            session.original.window_scale = scale;
            session.draft.window_scale = scale;
        }
    }

    pub fn picked(&mut self, id: u8, medium: Medium) {
        if let Some(session) = &mut self.session {
            if medium.kind != MediaKind::Cdrom {
                session.draft.media.cd_changers.remove(&id);
            }
            session.draft.media.devices.insert(id, medium);
        }
        self.busy = false;
    }
    pub fn prom_picked(&mut self, profile: iris::config::MachineProfile, path: String) {
        if let Some(session) = &mut self.session
            && session.draft.machine.profile == profile
        {
            session.draft.machine.set_prom(Some(path));
        }
        self.busy = false;
    }
    pub fn confirm_restart(&mut self) {
        self.dialog = Some(Dialog::Restart { confirm: false });
    }

    pub fn save_failed(&mut self) {
        self.dialog = None;
        self.busy = false;
    }

    pub fn saved(&mut self) {
        self.session = None;
        self.dialog = None;
        self.busy = false;
        self.text_edit = None;
        self.interfaces = None;
        self.action = None;
        self.report = None;
        self.disk_create = None;
    }

    pub fn text_input(&mut self, text: &str) {
        if let Some(edit) = &mut self.text_edit {
            if edit.selected {
                edit.text.clear();
                edit.selected = false;
            }
            for ch in text.chars() {
                let label = matches!(edit.field, TextField::Label);
                let max = if label { 32 } else { 1024 };
                if edit.text.len() + ch.len_utf8() <= max
                    && !ch.is_control()
                    && (!label || ch.is_ascii())
                {
                    edit.text.push(ch);
                }
            }
            edit.error = None;
        }
    }

    pub fn select_subtab(&mut self, index: usize) -> bool {
        if self.busy
            || self.action_busy
            || self.dialog.is_some()
            || self.text_edit.is_some()
            || self.interfaces.is_some()
            || self.report.is_some()
            || self.disk_create.is_some()
        {
            return false;
        }
        self.session
            .as_mut()
            .is_some_and(|session| session.select_subtab(index))
    }

    pub fn key(&mut self, key: Key, live: &Settings) -> Effect {
        if self.action_busy {
            return Effect::None;
        }
        if let Some(lines) = &self.report {
            match key {
                Key::Enter | Key::Escape => self.report = None,
                Key::Up => self.report_offset = self.report_offset.saturating_sub(1),
                Key::Down => {
                    self.report_offset = (self.report_offset + 1).min(lines.len().saturating_sub(1))
                }
                _ => {}
            }
            return Effect::None;
        }
        if let Some(picker) = &mut self.interfaces {
            let count = picker.choices.len() + 2; // Automatic, devices, enter name.
            match key {
                Key::Escape => self.interfaces = None,
                Key::Up => picker.row = (picker.row + count - 1) % count,
                Key::Down => picker.row = (picker.row + 1) % count,
                Key::Enter => {
                    let row = picker.row;
                    if row == count - 1 {
                        self.interfaces = None;
                        self.edit_network(Field::Interface);
                    } else {
                        self.session.as_mut().unwrap().draft.network.pcap_interface = if row == 0 {
                            None
                        } else {
                            Some(picker.choices[row - 1].name.clone())
                        };
                        self.interfaces = None;
                    }
                }
                Key::Quit => {
                    self.interfaces = None;
                    self.dialog = Some(Dialog::Quit { confirm: false });
                }
                _ => {}
            }
            return Effect::None;
        }
        if let Some(edit) = &mut self.text_edit {
            match key {
                Key::Escape => self.text_edit = None,
                Key::SelectAll => edit.selected = true,
                Key::Left | Key::Right => edit.selected = false,
                Key::Backspace => {
                    if edit.selected {
                        edit.text.clear();
                    } else {
                        edit.text.pop();
                    }
                    edit.selected = false;
                    edit.error = None;
                }
                Key::Enter => {
                    let session = self.session.as_mut().unwrap();
                    let draft = &mut session.draft;
                    let result = match edit.field {
                        TextField::SerialPty => {
                            if edit.text.contains(['\0', '\n', '\r']) {
                                Err("PTY alias must be a single valid path".into())
                            } else {
                                draft.machine.serial_pty_link = edit.text.clone();
                                Ok(())
                            }
                        }
                        TextField::CdUrl(id) => {
                            let url = edit.text.trim().to_owned();
                            if crate::media::is_remote(&url) {
                                self.text_edit = None;
                                self.busy = true;
                                return Effect::PickUrl { id, url };
                            }
                            Err("Enter an HTTP or HTTPS CD image URL".into())
                        }
                        TextField::Runtime(topic, row, index) => {
                            crate::runtime::fields(topic, index, &draft.machine)[row].set(
                                &mut draft.advanced.runtime,
                                &mut session.runtime_index,
                                &edit.text,
                            )
                        }
                        TextField::DiskSize => crate::disk_image::parse_size(&edit.text)
                            .map(|size| self.disk_create.as_mut().unwrap().size_mib = size),
                        TextField::CheckpointName => {
                            crate::checkpoints::validate_name(edit.text.trim())
                                .map(|()| session.checkpoint = edit.text.trim().into())
                        }
                        TextField::Extensions(field) => {
                            field.apply(&mut draft.advanced.extensions, &edit.text)
                        }
                        TextField::Label => draft.save_as_machine(edit.text.trim()),
                        TextField::Network(field) => field.apply(&mut draft.network, &edit.text),
                        TextField::Expert(field) => {
                            field.apply(&mut draft.advanced.expert, &edit.text)
                        }
                    };
                    match result {
                        Ok(()) => self.text_edit = None,
                        Err(error) => edit.error = Some(error),
                    }
                }
                Key::Quit => {
                    self.text_edit = None;
                    self.dialog = Some(Dialog::Quit { confirm: false });
                }
                _ => {}
            }
            return Effect::None;
        }
        if self.busy {
            if matches!(key, Key::Escape | Key::Quit) {
                self.busy = false;
                if key == Key::Quit {
                    self.dialog = Some(Dialog::Quit { confirm: false });
                }
                return Effect::CancelMedia;
            }
            return Effect::None;
        }
        if let Some(dialog) = self.dialog {
            match (dialog, key) {
                (Dialog::Checkpoint { operation, confirm }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Checkpoint {
                        operation,
                        confirm: !confirm,
                    });
                }
                (Dialog::Checkpoint { operation, confirm }, Key::Enter) => {
                    self.dialog = None;
                    if confirm {
                        return Effect::Checkpoint(
                            operation,
                            self.session.as_ref().unwrap().checkpoint.clone(),
                        );
                    }
                }
                (_, Key::Escape) => {
                    self.dialog = None;
                    self.action = None;
                }
                (Dialog::Action { operation, confirm }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Action {
                        operation,
                        confirm: !confirm,
                    })
                }
                (Dialog::Action { confirm: true, .. }, Key::Enter) => {
                    self.dialog = None;
                    if let Some(action) = self.action.take() {
                        return Effect::RunAction(action);
                    }
                }
                (Dialog::Action { .. }, Key::Enter) => {
                    self.dialog = None;
                    self.action = None;
                }
                (Dialog::Storage { slot, cd, choice }, Key::Left | Key::Right) => {
                    let count = if cd { 5 } else { 4 };
                    self.dialog = Some(Dialog::Storage {
                        slot,
                        cd,
                        choice: (choice + if key == Key::Left { count - 1 } else { 1 }) % count,
                    });
                }
                (Dialog::Storage { slot, cd, choice }, Key::Enter) => {
                    self.dialog = None;
                    let operations = if cd {
                        vec![
                            Operation::Info(slot),
                            Operation::LoadCd(slot),
                            Operation::NextCd(slot),
                            Operation::EmptyCd(slot),
                        ]
                    } else {
                        vec![
                            Operation::Info(slot),
                            Operation::Commit(slot),
                            Operation::Reset(slot),
                        ]
                    };
                    if let Some(&operation) = operations.get(choice) {
                        return Effect::Storage(operation);
                    }
                }
                (Dialog::Folder { folder, choice }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Folder {
                        folder,
                        choice: (choice + if key == Key::Left { 3 } else { 1 }) % 4,
                    });
                }
                (Dialog::Folder { folder, choice: 0 }, Key::Enter) => {
                    self.dialog = None;
                    self.busy = true;
                    return Effect::PickFolder(folder);
                }
                (Dialog::Folder { folder, choice: 1 }, Key::Enter) => {
                    self.dialog = None;
                    self.edit_network(Field::Directory(folder));
                }
                (Dialog::Folder { folder, choice: 2 }, Key::Enter) => {
                    folder.set(&mut self.session.as_mut().unwrap().draft.network, None);
                    self.dialog = None;
                }
                (Dialog::Folder { .. }, Key::Enter) => self.dialog = None,
                (Dialog::Unsaved { choice }, Key::Left | Key::Right) => {
                    let step = if key == Key::Left { 2 } else { 1 };
                    self.dialog = Some(Dialog::Unsaved {
                        choice: (choice + step) % 3,
                    });
                }
                (Dialog::Unsaved { choice: 0 }, Key::Enter) => {
                    return Effect::Save(self.session.as_ref().unwrap().draft.clone());
                }
                (Dialog::Unsaved { choice: 1 }, Key::Enter) => self.saved(),
                (Dialog::Unsaved { .. }, Key::Enter) => self.dialog = None,
                (Dialog::Quit { confirm }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Quit { confirm: !confirm });
                }
                (Dialog::Quit { confirm: true }, Key::Enter) => return Effect::Quit,
                (Dialog::Quit { confirm: false }, Key::Enter) => self.dialog = None,
                (Dialog::Restart { confirm }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Restart { confirm: !confirm });
                }
                (Dialog::Restart { confirm: true }, Key::Enter) => {
                    return Effect::Restart(self.session.as_ref().unwrap().draft.clone());
                }
                (Dialog::Restart { confirm: false }, Key::Enter) => self.dialog = None,
                (Dialog::Reset { confirm }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Reset { confirm: !confirm });
                }
                (Dialog::Reset { confirm: true }, Key::Enter) => {
                    self.dialog = None;
                    return Effect::Reset;
                }
                (Dialog::Reset { confirm: false }, Key::Enter) => self.dialog = None,
                (Dialog::Media { id, choice }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Media {
                        id,
                        choice: (choice + if key == Key::Left { 5 } else { 1 }) % 6,
                    });
                }
                (Dialog::Media { id, choice: 0 | 1 }, Key::Enter) => {
                    let kind = if matches!(dialog, Dialog::Media { choice: 0, .. }) {
                        MediaKind::Disk
                    } else {
                        MediaKind::Cdrom
                    };
                    self.dialog = None;
                    self.busy = true;
                    return Effect::Pick { id, kind };
                }
                (Dialog::Media { id, choice: 2 }, Key::Enter) => {
                    let session = self.session.as_mut().unwrap();
                    session.draft.media.devices.remove(&id);
                    session.draft.media.cd_changers.remove(&id);
                    session.media_controller %= session.media_controllers();
                    session.row = session.row.min(session.rows().len().saturating_sub(1));
                    self.dialog = None;
                }
                (Dialog::Media { id, choice: 3 }, Key::Enter) => {
                    self.dialog = None;
                    self.disk_create = Some(DiskCreate::new(id));
                }
                (Dialog::Media { id, choice: 4 }, Key::Enter) if cfg!(iris_http_media) => {
                    self.dialog = None;
                    self.text_edit = Some(TextEdit {
                        text: String::new(),
                        error: None,
                        field: TextField::CdUrl(id),
                        selected: true,
                    });
                }
                (Dialog::Media { .. }, Key::Enter) => self.dialog = None,
                (Dialog::Firmware { choice }, Key::Left | Key::Right) => {
                    self.dialog = Some(Dialog::Firmware {
                        choice: (choice + if key == Key::Left { 2 } else { 1 }) % 3,
                    });
                }
                (Dialog::Firmware { choice: 0 }, Key::Enter) => {
                    self.dialog = None;
                    self.busy = true;
                    return Effect::PickProm;
                }
                (Dialog::Firmware { choice: 1 }, Key::Enter) if !crate::compat::FIRMWARE => {}
                (Dialog::Firmware { choice: 1 }, Key::Enter) => {
                    self.session.as_mut().unwrap().draft.machine.set_prom(None);
                    self.dialog = None;
                }
                (Dialog::Firmware { .. }, Key::Enter) => self.dialog = None,
                _ => {}
            }
            return Effect::None;
        }
        if let Some(form) = &mut self.disk_create {
            if key == Key::Quit {
                self.dialog = Some(Dialog::Quit { confirm: false });
            } else if form.progress.is_some() {
                if key == Key::Escape && !form.cancelling {
                    form.cancelling = true;
                    return Effect::CancelDiskCreation;
                }
            } else {
                match key {
                    Key::Escape => self.disk_create = None,
                    Key::Up => form.row = (form.row + 4) % 5,
                    Key::Down => form.row = (form.row + 1) % 5,
                    Key::Enter | Key::Left | Key::Right if form.row == 0 => {
                        if cfg!(iris_chd_cow) {
                            form.format = if form.format == DiskFormat::Raw {
                                DiskFormat::Chd
                            } else {
                                DiskFormat::Raw
                            };
                            form.path = None;
                            form.error = None;
                        } else {
                            form.error = Some(
                                "CHD unavailable in this Iris build; Raw is supported.".into(),
                            );
                        }
                    }
                    Key::Enter if form.row == 1 => {
                        self.text_edit = Some(TextEdit {
                            field: TextField::DiskSize,
                            text: form.size_mib.to_string(),
                            error: None,
                            selected: true,
                        })
                    }
                    Key::Enter if form.row == 2 => {
                        self.busy = true;
                        return Effect::PickDiskDestination;
                    }
                    Key::Enter if form.row == 3 => {
                        if let Some(path) = &form.path {
                            form.error = None;
                            form.progress = Some(0);
                            return Effect::CreateDisk(DiskRequest {
                                format: form.format,
                                size_mib: form.size_mib,
                                path: path.clone(),
                            });
                        }
                        form.error = Some("Choose a destination first.".into());
                    }
                    Key::Enter if form.row == 4 => self.disk_create = None,
                    _ => {}
                }
            }
            return Effect::None;
        }
        if key == Key::Quit {
            self.dialog = Some(Dialog::Quit { confirm: false });
            return Effect::None;
        }
        if key == Key::Reset && self.session.is_none() {
            self.dialog = Some(Dialog::Reset { confirm: false });
            return Effect::None;
        }
        let Some(session) = &mut self.session else {
            if matches!(key, Key::Options | Key::NextMachine) {
                self.session = Some(Session {
                    draft: live.clone(),
                    original: live.clone(),
                    tab: Tab::General,
                    row: 0,
                    media_controller: 0,
                    storage_index: 0,
                    runtime_index: 0,
                    advanced_page: Page::Core,
                    extensions_page: ExtensionsPage::Hardware,
                    checkpoint: "checkpoint-1".into(),
                    network_page: NetworkPage::Connection,
                });
                if key == Key::NextMachine {
                    let session = self.session.as_mut().unwrap();
                    session.row = 8;
                    if session.draft.next_machine() {
                        return Effect::Save(session.draft.clone());
                    }
                    session.row = 9;
                }
            }
            return Effect::None;
        };
        match key {
            Key::NextMachine => {
                session.draft.next_machine();
                session.media_controller = 0;
                session.row = 0;
            }
            Key::Options => return Effect::Save(session.draft.clone()),
            Key::Escape if session.dirty() => self.dialog = Some(Dialog::Unsaved { choice: 2 }),
            Key::Escape => self.session = None,
            Key::Left | Key::Right => {
                let tabs = session.tabs();
                let current = tabs.iter().position(|t| *t == session.tab).unwrap_or(0);
                let step = if key == Key::Left { tabs.len() - 1 } else { 1 };
                session.tab = tabs[(current + step) % tabs.len()];
                session.row = 0;
            }
            Key::PreviousTopic | Key::NextTopic => {
                let tabs = session.subtabs();
                if let Some(current) = tabs.iter().position(|(_, selected)| *selected) {
                    let step = if key == Key::PreviousTopic {
                        tabs.len() - 1
                    } else {
                        1
                    };
                    session.select_subtab((current + step) % tabs.len());
                }
            }
            Key::Up | Key::Down => {
                let count = session.rows().len();
                if count > 0 {
                    let step = if key == Key::Up { count - 1 } else { 1 };
                    session.row = (session.row + step) % count;
                }
            }
            Key::Enter | Key::Backspace if session.unavailable(session.row).is_some() => {}
            Key::Enter => match (session.tab, session.row) {
                (Tab::General, 8) => {
                    session.draft.next_machine();
                    session.media_controller = 0;
                }
                (Tab::General, 9) => {
                    self.text_edit = Some(TextEdit {
                        text: String::new(),
                        error: None,
                        field: TextField::Label,
                        selected: false,
                    })
                }
                (Tab::General, 0) => {
                    session.draft.machine.cycle_profile();
                    session.media_controller = 0;
                    session
                        .draft
                        .network
                        .reconcile_profile(session.draft.machine.profile);
                }
                (Tab::General, 1) => session.draft.machine.cycle_ram(),
                (Tab::General, 2) => session.draft.machine.cycle_cpu(),
                (Tab::General, 3) => session.draft.machine.cycle_keyboard(),
                (Tab::General, 4) => session.draft.scanlines = !session.draft.scanlines,
                (Tab::General, 5) => session.draft.show_status = !session.draft.show_status,
                (Tab::General, 6) => session.draft.tinker = !session.draft.tinker,
                (Tab::General, 7) if session.draft.machine.supports_prom_override() => {
                    self.dialog = Some(Dialog::Firmware { choice: 2 });
                }
                (Tab::General, 10) => session.draft.audio.muted = !session.draft.audio.muted,
                (Tab::General, 11) => session.draft.audio.cycle_volume(),
                (Tab::General, 12) => session.draft.machine.prom_boot.cycle(),
                (Tab::General, 13) => session.draft.machine.prom_console.cycle(),
                (Tab::General, 14) => session
                    .draft
                    .machine
                    .set_headless(!session.draft.machine.headless),
                (Tab::General, 15) => {
                    self.text_edit = Some(TextEdit {
                        text: session.draft.machine.serial_pty_link.clone(),
                        error: None,
                        field: TextField::SerialPty,
                        selected: true,
                    });
                }
                (Tab::Advanced, row) if session.advanced_page == Page::Capture => match row {
                    0 => session.draft.gif.cycle_width(),
                    1 => session.draft.gif.cycle_fps(),
                    2 => session.draft.gif.cycle_encoder(),
                    _ => {}
                },
                (Tab::Advanced, row) if session.advanced_page != Page::Core => {
                    let settings = &mut session.draft.advanced.expert;
                    let field = match (session.advanced_page, row) {
                        (Page::Performance, 0) => Some(ExpertField::CountMhz),
                        (Page::Performance, 1) if iris::build_features::IDLE_PAUSE => {
                            settings.idle_parking = !settings.idle_parking;
                            None
                        }
                        (Page::Performance, 2) => {
                            settings.thread_affinity = !settings.thread_affinity;
                            None
                        }
                        (Page::Performance, 3) => Some(ExpertField::CpuCore),
                        (Page::Performance, 4) => Some(ExpertField::Rex3Core),
                        (Page::Performance, 5) => Some(ExpertField::RefreshCore),
                        (Page::Performance, 6) => {
                            if iris::build_features::JITV2 {
                                Some(ExpertField::JitThreads)
                            } else {
                                settings.jit_threads = 1;
                                None
                            }
                        }
                        (Page::Performance, 7) => {
                            settings.jit_cache = iris::build_features::JITV2 && !settings.jit_cache;
                            None
                        }
                        (Page::Performance, 8) => {
                            settings.sgiemu_optimizations = !settings.sgiemu_optimizations;
                            None
                        }
                        (Page::Connections, 0) => Some(ExpertField::Monitor),
                        (Page::Connections, 1) => {
                            settings.serial_a.cycle();
                            None
                        }
                        (Page::Connections, 2) => Some(ExpertField::SerialA),
                        (Page::Connections, 3) => {
                            settings.serial_b.cycle();
                            None
                        }
                        (Page::Connections, 4) => Some(ExpertField::SerialB),
                        (Page::Connections, 5) => Some(ExpertField::Gdb),
                        (Page::Connections, 6) => Some(ExpertField::Vnc),
                        (Page::Connections, 7) => Some(ExpertField::VncFps),
                        (Page::Connections, 9 | 11 | 13) => {
                            settings.platform_serial[(session.row - 9) / 2].cycle();
                            None
                        }
                        (Page::Connections, row @ (10 | 12 | 14)) => {
                            Some(ExpertField::PlatformPort((row - 10) / 2))
                        }
                        (Page::Connections, 8) | (Page::Developer, 4) => {
                            return Effect::RuntimeStatus;
                        }
                        (Page::Developer, 0) => Some(ExpertField::BootElf),
                        (Page::Developer, 1) => {
                            settings.trace_on_boot =
                                cfg!(feature = "perfetto") && !settings.trace_on_boot;
                            None
                        }
                        (Page::Developer, 2) if cfg!(feature = "perfetto") => {
                            Some(ExpertField::TraceCategories)
                        }
                        (Page::Developer, 3) if cfg!(feature = "perfetto") => {
                            settings.trace_guest_clock = !settings.trace_guest_clock;
                            None
                        }
                        _ => None,
                    };
                    if let Some(field) = field {
                        self.text_edit = Some(TextEdit {
                            text: field.value(settings),
                            field: TextField::Expert(field),
                            error: None,
                            selected: true,
                        });
                    }
                }
                (Tab::Advanced, 0) if session.draft.machine.newport() => {
                    session.draft.advanced.cycle_resolution()
                }
                (Tab::Advanced, 1) if session.draft.machine.newport() => {
                    session.draft.advanced.cycle_cache()
                }
                (Tab::Advanced, 2) if session.draft.machine.legacy_devices() => {
                    session.draft.advanced.cycle_clock_offset()
                }
                (Tab::Advanced, 3) if session.draft.machine.legacy_devices() => {
                    session.draft.advanced.scsi_deferred_interrupts =
                        !session.draft.advanced.scsi_deferred_interrupts
                }
                (Tab::Advanced, 4) => session.draft.advanced.cycle_serial_logging(),
                (Tab::Advanced, 5) => session.draft.smoothing = !session.draft.smoothing,
                (Tab::Advanced, 6) => session.draft.debug_output.cycle(),
                (Tab::Network, row) if session.network_page == NetworkPage::Installation => {
                    match row {
                        0 => session.draft.network.installation.cycle(),
                        1 => {
                            self.dialog = Some(Dialog::Folder {
                                folder: Folder::Installation,
                                choice: 3,
                            })
                        }
                        2 => self.edit_network(Field::InstallProgram),
                        3 => self.edit_network(Field::InstallImage),
                        4 => session.draft.network.mode = crate::network::NetMode::Stream,
                        5 => return Effect::RuntimeStatus,
                        _ => {}
                    }
                }
                (Tab::Network, 11)
                    if session.draft.network.mode == crate::network::NetMode::Stream
                        && !session.draft.network.installation.enabled() =>
                {
                    self.edit_network(Field::Stream)
                }
                (Tab::Network, 0) => session
                    .draft
                    .network
                    .cycle_mode(session.draft.machine.profile),
                (Tab::Network, 1) if session.draft.network.mode == crate::network::NetMode::Nat => {
                    self.edit_network(Field::Subnet)
                }
                (Tab::Network, 2)
                    if session.draft.network.mode == crate::network::NetMode::Pcap =>
                {
                    self.busy = true;
                    return Effect::ListInterfaces;
                }
                (Tab::Network, 3)
                    if matches!(
                        session.draft.network.mode,
                        crate::network::NetMode::Nat | crate::network::NetMode::Pcap
                    ) =>
                {
                    self.dialog = Some(Dialog::Folder {
                        folder: Folder::Nfs,
                        choice: 3,
                    });
                }
                (Tab::Network, 4) => session.draft.network.cycle_nfs_version(),
                (Tab::Network, 5)
                    if session.draft.network.mode == crate::network::NetMode::Pcap =>
                {
                    self.edit_network(Field::NfsIp)
                }
                (Tab::Network, 6) if session.draft.network.mode == crate::network::NetMode::Nat => {
                    self.dialog = Some(Dialog::Folder {
                        folder: Folder::Tftp,
                        choice: 3,
                    });
                }
                (Tab::Network, 7) if session.draft.network.mode == crate::network::NetMode::Nat => {
                    self.edit_network(Field::Forwards)
                }
                (Tab::Extensions, row)
                    if matches!(session.extensions_page, ExtensionsPage::Runtime(_)) =>
                {
                    if let ExtensionsPage::Runtime(topic) = session.extensions_page {
                        let fields = crate::runtime::fields(
                            topic,
                            session.runtime_index,
                            &session.draft.machine,
                        );
                        let field = &fields[row];
                        if !field.cycle(&mut session.draft.advanced.runtime) {
                            self.text_edit = Some(TextEdit {
                                text: field
                                    .input(&session.draft.advanced.runtime, session.runtime_index),
                                error: None,
                                field: TextField::Runtime(topic, row, session.runtime_index),
                                selected: true,
                            });
                        }
                    }
                }
                (Tab::Extensions, row) if session.extensions_page == ExtensionsPage::Devices => {
                    let s = &mut session.draft.advanced.extensions;
                    let field = match row {
                        0 => {
                            s.vino = s.vino.next();
                            None
                        }
                        1 => {
                            s.pal = !s.pal;
                            None
                        }
                        2 => Some(ExtensionsField::CameraIndex),
                        3 => {
                            s.cycle_dayna(&session.draft.machine);
                            None
                        }
                        4 => Some(ExtensionsField::DaynaMac),
                        5 => Some(ExtensionsField::DaynaSubnet),
                        6 => {
                            s.ultra64 = !s.ultra64;
                            None
                        }
                        7 => return Effect::RuntimeStatus,
                        _ => None,
                    };
                    if let Some(field) = field {
                        self.text_edit = Some(TextEdit {
                            text: field.value(s),
                            field: TextField::Extensions(field),
                            selected: true,
                            error: None,
                        });
                    }
                }
                (Tab::Extensions, row)
                    if session.extensions_page == ExtensionsPage::Checkpoints =>
                {
                    if row == 1 {
                        self.text_edit = Some(TextEdit {
                            text: session.checkpoint.clone(),
                            field: TextField::CheckpointName,
                            selected: true,
                            error: None,
                        });
                    } else if (2..=4).contains(&row) {
                        if session.dirty() {
                            self.show_report(
                                "Save or discard option drafts before checkpoint actions".into(),
                            );
                        } else if row == 4 {
                            return Effect::Checkpoint(
                                CheckpointOperation::List,
                                session.checkpoint.clone(),
                            );
                        } else {
                            self.dialog = Some(Dialog::Checkpoint {
                                operation: if row == 2 {
                                    CheckpointOperation::Save
                                } else {
                                    CheckpointOperation::Restore
                                },
                                confirm: false,
                            });
                        }
                    }
                }
                (Tab::Extensions, 0) if session.extensions_page == ExtensionsPage::Hardware => {
                    session.draft.machine.cycle_graphics()
                }
                (Tab::Extensions, 1) if session.extensions_page == ExtensionsPage::Hardware => {
                    if session.draft.machine.newport() {
                        session.draft.machine.heads = 3 - session.draft.machine.heads
                    }
                }
                (Tab::Extensions, 2) if session.extensions_page == ExtensionsPage::Hardware => {
                    session.draft.machine.cycle_cpu_count();
                }
                (Tab::Extensions, 3) if session.extensions_page == ExtensionsPage::Hardware => {
                    session.draft.machine.cycle_part();
                }
                (Tab::Extensions, 4) if session.extensions_page == ExtensionsPage::Hardware => {
                    session.draft.machine.nodes = 3 - session.draft.machine.nodes;
                }
                (Tab::Extensions, 0) => session.draft.media.scratch.cycle_slot(),
                (Tab::Extensions, 1) => session.draft.media.scratch.cycle_size(),
                (Tab::Extensions, 2) => {
                    session.storage_index = session.storage_index.wrapping_add(1)
                }
                (Tab::Extensions, 3) => {
                    if let Some(slot) = session.storage_slot() {
                        return Effect::Storage(Operation::QueueCd(slot));
                    }
                }
                (Tab::Extensions, 4) => {
                    if let Some(slot) = session.storage_slot() {
                        session.draft.media.cd_changers.remove(&slot);
                    }
                }
                (Tab::Extensions, 5) => {
                    if let Some(slot) = session.storage_slot() {
                        let cd = session.draft.media.devices[&slot].kind == MediaKind::Cdrom;
                        self.dialog = Some(Dialog::Storage {
                            slot,
                            cd,
                            choice: if cd { 4 } else { 3 },
                        });
                    }
                }
                (Tab::Extensions, 6) => return Effect::Storage(Operation::ImportScratch),
                (Tab::Extensions, 7) => return Effect::Storage(Operation::ExportScratch),
                (Tab::Extensions, 8) => {
                    if let Some(id) = session.storage_slot() {
                        let value = session.draft.media.write_cache.entry(id).or_default();
                        *value = !*value;
                    }
                }
                (Tab::Network, 8) => {
                    session.draft.network.forward_lan = !session.draft.network.forward_lan
                }
                (Tab::Network, 9) => self.edit_network(Field::Mac),
                (Tab::Network, 10)
                    if session.draft.network.mode == crate::network::NetMode::Nat =>
                {
                    self.dialog = Some(Dialog::Folder {
                        folder: Folder::Rsh,
                        choice: 3,
                    });
                }
                (Tab::Media, _) => {
                    if let Some(id) = session.media_slot() {
                        self.dialog = Some(Dialog::Media { id, choice: 5 });
                    } else {
                        session.media_controller =
                            (session.media_controller + 1) % session.media_controllers();
                        session.row = session.media_targets() as usize;
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Effect::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_drafts_are_isolated_and_unavailable_cores_retain_preferences() {
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.session.as_mut().unwrap().tab = Tab::Network;
        assert!(overlay.select_subtab(1));
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None);
        if !crate::compat::STREAM_NETWORK {
            assert_eq!(overlay.session.as_ref().unwrap().draft, live);
            return;
        }
        assert_eq!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .network
                .installation
                .backend,
            crate::installation::Backend::Native
        );
        overlay.folder_picked(Folder::Installation, "/media/setup".into());
        overlay.session.as_mut().unwrap().row = 4;
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None);
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.network.mode,
            crate::network::NetMode::Stream
        );
        assert_eq!(
            live.network.installation.backend,
            crate::installation::Backend::Off
        );
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected a save draft")
        };
        assert_eq!(
            draft.network.installation.folder.as_deref(),
            Some("/media/setup")
        );
        assert!(draft.machine_differs_from(&live));
        overlay.key(Key::Escape, &live);
        overlay.key(Key::Left, &live); // Discard.
        overlay.key(Key::Enter, &live);
        assert!(overlay.session.is_none());
        assert!(!live.network.installation.enabled());
    }

    #[test]
    fn topics_wrap_remember_selection_and_leave_settings_untouched() {
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        assert!(!overlay.select_subtab(1)); // General has no topics.
        overlay.key(Key::NextTopic, &live);
        assert_eq!(overlay.session.as_ref().unwrap().tab, Tab::General);
        for (tab, labels) in [
            (Tab::Advanced, Page::ALL.map(Page::label).to_vec()),
            (
                Tab::Network,
                NetworkPage::ALL.map(NetworkPage::label).to_vec(),
            ),
            (
                Tab::Extensions,
                ExtensionsPage::ALL.map(ExtensionsPage::label).to_vec(),
            ),
        ] {
            overlay.session.as_mut().unwrap().tab = tab;
            for label in labels.iter().cycle().take(labels.len() * 2) {
                let session = overlay.session.as_mut().unwrap();
                assert_eq!(
                    session.subtabs().into_iter().find(|s| s.1).unwrap().0,
                    *label
                );
                session.row = session.rows().len() - 1;
                assert_eq!(overlay.key(Key::NextTopic, &live), Effect::None);
                assert_eq!(overlay.session.as_ref().unwrap().row, 0);
            }
            overlay.key(Key::PreviousTopic, &live);
            let last = labels.len() - 1;
            assert!(overlay.session.as_ref().unwrap().subtabs()[last].1);
            overlay.key(Key::Right, &live);
            overlay.key(Key::Left, &live);
            assert!(overlay.session.as_ref().unwrap().subtabs()[last].1);
            assert!(!overlay.select_subtab(labels.len()));
            assert!(overlay.select_subtab(0));
            overlay.key(Key::Down, &live);
            assert!(!overlay.select_subtab(0));
            assert_eq!(overlay.session.as_ref().unwrap().row, 1);
            assert_eq!(overlay.session.as_ref().unwrap().draft, live);
            assert!(!overlay.session.as_ref().unwrap().dirty());
        }
    }

    #[test]
    fn topic_navigation_cannot_bypass_modals_or_pending_work() {
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        for blocker in 0..6 {
            let mut overlay = Overlay::default();
            for key in [Key::Options, Key::Right, Key::Right, Key::NextTopic] {
                overlay.key(key, &live);
            }
            match blocker {
                0 => overlay.busy = true,
                1 => overlay.action_busy = true,
                2 => overlay.confirm_restart(),
                3 => {
                    overlay.key(Key::Enter, &live); // Count MHz text editor.
                    assert!(overlay.text_edit.is_some());
                }
                4 => overlay.interfaces_listed(vec![]),
                _ => overlay.show_report("Connection status".into()),
            }
            assert!(!overlay.select_subtab(3));
            assert_eq!(overlay.key(Key::NextTopic, &live), Effect::None);
            assert_eq!(overlay.key(Key::PreviousTopic, &live), Effect::None);
            let session = overlay.session.as_ref().unwrap();
            assert_eq!(session.advanced_page, Page::Performance);
            assert_eq!(session.row, 0);
            assert_eq!(session.draft, live);
        }
    }

    #[test]
    fn storage_topic_keeps_drafts_and_dispatches_its_last_action() {
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.session.as_mut().unwrap().tab = Tab::Extensions;
        overlay.key(Key::NextTopic, &live);
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live); // Scratch size.
        let changed = overlay
            .session
            .as_ref()
            .unwrap()
            .draft
            .media
            .scratch
            .size_mb;
        assert_ne!(changed, live.media.scratch.size_mb);
        overlay.key(Key::NextTopic, &live);
        overlay.key(Key::PreviousTopic, &live);
        assert_eq!(
            overlay.session.as_ref().unwrap().extensions_page,
            ExtensionsPage::Storage
        );
        overlay.key(Key::Up, &live); // Disk write cache.
        overlay.key(Key::Up, &live); // Export scratch.
        assert_eq!(
            overlay.key(Key::Enter, &live),
            Effect::Storage(Operation::ExportScratch)
        );
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected save");
        };
        assert_eq!(draft.media.scratch.size_mb, changed);
        overlay.save_failed();
        assert_eq!(overlay.session.as_ref().unwrap().draft, draft);
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    #[cfg(all(iris_devices, iris_checkpoints))]
    fn optional_devices_are_drafts_and_checkpoint_restore_requires_confirmation() {
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        let session = overlay.session.as_mut().unwrap();
        session.tab = Tab::Extensions;
        session.extensions_page = ExtensionsPage::Devices;
        session.row = 0;
        overlay.key(Key::Enter, &live);
        assert_eq!(
            live.advanced.extensions.vino,
            crate::extensions::Source::Off
        );
        assert_eq!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .advanced
                .extensions
                .vino,
            crate::extensions::Source::TestPattern
        );
        let session = overlay.session.as_mut().unwrap();
        session.extensions_page = ExtensionsPage::Checkpoints;
        session.row = 3;
        overlay.key(Key::Enter, &live);
        assert!(overlay.dialog.is_none()); // dirty draft blocked
        overlay.report = None;
        let session = overlay.session.as_mut().unwrap();
        session.draft = live.clone();
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay.dialog,
            Some(Dialog::Checkpoint {
                operation: CheckpointOperation::Restore,
                confirm: false
            })
        );
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None);
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Left, &live);
        assert_eq!(
            overlay.key(Key::Enter, &live),
            Effect::Checkpoint(CheckpointOperation::Restore, "checkpoint-1".into())
        );
    }

    #[test]
    fn sgiemu_toggle_is_a_restart_draft_and_discard_keeps_live_settings() {
        if !crate::compat::SGIEMU_OPTIMIZATIONS {
            return; // Unavailable controls are covered separately below.
        }
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        let session = overlay.session.as_mut().unwrap();
        session.tab = Tab::Advanced;
        session.advanced_page = Page::Performance;
        session.row = 8;
        overlay.key(Key::Enter, &live);
        assert!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .advanced
                .expert
                .sgiemu_optimizations
        );
        assert!(!live.advanced.expert.sgiemu_optimizations);
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("expected Save")
        };
        assert!(draft.machine_differs_from(&live));
        overlay.confirm_restart();
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None); // Defaults to Cancel.
        overlay.save_failed();
        assert!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .advanced
                .expert
                .sgiemu_optimizations
        );
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    fn unavailable_rows_ignore_enter_and_backspace_without_losing_saved_preferences() {
        let mut live = Settings {
            tinker: true,
            ..Default::default()
        };
        live.advanced.expert.jit_threads = 4;
        live.advanced.expert.jit_cache = true;
        live.advanced.expert.sgiemu_optimizations = true;
        live.advanced.expert.trace_on_boot = true;
        live.advanced.expert.serial_b = crate::serial::Route::Pty;
        live.machine.prom_boot = crate::settings::PromBoot::Netbsd;
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        for tab in [Tab::General, Tab::Advanced, Tab::Extensions, Tab::Network] {
            for page in Page::ALL {
                for extension in ExtensionsPage::ALL {
                    let session = overlay.session.as_mut().unwrap();
                    session.tab = tab;
                    session.advanced_page = page;
                    session.extensions_page = extension;
                    let count = session.rows().len();
                    for row in 0..count {
                        let session = overlay.session.as_mut().unwrap();
                        session.row = row;
                        if session.unavailable(row).is_none() {
                            continue;
                        }
                        assert_eq!(overlay.key(Key::Enter, &live), Effect::None);
                        assert_eq!(overlay.key(Key::Backspace, &live), Effect::None);
                        assert!(overlay.text_edit.is_none());
                        assert!(overlay.dialog.is_none());
                        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
                    }
                }
            }
        }
    }

    #[test]
    #[cfg(iris_serial)]
    fn serial_routing_and_ports_are_drafts_and_failed_save_keeps_them_open() {
        use crate::serial::Route;
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        for key in [
            Key::Options,
            Key::Right,
            Key::Right,
            Key::NextTopic,
            Key::NextTopic,
            Key::Down,
            Key::Enter,
        ] {
            overlay.key(key, &live);
        }
        let expected = if cfg!(unix) { Route::Pty } else { Route::Off };
        assert_eq!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .advanced
                .expert
                .serial_a,
            expected
        );
        assert_eq!(live.advanced.expert.serial_a, Route::Tcp);
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live);
        overlay.text_input("12345");
        overlay.key(Key::Enter, &live);
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Save expected")
        };
        assert_eq!(draft.advanced.expert.serial_port_a, 12345);
        assert!(draft.machine_differs_from(&live));
        overlay.confirm_restart();
        overlay.key(Key::Enter, &live); // Cancel restart.
        overlay.save_failed();
        assert_eq!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .advanced
                .expert
                .serial_a,
            expected
        );
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    fn advanced_topics_edit_only_drafts_and_runtime_status_is_separate() {
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        for key in [
            Key::Options,
            Key::Right,
            Key::Right,
            Key::NextTopic,
            Key::Enter,
        ] {
            overlay.key(key, &live);
        }
        assert_eq!(
            overlay.session.as_ref().unwrap().advanced_page,
            Page::Performance
        );
        assert!(overlay.text_edit.is_some());
        overlay.text_input("97.5");
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .advanced
                .expert
                .count_mhz
                .map(f64::from),
            Some(97.5)
        );
        assert_eq!(live.advanced.expert.count_mhz, None);
        for key in [
            Key::Escape,
            Key::Left,
            Key::Enter,
            Key::Options,
            Key::Right,
            Key::Right,
        ] {
            overlay.key(key, &live);
        }
        assert!(!overlay.session.as_ref().unwrap().dirty());
        assert_eq!(overlay.session.as_ref().unwrap().advanced_page, Page::Core);
        for key in [Key::NextTopic, Key::NextTopic, Key::Up] {
            overlay.key(key, &live);
        }
        assert_eq!(
            overlay.session.as_ref().unwrap().advanced_page,
            Page::Connections
        );
        overlay.session.as_mut().unwrap().row = 8;
        assert_eq!(overlay.key(Key::Enter, &live), Effect::RuntimeStatus);
        assert!(!overlay.session.as_ref().unwrap().dirty());
    }

    #[test]
    fn storage_actions_confirm_separately_from_drafts_and_consume_busy_keys() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        let action = Action::new(Operation::NextCd(22));
        overlay.action_picked(action.clone());
        assert_eq!(overlay.key(Key::Options, &live), Effect::None);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None); // Cancel by default.
        assert!(overlay.action.is_none());
        assert!(!overlay.session.as_ref().unwrap().dirty());
        overlay.action_picked(action.clone());
        overlay.key(Key::Left, &live);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::RunAction(action));
        overlay.action_busy = true;
        for key in [Key::Quit, Key::Escape, Key::Options, Key::Enter] {
            assert_eq!(overlay.key(key, &live), Effect::None);
        }
        overlay.show_report("Disc changed".into());
        assert!(!overlay.action_busy);
        assert_eq!(overlay.key(Key::Options, &live), Effect::None);
        overlay.key(Key::Enter, &live);
        assert!(overlay.report.is_none());
        assert!(!overlay.session.as_ref().unwrap().dirty());
    }

    #[test]
    fn changer_queue_is_a_saved_draft_and_discard_has_no_actions() {
        let mut live = Settings::default();
        live.media.devices.insert(
            6,
            Medium {
                kind: MediaKind::Cdrom,
                path: "/tmp/boot.iso".into(),
            },
        );
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.action_picked(Action {
            operation: Operation::QueueCd(6),
            path: Some("/tmp/second.iso".into()),
        });
        assert!(overlay.dialog.is_none());
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Save")
        };
        assert_eq!(draft.media.cd_changers[&6], ["/tmp/second.iso"]);
        assert!(draft.machine_differs_from(&live));
        overlay.save_failed();
        for key in [Key::Escape, Key::Left, Key::Enter] {
            assert_eq!(overlay.key(key, &live), Effect::None);
        }
        assert!(overlay.session.is_none());
        assert!(live.media.cd_changers.is_empty());
    }

    fn network_overlay(live: &Settings) -> Overlay {
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, live);
        assert!(
            !overlay
                .session
                .as_ref()
                .unwrap()
                .tabs()
                .contains(&Tab::Network)
        );
        for _ in 0..6 {
            overlay.key(Key::Down, live);
        }
        overlay.key(Key::Enter, live); // Tinker
        for _ in 0..3 {
            overlay.key(Key::Right, live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().tab, Tab::Network);
        overlay
    }

    #[test]
    fn extensions_are_gated_drafted_and_require_restart() {
        let live = Settings::default();
        let mut overlay = network_overlay(&live);
        overlay.key(Key::Right, &live);
        assert_eq!(overlay.session.as_ref().unwrap().tab, Tab::Extensions);
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live); // Two heads.
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Save")
        };
        assert_eq!(draft.machine.heads, 2);
        assert_eq!(live.machine.heads, 1);
        assert!(draft.machine_differs_from(&live));
        overlay.confirm_restart();
        overlay.key(Key::Enter, &live); // Cancel retains the draft.
        assert_eq!(overlay.session.as_ref().unwrap().draft.machine.heads, 2);
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
        assert!(
            !overlay
                .session
                .as_ref()
                .unwrap()
                .tabs()
                .contains(&Tab::Extensions)
        );
    }

    #[test]
    fn media_bus_selector_handles_wide_targets_and_unavailable_assignments() {
        let mut live = Settings::default();
        live.machine.profile = iris::config::MachineProfile::OctaneIp30;
        live.machine.cpu = crate::compat::CpuModel::R10000;
        live.media.devices.insert(
            31,
            Medium {
                kind: MediaKind::Disk,
                path: "/tmp/last.raw".into(),
            },
        );
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.key(Key::Right, &live);
        overlay.key(Key::Up, &live); // Controller selector after target 15.
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Up, &live);
        assert_eq!(overlay.session.as_ref().unwrap().media_slot(), Some(31));
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Right, &live); // Cancel -> disk.
        assert_eq!(
            overlay.key(Key::Enter, &live),
            Effect::Pick {
                id: 31,
                kind: MediaKind::Disk
            }
        );
        overlay.key(Key::Escape, &live); // Cancel picker.
        overlay.key(Key::Left, &live);
        overlay.key(Key::Enter, &live);
        while overlay.session.as_ref().unwrap().draft.machine.profile
            != iris::config::MachineProfile::IndyIp24
        {
            overlay.key(Key::Enter, &live);
        } // Keep the disk while cycling back to Indy.
        let draft = &overlay.session.as_ref().unwrap().draft;
        assert!(draft.media.validate_for(draft.machine.profile).is_err());
        assert!(draft.media.devices.contains_key(&31));
        overlay.key(Key::Right, &live);
        overlay.key(Key::Up, &live); // Selector remains to allow disconnecting bus 1.
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Up, &live);
        let session = overlay.session.as_ref().unwrap();
        assert_eq!(session.media_slot(), Some(31));
        assert!(session.rows()[session.row].1.starts_with("Unavailable"));
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Left, &live); // Remote CD.
        overlay.key(Key::Left, &live); // New disk.
        overlay.key(Key::Left, &live); // Disconnect.
        overlay.key(Key::Enter, &live);
        assert!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .media
                .devices
                .is_empty()
        );
        assert!(live.media.devices.contains_key(&31));
    }

    #[test]
    fn network_editor_validates_and_discard_has_no_runtime_effects() {
        let live = Settings::default();
        let mut overlay = network_overlay(&live);
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live);
        overlay.text_input("invalid");
        overlay.key(Key::Enter, &live);
        assert!(overlay.text_edit.as_ref().unwrap().error.is_some());
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.network,
            live.network
        );
        overlay.key(Key::SelectAll, &live);
        overlay.text_input("10.23.0.0/24");
        overlay.key(Key::Enter, &live);
        assert!(overlay.text_edit.is_none());
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected Save");
        };
        assert_eq!(
            draft.machine_differs_from(&live),
            !crate::compat::LIVE_NETWORK
        );
        assert_eq!(draft.network.nat_subnet, "10.23.0.0/24");
        overlay.confirm_restart();
        overlay.key(Key::Enter, &live); // Cancel restart keeps draft.
        assert!(overlay.session.as_ref().unwrap().dirty());
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    #[cfg(feature = "pcap")]
    fn network_pickers_only_edit_drafts_and_tinker_does_not_clear_settings() {
        let live = Settings::default();
        let mut overlay = network_overlay(&live);
        overlay.session.as_mut().unwrap().row = 3;
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Right, &live); // Cancel -> Choose
        assert_eq!(
            overlay.key(Key::Enter, &live),
            Effect::PickFolder(Folder::Nfs)
        );
        overlay.folder_picked(Folder::Nfs, "/tmp/share".into());
        assert!(live.network.nfs_dir.is_none());
        overlay.session.as_mut().unwrap().row = 0;
        overlay.key(Key::Enter, &live); // PCAP
        overlay.key(Key::Down, &live);
        overlay.key(Key::Down, &live);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::ListInterfaces);
        overlay.interfaces_listed(vec![Interface {
            name: "eth-test".into(),
            label: "Test interface".into(),
        }]);
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .network
                .pcap_interface
                .as_deref(),
            Some("eth-test")
        );
        for _ in 0..3 {
            overlay.key(Key::Left, &live);
        }
        for _ in 0..6 {
            overlay.key(Key::Down, &live);
        }
        overlay.key(Key::Enter, &live); // Hide Tinker.
        let session = overlay.session.as_ref().unwrap();
        assert!(!session.tabs().contains(&Tab::Network));
        assert_eq!(session.draft.network.nfs_dir.as_deref(), Some("/tmp/share"));
        assert!(session.draft.machine_differs_from(&live));
    }

    #[test]
    fn naming_and_selecting_machines_are_drafts_until_save() {
        let mut live = Settings::default();
        live.save_as_machine("Original").unwrap();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.session.as_mut().unwrap().row = 9;
        overlay.key(Key::Enter, &live);
        overlay.text_input("Original");
        overlay.key(Key::Enter, &live);
        assert!(overlay.text_edit.as_ref().unwrap().error.is_some());
        overlay.key(Key::Escape, &live);
        overlay.key(Key::Enter, &live);
        overlay.text_input("Second");
        overlay.key(Key::Enter, &live);
        assert!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .machines
                .contains_key("Second")
        );
        assert!(!live.machines.contains_key("Second"));
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    fn reset_requires_confirmation_and_does_not_save_or_discard_a_draft() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        assert_eq!(overlay.key(Key::Reset, &live), Effect::None);
        assert_eq!(overlay.dialog, Some(Dialog::Reset { confirm: false }));
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None);
        overlay.key(Key::Reset, &live);
        overlay.key(Key::Left, &live);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::Reset);
        overlay.key(Key::Options, &live);
        overlay.key(Key::Enter, &live);
        assert_eq!(overlay.key(Key::Reset, &live), Effect::None);
        assert!(overlay.session.as_ref().unwrap().dirty());
        assert!(overlay.dialog.is_none());
    }

    #[test]
    fn firmware_selection_is_a_draft_and_survives_cancelled_restart() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        for _ in 0..3 {
            overlay.key(Key::Enter, &live);
        }
        let profile = iris::config::MachineProfile::O2Ip32;
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.machine.profile,
            profile
        );
        for _ in 0..7 {
            overlay.key(Key::Down, &live);
        }
        overlay.key(Key::Enter, &live);
        assert_eq!(overlay.dialog, Some(Dialog::Firmware { choice: 2 }));
        overlay.key(Key::Right, &live);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::PickProm);
        overlay.prom_picked(profile, "/tmp/ip32prom.bin".into());
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected Save")
        };
        assert_eq!(draft.machine.prom_path(), Some("/tmp/ip32prom.bin"));
        assert!(draft.machine_differs_from(&live));
        overlay.confirm_restart();
        overlay.key(Key::Enter, &live); // Cancel is the default.
        assert!(overlay.session.as_ref().unwrap().dirty());
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    #[cfg(iris_audio)]
    fn audio_edits_are_drafts_and_do_not_require_a_machine_restart() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        for _ in 0..10 {
            overlay.key(Key::Down, &live);
        }
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live);
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected Save")
        };
        assert!(draft.audio.muted);
        assert_eq!(draft.audio.volume, 90);
        assert!(!draft.machine_differs_from(&live));
        assert!(!live.audio.muted);
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft.audio, live.audio);
    }

    #[test]
    #[cfg(iris_prom)]
    fn prom_console_is_a_restart_draft_and_discard_preserves_live_settings() {
        use crate::settings::PromConsole;
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.session.as_mut().unwrap().row = 13; // PROM console.
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.machine.prom_console,
            PromConsole::Graphics
        );
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.machine.prom_console,
            PromConsole::Serial
        );
        assert_eq!(live.machine.prom_console, PromConsole::KeepExisting);
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("expected Save");
        };
        assert!(draft.machine_differs_from(&live));
        overlay.confirm_restart();
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None); // Cancel restart.
        overlay.save_failed();
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.machine.prom_console,
            PromConsole::Serial
        );
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    #[cfg(iris_prom)]
    fn prom_boot_is_a_restart_draft_and_survives_save_failure() {
        use crate::settings::PromBoot;
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.session.as_mut().unwrap().row = 12; // PROM boot.
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.machine.prom_boot,
            PromBoot::Irix
        );
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.machine.prom_boot,
            PromBoot::Netbsd
        );
        assert_eq!(live.machine.prom_boot, PromBoot::KeepExisting);
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("expected Save");
        };
        assert!(draft.machine_differs_from(&live));
        overlay.confirm_restart();
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None); // Cancel restart.
        assert!(overlay.session.is_some());
        overlay.save_failed();
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.machine.prom_boot,
            PromBoot::Netbsd
        );
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    #[cfg(iris_firmware)]
    fn bundled_firmware_selection_stays_in_the_draft_until_saved() {
        let mut live = Settings::default();
        live.machine.profile = iris::config::MachineProfile::OctaneIp30;
        live.machine.cpu = crate::compat::CpuModel::R10000;
        live.machine.set_prom(Some("/missing/override.bin".into()));
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        for _ in 0..7 {
            overlay.key(Key::Down, &live);
        }
        overlay.key(Key::Enter, &live);
        overlay.key(Key::Left, &live); // Cancel -> Use bundled.
        overlay.key(Key::Enter, &live);
        let draft = &mut overlay.session.as_mut().unwrap().draft;
        assert_eq!(draft.machine.prom_path(), None);
        draft.machine.validate_prom().unwrap();
        assert!(draft.machine_differs_from(&live));
        assert_eq!(live.machine.prom_path(), Some("/missing/override.bin"));
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    fn unsupported_advanced_overrides_do_not_change_on_new_models() {
        let mut live = Settings {
            tinker: true,
            ..Default::default()
        };
        live.machine.profile = iris::config::MachineProfile::O2Ip32;
        live.machine.cpu = crate::compat::CpuModel::R5000;
        let mut overlay = Overlay::default();
        for key in [Key::Options, Key::Right, Key::Right] {
            overlay.key(key, &live);
        }
        for _ in 0..4 {
            overlay.key(Key::Enter, &live);
            overlay.key(Key::Down, &live);
        }
        assert!(!overlay.session.as_ref().unwrap().dirty());
    }

    #[test]
    fn saved_window_scale_preserves_clean_and_dirty_menu_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prismatic.cfg");
        let mut live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        let scale = live.window_scale.step(true);
        live.save_window_scale(&path, scale).unwrap();
        overlay.window_scale_saved(scale);
        assert!(!overlay.session.as_ref().unwrap().dirty());
        overlay.key(Key::Escape, &live);
        assert!(overlay.session.is_none());

        overlay.key(Key::Options, &live);
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live);
        let draft_ram = overlay.session.as_ref().unwrap().draft.machine.ram_mb;
        let scale = scale.step(true);
        live.save_window_scale(&path, scale).unwrap();
        overlay.window_scale_saved(scale);
        assert!(overlay.session.as_ref().unwrap().dirty());
        assert_eq!(Settings::load(&path).unwrap(), live);
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected a Save draft");
        };
        assert_eq!(draft.window_scale, scale);
        assert_eq!(draft.machine.ram_mb, draft_ram);
        overlay.key(Key::Escape, &live);
        overlay.key(Key::Left, &live); // Discard.
        overlay.key(Key::Enter, &live);
        assert!(overlay.session.is_none());
        assert_eq!(Settings::load(&path).unwrap(), live);
        assert_eq!(live.window_scale, scale);
        assert_eq!(live.machine, Settings::default().machine);
    }

    #[test]
    #[cfg(iris_diagnostics)]
    fn debug_changes_are_drafts_until_saved_and_discard_restores_output() {
        use crate::settings::DebugOutput;
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        for key in [Key::Options, Key::Right, Key::Right] {
            overlay.key(key, &live);
        }
        let session = overlay.session.as_mut().unwrap();
        session.row = session
            .rows()
            .iter()
            .position(|(label, _)| *label == "Debug output")
            .unwrap();
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.debug_output,
            DebugOutput::Screen
        );
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected a Save draft");
        };
        assert!(!draft.machine_differs_from(&live));
        assert_eq!(live.debug_output, DebugOutput::Off);
        overlay.save_failed();
        assert!(overlay.session.as_ref().unwrap().dirty());
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.debug_output,
            DebugOutput::Off
        );
    }

    #[test]
    fn gif_options_are_saved_as_a_draft_without_restarting() {
        let live = Settings {
            tinker: true,
            ..Default::default()
        };
        let mut overlay = Overlay::default();
        for key in [
            Key::Options,
            Key::Right,
            Key::Right,
            Key::NextTopic,
            Key::NextTopic,
            Key::NextTopic,
        ] {
            overlay.key(key, &live);
        }
        for label in ["GIF resolution", "GIF frame rate", "GIF encoder"] {
            let session = overlay.session.as_mut().unwrap();
            session.row = session
                .rows()
                .iter()
                .position(|(name, _)| *name == label)
                .unwrap();
            overlay.key(Key::Enter, &live);
        }
        let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
            panic!("Expected save");
        };
        assert_eq!(draft.gif.width, 320);
        assert_eq!(draft.gif.fps, 10);
        assert_eq!(draft.gif.encoder, crate::settings::GifEncoder::Ffmpeg);
        assert!(!draft.machine_differs_from(&live));
        assert_eq!(live.gif, Default::default());
        overlay.save_failed();
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.unwrap().draft.gif, live.gif);
    }

    #[test]
    fn advanced_changes_remain_drafts_survive_hiding_and_can_be_discarded() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        for key in [
            Key::Options,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Enter,
            Key::Right,
            Key::Right,
        ] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().tab, Tab::Advanced);
        for row in 0..5 {
            overlay.key(Key::Enter, &live);
            if row != 4 {
                overlay.key(Key::Down, &live);
            }
        }
        let advanced = overlay.session.as_ref().unwrap().draft.advanced.clone();
        assert_ne!(advanced, live.advanced);
        // Return to General and hide Tinker. Core settings must not reset.
        for key in [
            Key::Left,
            Key::Left,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Enter,
        ] {
            overlay.key(key, &live);
        }
        let session = overlay.session.as_ref().unwrap();
        assert!(!session.tabs().contains(&Tab::Advanced));
        assert_eq!(session.draft.advanced, advanced);
        assert!(
            matches!(overlay.key(Key::Options, &live), Effect::Save(draft) if draft.advanced == advanced)
        );
        overlay.confirm_restart();
        overlay.key(Key::Enter, &live); // Cancel is selected initially.
        assert_eq!(overlay.session.as_ref().unwrap().draft.advanced, advanced);
        for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft, live);
    }

    #[test]
    fn new_disk_form_validates_edits_and_attaches_only_to_the_draft() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        for key in [
            Key::Options,
            Key::Right,
            Key::Enter,
            Key::Left,
            Key::Left,
            Key::Enter,
        ] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.disk_create.as_ref().unwrap().id, 1);
        assert!(!overlay.select_subtab(1));
        for key in [Key::NextMachine, Key::Options, Key::NextTopic] {
            assert_eq!(overlay.key(key, &live), Effect::None);
        }
        overlay.key(Key::Down, &live);
        overlay.key(Key::Enter, &live);
        overlay.text_input("-10");
        overlay.key(Key::Enter, &live);
        assert!(overlay.text_edit.as_ref().unwrap().error.is_some());
        assert_eq!(overlay.disk_create.as_ref().unwrap().size_mib, 4096);
        overlay.key(Key::SelectAll, &live);
        overlay.text_input("8192");
        overlay.key(Key::Enter, &live);
        assert_eq!(overlay.disk_create.as_ref().unwrap().size_mib, 8192);
        overlay.key(Key::Down, &live);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::PickDiskDestination);
        assert!(overlay.busy);
        assert_eq!(overlay.key(Key::Escape, &live), Effect::CancelMedia);
        assert!(overlay.disk_create.is_some());
        overlay.disk_destination_picked("/tmp/new.img".into());
        assert_eq!(
            overlay.key(Key::Enter, &live),
            Effect::CreateDisk(DiskRequest {
                format: DiskFormat::Raw,
                size_mib: 8192,
                path: "/tmp/new.img".into(),
            })
        );
        assert!(!overlay.session.as_ref().unwrap().dirty());
        overlay.disk_created(Err("Cannot write folder".into()));
        assert!(overlay.disk_create.as_ref().unwrap().error.is_some());
        assert_eq!(overlay.disk_create.as_ref().unwrap().size_mib, 8192);
        assert!(matches!(
            overlay.key(Key::Enter, &live),
            Effect::CreateDisk(_)
        ));
        assert_eq!(overlay.key(Key::Escape, &live), Effect::CancelDiskCreation);
        assert_eq!(overlay.key(Key::Escape, &live), Effect::None);
        overlay.disk_created(Ok(None));
        assert!(!overlay.session.as_ref().unwrap().dirty());
        assert!(matches!(
            overlay.key(Key::Enter, &live),
            Effect::CreateDisk(_)
        ));
        let medium = Medium {
            kind: MediaKind::Disk,
            path: "/tmp/new.img".into(),
        };
        overlay.disk_created(Ok(Some(medium.clone())));
        assert!(overlay.disk_create.is_none());
        assert_eq!(
            overlay.session.as_ref().unwrap().draft.media.devices[&1],
            medium
        );
        assert!(live.media.devices.is_empty());
        for key in [Key::Escape, Key::Left, Key::Enter] {
            overlay.key(key, &live);
        }
        assert!(overlay.session.is_none());
        assert!(live.media.devices.is_empty());
    }

    #[test]
    fn new_disk_cancel_format_capabilities_and_quit_confirmation() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.disk_create = Some(DiskCreate::new(18));
        overlay.key(Key::Enter, &live);
        assert_eq!(
            overlay.disk_create.as_ref().unwrap().format,
            if cfg!(iris_chd_cow) {
                DiskFormat::Chd
            } else {
                DiskFormat::Raw
            }
        );
        overlay.key(Key::Escape, &live);
        assert!(overlay.disk_create.is_none());
        assert!(!overlay.session.as_ref().unwrap().dirty());
        overlay.disk_create = Some(DiskCreate::new(18));
        overlay.disk_destination_picked("/tmp/second-bus.img".into());
        assert!(matches!(
            overlay.key(Key::Enter, &live),
            Effect::CreateDisk(_)
        ));
        overlay.key(Key::Quit, &live);
        assert_eq!(overlay.dialog, Some(Dialog::Quit { confirm: false }));
        overlay.key(Key::Enter, &live); // cancel quit, retain active job
        assert!(overlay.disk_create.as_ref().unwrap().progress.is_some());
        overlay.key(Key::Quit, &live);
        overlay.key(Key::Left, &live);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::Quit);
        overlay.saved();
        overlay.disk_created(Ok(Some(Medium {
            kind: MediaKind::Disk,
            path: "late.img".into(),
        })));
        assert!(overlay.session.is_none());
        assert!(overlay.disk_create.is_none());
    }

    #[test]
    fn media_choice_cancel_disconnect_and_discard_preserve_live_devices() {
        let mut live = Settings::default();
        live.media.devices.insert(
            1,
            Medium {
                kind: MediaKind::Disk,
                path: "/disk.img".into(),
            },
        );
        let mut overlay = Overlay::default();
        for key in [Key::Options, Key::Right, Key::Enter] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.dialog, Some(Dialog::Media { id: 1, choice: 5 }));
        overlay.key(Key::Enter, &live);
        assert!(!overlay.session.as_ref().unwrap().dirty());
        for key in [Key::Enter, Key::Left, Key::Left, Key::Left, Key::Enter] {
            overlay.key(key, &live);
        }
        assert!(
            overlay
                .session
                .as_ref()
                .unwrap()
                .draft
                .media
                .devices
                .is_empty()
        );
        assert_eq!(live.media.devices.len(), 1);
        for key in [
            Key::Escape,
            Key::Left,
            Key::Enter,
            Key::Options,
            Key::Right,
            Key::Enter,
            Key::Right,
            Key::Right,
        ] {
            overlay.key(key, &live);
        }
        assert_eq!(
            overlay.key(Key::Enter, &live),
            Effect::Pick {
                id: 1,
                kind: MediaKind::Cdrom
            }
        );
        assert!(overlay.busy);
        assert_eq!(overlay.key(Key::Options, &live), Effect::None);
        assert_eq!(overlay.key(Key::Escape, &live), Effect::CancelMedia);
        assert!(!overlay.session.as_ref().unwrap().dirty());
    }

    #[test]
    fn discard_does_not_change_live_settings() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        for key in [Key::Options, Key::Enter, Key::Escape] {
            overlay.key(key, &live);
        }
        assert!(!live.scanlines);
        assert_eq!(overlay.dialog, Some(Dialog::Unsaved { choice: 2 }));
        overlay.key(Key::Left, &live);
        overlay.key(Key::Enter, &live);
        assert!(overlay.session.is_none());
        overlay.key(Key::Options, &live);
        assert_eq!(overlay.session.unwrap().draft, live);
    }

    #[test]
    fn save_keeps_draft_until_persistence_succeeds() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        for _ in 0..4 {
            overlay.key(Key::Down, &live);
        }
        overlay.key(Key::Enter, &live);
        let effect = overlay.key(Key::Options, &live);
        assert_eq!(
            effect,
            Effect::Save(Settings {
                scanlines: true,
                ..live
            })
        );
        assert!(overlay.session.as_ref().unwrap().dirty());
        overlay.saved();
        assert!(overlay.session.is_none());
    }

    #[test]
    fn advanced_tab_requires_tinker() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.key(Key::Right, &live);
        assert_eq!(overlay.session.as_ref().unwrap().tab, Tab::Media);
        overlay.key(Key::Right, &live);
        assert_eq!(overlay.session.as_ref().unwrap().tab, Tab::About);
        for key in [
            Key::Right,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Enter,
            Key::Right,
            Key::Right,
        ] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().tab, Tab::Advanced);
    }

    #[test]
    fn quit_is_cancelled_by_default_and_dialog_consumes_options_key() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        for key in [Key::Quit, Key::Options, Key::Enter] {
            assert_eq!(overlay.key(key, &live), Effect::None);
        }
        assert!(overlay.dialog.is_none());
        overlay.key(Key::Quit, &live);
        overlay.key(Key::Left, &live);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::Quit);
    }

    #[test]
    fn restart_confirmation_defaults_to_cancel_and_retains_hardware_draft() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        for key in [Key::Options, Key::Down, Key::Enter] {
            overlay.key(key, &live);
        }
        assert_eq!(overlay.session.as_ref().unwrap().draft.machine.ram_mb, 128);
        assert!(matches!(overlay.key(Key::Options, &live), Effect::Save(_)));
        overlay.confirm_restart();
        assert_eq!(overlay.dialog, Some(Dialog::Restart { confirm: false }));
        assert_eq!(overlay.key(Key::Options, &live), Effect::None);
        assert_eq!(overlay.key(Key::Enter, &live), Effect::None);
        assert!(overlay.dialog.is_none());
        assert!(overlay.session.as_ref().unwrap().dirty());
        assert_eq!(live.machine.ram_mb, 64);
        overlay.confirm_restart();
        overlay.key(Key::Left, &live);
        assert!(
            matches!(overlay.key(Key::Enter, &live), Effect::Restart(draft) if draft.machine.ram_mb == 128)
        );
        overlay.save_failed();
        assert!(overlay.dialog.is_none());
        assert!(overlay.session.as_ref().unwrap().dirty());
        for key in [Key::Escape, Key::Left, Key::Enter] {
            overlay.key(key, &live);
        }
        assert!(overlay.session.is_none());
    }
}

#[cfg(test)]
mod headless_draft_tests {
    use super::*;
    #[test]
    fn headless_draft_preserves_live_machine_and_unavailable_preferences() {
        let live = Settings::default();
        let mut overlay = Overlay::default();
        overlay.key(Key::Options, &live);
        overlay.session.as_mut().unwrap().row = 14;
        overlay.key(Key::Enter, &live);
        assert!(!live.machine.headless);
        if crate::headless::AVAILABLE {
            assert!(overlay.session.as_ref().unwrap().draft.machine.headless);
            overlay.session.as_mut().unwrap().row = 15;
            overlay.key(Key::Enter, &live);
            overlay.text_input("/tmp/my Indy");
            overlay.key(Key::Enter, &live);
            assert_eq!(
                overlay
                    .session
                    .as_ref()
                    .unwrap()
                    .draft
                    .machine
                    .serial_pty_link,
                "/tmp/my Indy"
            );
            let Effect::Save(draft) = overlay.key(Key::Options, &live) else {
                panic!("expected save")
            };
            assert!(draft.machine_differs_from(&live));
            overlay.save_failed();
            assert!(overlay.session.as_ref().unwrap().draft.machine.headless);
            for key in [Key::Escape, Key::Left, Key::Enter, Key::Options] {
                overlay.key(key, &live);
            }
            assert_eq!(overlay.session.as_ref().unwrap().draft, live);
        } else {
            assert!(!overlay.session.as_ref().unwrap().draft.machine.headless);
            let mut saved = live.clone();
            saved.machine.headless = true;
            saved.machine.serial_pty_link = "/tmp/preserved".into();
            let loaded: Settings = toml::from_str(&toml::to_string(&saved).unwrap()).unwrap();
            assert_eq!(loaded.machine, saved.machine);
        }
    }
}
