//! Windows' own mobile hotspot, on the fast 5 GHz band: files then go straight
//! from the phone to this PC instead of over the router. Nothing here runs
//! unless the user presses the button for it.

use crate::wifi::{self, Wifi};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager as Manager, TetheringOperationStatus as Status, TetheringOperationalState as State,
    TetheringWiFiBand as Band,
};

#[derive(Clone, PartialEq, Debug)]
pub struct Hotspot {
    /// What a phone needs to join; only while it is on.
    pub join: Option<Wifi>,
    /// It is set to use 5 GHz only.
    pub fast: bool,
    /// This PC's Wi-Fi can make a hotspot on 5 GHz.
    pub can_fast: bool,
}

fn manager() -> Result<Manager, String> {
    let p = NetworkInformation::GetInternetConnectionProfile()
        .map_err(|_| "Windows can only start its hotspot while this PC is connected to a network.")?;
    Manager::CreateFromConnectionProfile(&p).map_err(|_| "Windows does not offer a mobile hotspot on this PC.".into())
}

fn look(m: &Manager) -> windows::core::Result<Hotspot> {
    let c = m.GetCurrentAccessPointConfiguration()?;
    let on = m.TetheringOperationalState()? == State::On;
    Ok(Hotspot {
        join: if on {
            Some(wifi::with_password(
                &c.Ssid()?.to_string(),
                &c.Passphrase()?.to_string(),
            ))
        } else {
            None
        },
        // Older versions of Windows do not know about bands.
        fast: c.Band().is_ok_and(|b| b == Band::FiveGigahertz),
        can_fast: c.IsBandSupported(Band::FiveGigahertz).unwrap_or(false),
    })
}

fn plain(e: windows::core::Error) -> String {
    format!("Windows could not do it: {}", e.message().trim())
}

pub fn read() -> Result<Hotspot, String> {
    look(&manager()?).map_err(plain)
}

fn told(s: Status) -> Result<(), String> {
    Err(match s {
        Status::Success | Status::AlreadyOn => return Ok(()),
        Status::WiFiDeviceOff => "Wi-Fi is switched off on this PC. Switch it on first.",
        Status::OperationInProgress => "Windows is still busy with the hotspot. Try again in a moment.",
        Status::RadioRestriction | Status::BandInterference => {
            "This PC's Wi-Fi cannot make a 5 GHz hotspot right now. Choose another band in Windows' hotspot settings."
        }
        _ => "Windows could not start the hotspot. Try it in Windows' hotspot settings.",
    }
    .into())
}

/// Switches it on, on 5 GHz where this PC can. Takes a few seconds.
pub fn start() -> Result<Hotspot, String> {
    let m = manager()?;
    let now = look(&m).map_err(plain)?;
    if now.can_fast && !now.fast {
        if now.join.is_some() {
            // A band is taken over only at the start.
            stop()?;
        }
        let set = || {
            let c = m.GetCurrentAccessPointConfiguration()?;
            c.SetBand(Band::FiveGigahertz)?;
            m.ConfigureAccessPointAsync(&c)?.get()
        };
        set().map_err(plain)?;
    }
    if m.TetheringOperationalState().map_err(plain)? != State::On {
        let r = m.StartTetheringAsync().and_then(|a| a.get()).map_err(plain)?;
        told(r.Status().map_err(plain)?)?;
    }
    look(&m).map_err(plain)
}

pub fn stop() -> Result<Hotspot, String> {
    let m = manager()?;
    let r = m.StopTetheringAsync().and_then(|a| a.get()).map_err(plain)?;
    if r.Status().map_err(plain)? != Status::Success {
        return Err("Windows could not switch the hotspot off. Try it in Windows' hotspot settings.".into());
    }
    look(&m).map_err(plain)
}

/// What files reach on a Wi-Fi link of this speed (bits per second) when they
/// come over the router: MB per second, from and to. A good half of the link
/// is left for data, and the way from the phone to the router takes its share.
pub fn over_router(link: u64) -> (u64, u64) {
    let mb = link as f64 / 8e6;
    ((mb * 0.3).max(1.0) as u64, (mb * 0.55).max(2.0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_of_windows() {
        assert!(told(Status::Success).is_ok() && told(Status::AlreadyOn).is_ok());
        for s in [
            Status::WiFiDeviceOff,
            Status::BandInterference,
            Status::Unknown,
            Status(99),
        ] {
            assert!(told(s).is_err());
        }
    }

    #[test]
    fn this_pc_can_be_read() {
        // Only looks; what is found depends on the PC.
        if let Ok(h) = read() {
            eprintln!("on {}, 5 GHz {}, can {}", h.join.is_some(), h.fast, h.can_fast);
        }
    }

    #[test]
    fn speeds() {
        assert_eq!(over_router(200_000_000), (7, 13));
        assert_eq!(over_router(0), (1, 2));
    }
}
