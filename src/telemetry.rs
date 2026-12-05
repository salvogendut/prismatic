//! Bounded worker-side samples; no UI code reads emulated devices.
use crate::activity;
#[cfg(iris_slot_devices)]
use crate::compat::ScsiTopology;
use iris::workstation::Workstation;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cpu {
    pub mips_tenths: u64,
    pub tick_hz_tenths: u64,
    pub expected_hz_tenths: Option<u64>,
}
impl Cpu {
    // No programmed timer (PROM) or a stopped machine is neutral, not a fault.
    pub fn ticks_ok(&self, running: bool) -> Option<bool> {
        let expected = self.expected_hz_tenths.filter(|&n| n > 0)?;
        running.then(|| self.tick_hz_tenths.abs_diff(expected) <= expected / 10)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Jit {
    pub arena: u8,
    pub queue: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub cpus: Vec<Cpu>,
    pub network_rx_available: bool,
    pub audio: bool,
    pub extra_storage: bool,
    pub panel: Option<(bool, bool)>,
    pub jit: Option<Jit>,
    pub graphics_pending: Option<usize>,
}

#[derive(Default)]
pub struct Sampler {
    network: Option<(u64, u64)>,
    #[cfg(iris_audio_frames)]
    audio: Option<u64>,
    #[cfg(iris_disk_activity)]
    disks: Vec<Vec<iris::scsi::DiskCounts>>,
    #[cfg(iris_activity_status)]
    flushes: Option<u32>,
}
impl Sampler {
    fn network_events(&mut self, tx: u64, rx: u64) -> u128 {
        let previous = self.network.replace((tx, rx));
        previous.map_or(0, |(a, b)| {
            (if tx != a { activity::NET_TX } else { 0 })
                | (if rx != b { activity::NET_RX } else { 0 })
        })
    }

    #[cfg(iris_disk_activity)]
    fn disk_events(&mut self, disks: Vec<Vec<iris::scsi::DiskCounts>>, scsi: usize) -> u128 {
        let mut events = 0;
        for (bus, targets) in disks.iter().enumerate() {
            for (id, current) in targets.iter().enumerate() {
                let Some(old) = self.disks.get(bus).and_then(|b| b.get(id)) else {
                    continue;
                };
                let (read, write) = if bus < scsi && bus < 2 && (1..=15).contains(&id) {
                    let slot = (bus * 16 + id) as u8;
                    (activity::disk_read(slot), activity::disk_write(slot))
                } else {
                    (activity::EXT_READ, activity::EXT_WRITE)
                };
                if current.reads > old.reads {
                    events |= read;
                }
                if current.writes > old.writes {
                    events |= write;
                }
            }
        }
        self.disks = disks;
        events
    }

    pub fn sample(
        &mut self,
        machine: &dyn Workstation,
        profile: iris::config::MachineProfile,
    ) -> (Status, u128) {
        let mut status = Status::default();
        let mut events = 0;
        #[cfg(not(iris_disk_activity))]
        let _ = profile;
        #[cfg(iris_activity_status)]
        if let Some(source) = machine.activity_status() {
            let sample = source.telemetry();
            events |= self.network_events(sample.network_tx, sample.network_rx);
            status.network_rx_available = true;
            status.panel = Some((
                sample.panel & iris::status::hb::LED_RED != 0,
                sample.panel & iris::status::hb::LED_GREEN != 0,
            ));
            status.cpus = sample
                .rates
                .cpus()
                .iter()
                .take(activity::MAX_CPUS)
                .map(|cpu| Cpu {
                    mips_tenths: (cpu.mips * 10.0).round() as u64,
                    tick_hz_tenths: (cpu.tick_hz * 10.0).round() as u64,
                    expected_hz_tenths: cpu.expected_hz.map(|hz| (hz * 10.0).round() as u64),
                })
                .collect();
            if cfg!(feature = "jitv2") {
                status.jit = Some(Jit {
                    arena: sample.jit_arena_fill,
                    queue: sample.jit_queue_fill,
                });
                if self
                    .flushes
                    .replace(sample.jit_flushes)
                    .is_some_and(|last| last != sample.jit_flushes)
                {
                    events |= activity::JIT_FLUSH;
                }
            }
            status.graphics_pending = sample.graphics_pending;
        }
        if !status.network_rx_available {
            // Older cores expose only guest-originated IP traffic. Never
            // present that as RX or guess a direction from a combined lamp.
            events |= self.network_events(machine.net_guest_frames(), 0);
        }
        #[cfg(iris_audio_frames)]
        {
            let audio = machine.audio_frames();
            status.audio = audio.is_some();
            if matches!((self.audio, audio), (Some(a), Some(b)) if b > a) {
                events |= activity::AUDIO;
            }
            self.audio = audio;
        }
        #[cfg(iris_disk_activity)]
        {
            let disks = machine.disk_activity();
            let scsi = usize::from(profile.scsi_controllers());
            status.extra_storage = disks.len() > scsi;
            events |= self.disk_events(disks, scsi);
        }
        #[cfg(not(iris_bar_pixels))]
        {
            status.network_rx_available = true;
        } // Legacy Renderer receives both heartbeat bits.
        (status, events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_directions_are_independent_and_new_machines_start_dark() {
        let mut sampler = Sampler::default();
        assert_eq!(sampler.network_events(10, 4), 0);
        assert_eq!(sampler.network_events(11, 4), activity::NET_TX);
        assert_eq!(sampler.network_events(11, 5), activity::NET_RX);
        assert_eq!(
            sampler.network_events(12, 6),
            activity::NET_TX | activity::NET_RX
        );
        assert_eq!(sampler.network_events(12, 6), 0);
        let now = std::time::Instant::now();
        let mut leds = activity::Leds::default();
        leds.update(activity::NET_TX, now);
        leds.update(
            activity::NET_RX,
            now + std::time::Duration::from_millis(100),
        );
        leds.update(0, now + std::time::Duration::from_millis(151));
        assert_eq!(leds.lit, activity::NET_RX);
    }

    #[cfg(iris_disk_activity)]
    #[test]
    fn native_storage_tracks_buses_extensions_and_counter_resets() {
        let mut sampler = Sampler::default();
        let mut disks = vec![vec![iris::scsi::DiskCounts::default(); 16]; 3];
        assert_eq!(sampler.disk_events(disks.clone(), 2), 0);
        disks[0][1].reads = 1;
        disks[1][1].writes = 1;
        disks[2][0].reads = 1;
        disks[2][15].writes = 1;
        assert_eq!(
            sampler.disk_events(disks.clone(), 2),
            activity::disk_read(1)
                | activity::disk_write(17)
                | activity::EXT_READ
                | activity::EXT_WRITE
        );
        assert_eq!(sampler.disk_events(disks.clone(), 2), 0);
        // Recreated/reset devices must not flash from an underflow.
        disks[0][1].reads = 0;
        disks[1][1].writes = 0;
        assert_eq!(sampler.disk_events(disks.clone(), 2), 0);
        disks[0][1].reads = 1;
        assert_eq!(sampler.disk_events(disks, 2), activity::disk_read(1));
    }

    #[test]
    fn timer_health_is_neutral_in_prom_and_while_paused() {
        let mut cpu = Cpu::default();
        assert_eq!(cpu.ticks_ok(true), None);
        cpu.expected_hz_tenths = Some(1000);
        assert_eq!(cpu.ticks_ok(false), None);
        assert_eq!(cpu.ticks_ok(true), Some(false));
        cpu.tick_hz_tenths = 950;
        assert_eq!(cpu.ticks_ok(true), Some(true));
        cpu.tick_hz_tenths = 800;
        assert_eq!(cpu.ticks_ok(true), Some(false));
    }
}
