//! Bluetooth LE link to the recorder: the same line protocol as over USB (`firmware/main/ble_link.h`).
//!
//! The recorder only talks to computers it is paired with, and only accepts a pairing for a minute
//! after it was asked to over the cable.
use std::io::{ErrorKind, Read, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use btleplug::api::{
    Central, CentralState, Characteristic, ConnectionParameterPreset, Manager as _, Peripheral as _,
    RetrievePeripheralsOptions, ScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::runtime::Runtime;
use tokio::time::timeout;
use uuid::Uuid;

use crate::device::{Board, Link};

const SERVICE: Uuid = Uuid::from_u128(0xe90a1000_2a5b_4b7e_9c3d_1f2a4b5c6d7e);
const COMMANDS: Uuid = Uuid::from_u128(0xe90a1001_2a5b_4b7e_9c3d_1f2a4b5c6d7e);
const ANSWERS: Uuid = Uuid::from_u128(0xe90a1002_2a5b_4b7e_9c3d_1f2a4b5c6d7e);

const SCAN: Duration = Duration::from_secs(8);
const STEP: Duration = Duration::from_secs(15);

fn rt() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("bluetooth")
            .enable_all()
            .build()
            .expect("the Bluetooth thread could not start")
    })
}

async fn adapter() -> Result<Adapter> {
    let a = Manager::new().await?.adapters().await?.into_iter().next().context("this computer has no Bluetooth")?;
    if a.adapter_state().await? == CentralState::PoweredOff {
        bail!("Bluetooth is switched off on this computer");
    }
    Ok(a)
}

/// Find a recorder: one already connected to this computer, or listen until one is heard.
/// `None` when it is not around or `stop` says so.
async fn find(a: &Adapter, id: Option<&str>, stop: &(dyn Fn() -> bool + Sync)) -> Result<Option<Peripheral>> {
    // A connected recorder stays silent. The system can hold on to a connection after an app closed.
    let known = RetrievePeripheralsOptions { identifiers: None, services: Some(vec![SERVICE]) };
    if let Ok(Ok(l)) = timeout(STEP, a.retrieve_peripherals(known)).await {
        if let Some(p) = l.into_iter().find(|p| id.is_none_or(|id| p.id().to_string() == id)) {
            return Ok(Some(p));
        }
    }
    a.start_scan(ScanFilter { services: vec![SERVICE] }).await?;
    let end = Instant::now() + SCAN;
    let mut found = None;
    while found.is_none() && Instant::now() < end && !stop() {
        tokio::time::sleep(Duration::from_millis(250)).await;
        for p in a.peripherals().await? {
            // Some systems ignore the filter, so look at what is advertised too.
            let ours = p.properties().await?.is_some_and(|x| x.services.contains(&SERVICE));
            if ours && id.is_none_or(|id| p.id().to_string() == id) {
                found = Some(p);
                break;
            }
        }
    }
    let _ = a.stop_scan().await;
    Ok(found)
}

struct BleLink {
    dev: Peripheral,
    commands: Characteristic,
    inbox: Receiver<Vec<u8>>,
    rest: Vec<u8>,
}

impl BleLink {
    async fn open(dev: Peripheral) -> Result<Self> {
        let r = Self::setup(&dev).await;
        if r.is_err() {
            let _ = timeout(STEP, dev.disconnect()).await;
        }
        let (commands, inbox) = r?;
        Ok(Self { dev, commands, inbox, rest: Vec::new() })
    }

    async fn setup(dev: &Peripheral) -> Result<(Characteristic, Receiver<Vec<u8>>)> {
        dev.connect_with_timeout(STEP).await.context("cannot connect")?;
        dev.discover_services_with_timeout(STEP).await?;
        let find = |id| dev.characteristics().into_iter().find(|c| c.uuid == id).context("not a recorder");
        let (commands, answers) = (find(COMMANDS)?, find(ANSWERS)?);
        let _ = dev.request_connection_parameters(ConnectionParameterPreset::ThroughputOptimized).await;
        let mut stream = dev.notifications().await?;
        let (tx, inbox) = channel();
        tokio::spawn(async move {
            while let Some(n) = stream.next().await {
                if n.uuid == ANSWERS && tx.send(n.value).is_err() {
                    break;
                }
            }
        });
        timeout(STEP, dev.subscribe(&answers)).await??;
        Ok((commands, inbox))
    }
}

impl Drop for BleLink {
    fn drop(&mut self) {
        let _ = rt().block_on(async { timeout(STEP, self.dev.disconnect()).await });
    }
}

impl Read for BleLink {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        if self.rest.is_empty() {
            self.rest = match self.inbox.recv_timeout(Duration::from_millis(100)) {
                Ok(d) => d,
                Err(RecvTimeoutError::Timeout) if rt().block_on(self.dev.is_connected()).unwrap_or(false) => {
                    return Err(ErrorKind::TimedOut.into());
                }
                Err(_) => return Err(std::io::Error::new(ErrorKind::BrokenPipe, "Bluetooth connection lost")),
            };
        }
        let n = b.len().min(self.rest.len());
        b[..n].copy_from_slice(&self.rest[..n]);
        self.rest.drain(..n);
        Ok(n)
    }
}

impl Write for BleLink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let n = b.len().min(usize::from(self.dev.mtu().saturating_sub(3)).clamp(20, 200));
        rt().block_on(async { timeout(STEP, self.dev.write(&self.commands, &b[..n], WriteType::WithResponse)).await })
            .map_err(std::io::Error::other)?
            .map_err(std::io::Error::other)?;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn link(id: &str, stop: &(dyn Fn() -> bool + Sync)) -> Result<Option<BleLink>> {
    rt().block_on(async {
        match find(&adapter().await?, Some(id), stop).await? {
            Some(dev) => BleLink::open(dev).await.map(Some),
            None => Ok(None),
        }
    })
}

/// Connect to a paired recorder; `None` when it is not in range. `stop` ends the search early.
pub fn open(id: &str, stop: &(dyn Fn() -> bool + Sync)) -> Result<Option<Board>> {
    let Some(first) = link(id, stop)? else { return Ok(None) };
    let mut first = Some(first);
    let id = id.to_string();
    let mut b = Board::with_opener(Box::new(move || {
        let l = match first.take() {
            Some(l) => l,
            None => link(&id, &|| false)?.context("the recorder is out of Bluetooth range")?,
        };
        Ok(Box::new(l) as Box<dyn Link>)
    }))?;
    b.wireless = true;
    b.ping()?;
    Ok(Some(b))
}

/// Pair with the recorder nearby that is accepting it, and check that it answers. Returns its id for `open`.
pub fn pair() -> Result<String> {
    let id = rt().block_on(async {
        let dev =
            find(&adapter().await?, None, &|| false).await?.context("the recorder was not found over Bluetooth")?;
        system::pair(&dev).await?;
        anyhow::Ok(dev.id().to_string())
    })?;
    open(&id, &|| false)?.context("the recorder went out of Bluetooth range")?;
    Ok(id)
}

/// Remove the pairing from this computer, as far as the system lets an app do that.
pub fn forget(id: &str) {
    let _ = rt().block_on(timeout(STEP, system::forget(id)));
}

#[cfg(windows)]
mod system {
    //! Windows does not pair on its own when a device asks for encryption.
    use super::*;
    use std::future::IntoFuture;

    use btleplug::api::BDAddr;
    use windows::Devices::Bluetooth::BluetoothLEDevice;
    use windows::Devices::Enumeration::{
        DeviceInformationCustomPairing, DeviceInformationPairing, DevicePairingKinds, DevicePairingProtectionLevel,
        DevicePairingRequestedEventArgs, DevicePairingResultStatus,
    };
    use windows::Foundation::TypedEventHandler;

    async fn pairing(addr: BDAddr) -> Result<DeviceInformationPairing> {
        let dev = BluetoothLEDevice::FromBluetoothAddressAsync(addr.into())?.await?;
        Ok(dev.DeviceInformation()?.Pairing()?)
    }

    pub async fn pair(dev: &Peripheral) -> Result<()> {
        // The recorder may have lost its side (reinstalled), so always start afresh.
        let old = pairing(dev.address()).await?;
        if old.IsPaired()? {
            old.UnpairAsync()?.await?;
        }
        let custom = pairing(dev.address()).await?.Custom()?;
        let accept =
            TypedEventHandler::<DeviceInformationCustomPairing, DevicePairingRequestedEventArgs>::new(|_, a| {
                a.as_ref().map_or(Ok(()), |a| a.Accept())
            });
        let token = custom.PairingRequested(&accept)?;
        let r = timeout(
            Duration::from_secs(30),
            custom
                .PairWithProtectionLevelAsync(
                    DevicePairingKinds::ConfirmOnly,
                    DevicePairingProtectionLevel::Encryption,
                )?
                .into_future(),
        )
        .await;
        custom.RemovePairingRequested(token)?;
        match r.context("Windows took too long to pair")??.Status()? {
            DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired => Ok(()),
            s => bail!("Windows could not pair with the recorder (code {})", s.0),
        }
    }

    pub async fn forget(id: &str) -> Result<()> {
        let p = pairing(id.parse()?).await?;
        if p.IsPaired()? {
            p.UnpairAsync()?.await?;
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod system {
    //! macOS and Linux pair by themselves at the first encrypted write.
    use super::*;
    pub async fn pair(_: &Peripheral) -> Result<()> {
        Ok(())
    }
    pub async fn forget(_: &str) -> Result<()> {
        Ok(())
    }
}
