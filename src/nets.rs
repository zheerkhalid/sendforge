//! The networks of this PC, and which address a phone can reach.

use std::net::Ipv4Addr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Wifi,
    Cable,
    /// This PC is the hotspot.
    Hotspot,
    Other,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Net {
    /// Windows' own name of the connection.
    pub name: String,
    pub ip: Ipv4Addr,
    pub kind: Kind,
    pub gateway: bool,
    /// Made by a program: a virtual machine, a VPN.
    pub made_up: bool,
    /// Windows' identity of the adapter.
    pub guid: String,
}

impl Net {
    pub fn label(&self) -> String {
        match self.kind {
            Kind::Hotspot => format!("Mobile hotspot ({})", self.ip),
            _ => format!("{} ({})", self.name, self.ip),
        }
    }
    fn rank(&self) -> u8 {
        match (self.made_up, self.gateway, self.kind) {
            (false, true, Kind::Wifi) => 0,
            (false, true, _) => 1,
            (false, false, Kind::Hotspot) => 2,
            (false, false, _) => 3,
            (true, ..) => 4,
        }
    }
}

fn looks_made_up(text: &str) -> bool {
    const WORDS: [&str; 17] = [
        "hyper-v",
        "vethernet",
        "vmware",
        "virtualbox",
        "wsl",
        "docker",
        "tap-",
        "wintun",
        "wireguard",
        "tailscale",
        "zerotier",
        "openvpn",
        "vpn",
        "npcap",
        "loopback",
        "hamachi",
        "nordlynx",
    ];
    let t = text.to_lowercase();
    WORDS.iter().any(|w| t.contains(w))
}

/// Best first: where a phone at home most likely is.
pub fn sorted(mut v: Vec<Net>) -> Vec<Net> {
    // An address Windows made up itself means: not really connected.
    if v.iter().any(|n| !n.ip.is_link_local()) {
        v.retain(|n| !n.ip.is_link_local());
    }
    v.sort_by(|a, b| a.rank().cmp(&b.rank()).then_with(|| a.name.cmp(&b.name)));
    v
}

pub fn list() -> Vec<Net> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    let mut out = Vec::new();
    for _ in 0..4 {
        // Numbers of 8 bytes keep the list aligned.
        let mut buf = vec![0u64; size as usize / 8 + 1];
        let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        // SAFETY: the buffer has at least `size` bytes.
        let r = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut size) };
        if r == 111 {
            continue;
        }
        if r != 0 {
            break;
        }
        let mut p = first as *const IP_ADAPTER_ADDRESSES_LH;
        // SAFETY: Windows filled a linked list that stays inside the buffer.
        while let Some(a) = unsafe { p.as_ref() } {
            p = a.Next;
            // 24: loopback, 131: tunnel.
            if a.OperStatus != IfOperStatusUp || a.IfType == 24 || a.IfType == 131 {
                continue;
            }
            let text = |s: windows::core::PWSTR| {
                if s.is_null() {
                    String::new()
                } else {
                    unsafe { s.to_string() }.unwrap_or_default()
                }
            };
            let (name, about) = (text(a.FriendlyName), text(a.Description));
            let direct = about.to_lowercase().contains("wi-fi direct virtual");
            let mut u = a.FirstUnicastAddress;
            while let Some(x) = unsafe { u.as_ref() } {
                u = x.Next;
                let s = x.Address.lpSockaddr as *const SOCKADDR_IN;
                let Some(s) = (unsafe { s.as_ref() }).filter(|s| s.sin_family == AF_INET) else {
                    continue;
                };
                let ip = Ipv4Addr::from(unsafe { s.sin_addr.S_un.S_addr }.to_ne_bytes());
                if !crate::server::is_local(&ip.into()) || ip.is_loopback() {
                    continue;
                }
                out.push(Net {
                    kind: match a.IfType {
                        _ if direct => Kind::Hotspot,
                        71 => Kind::Wifi,
                        6 => Kind::Cable,
                        _ => Kind::Other,
                    },
                    gateway: !a.FirstGatewayAddress.is_null(),
                    made_up: !direct && (looks_made_up(&name) || looks_made_up(&about)),
                    guid: unsafe { a.AdapterName.to_string() }.unwrap_or_default(),
                    name: name.clone(),
                    ip,
                });
            }
        }
        break;
    }
    sorted(out)
}

/// Whether Windows treats this network as a public one. `None`: not known.
pub fn is_public(guid: &str) -> Option<bool> {
    use windows::Win32::Networking::NetworkListManager::{
        INetworkConnection, INetworkListManager, NetworkListManager, NLM_NETWORK_CATEGORY_PUBLIC,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    // SAFETY: plain COM calls on a thread of their own; every pointer is checked.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let m: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let all = m.GetNetworkConnections().ok()?;
        loop {
            let mut one: [Option<INetworkConnection>; 1] = [None];
            let mut n = 0;
            all.Next(&mut one, Some(&mut n)).ok()?;
            let c = one[0].take().filter(|_| n == 1)?;
            let id = format!("{{{:?}}}", c.GetAdapterId().ok()?);
            if id.eq_ignore_ascii_case(guid) {
                let cat = c.GetNetwork().ok()?.GetCategory().ok()?;
                return Some(cat == NLM_NETWORK_CATEGORY_PUBLIC);
            }
        }
    }
}

/// How fast the link of this adapter is right now, in bits per second.
pub fn speed(guid: &str) -> Option<u64> {
    use windows::Win32::NetworkManagement::IpHelper::{ConvertInterfaceGuidToLuid, GetIfEntry2, MIB_IF_ROW2};
    let id = crate::wifi::identity(guid)?;
    let mut row = MIB_IF_ROW2::default();
    // SAFETY: both only fill what they are given.
    let ok =
        unsafe { ConvertInterfaceGuidToLuid(&id, &mut row.InterfaceLuid).is_ok() && GetIfEntry2(&mut row).is_ok() };
    (ok && row.TransmitLinkSpeed > 0 && row.TransmitLinkSpeed < u64::MAX)
        .then(|| row.TransmitLinkSpeed.min(row.ReceiveLinkSpeed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(name: &str, ip: &str, kind: Kind, gateway: bool) -> Net {
        Net {
            name: name.into(),
            ip: ip.parse().unwrap(),
            kind,
            gateway,
            made_up: looks_made_up(name),
            guid: String::new(),
        }
    }

    #[test]
    fn the_likely_network_comes_first() {
        let v = sorted(vec![
            net("vEthernet (WSL)", "172.20.1.1", Kind::Cable, false),
            net("Tailscale", "100.70.1.1", Kind::Other, true),
            net("Local Area Connection* 2", "192.168.137.1", Kind::Hotspot, false),
            net("Ethernet 5", "169.254.1.1", Kind::Cable, false),
            net("Ethernet", "192.168.1.5", Kind::Cable, true),
            net("Wi-Fi", "192.168.1.6", Kind::Wifi, true),
        ]);
        let names: Vec<&str> = v.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Wi-Fi",
                "Ethernet",
                "Local Area Connection* 2",
                "Tailscale",
                "vEthernet (WSL)"
            ]
        );
        assert_eq!(
            sorted(vec![net("Ethernet", "169.254.1.1", Kind::Cable, false)]).len(),
            1
        );
        assert!(v[2].label().starts_with("Mobile hotspot"));
    }

    #[test]
    fn this_pc_can_be_read() {
        // Only that it works; what is found depends on the PC.
        for n in list() {
            assert!(crate::server::is_local(&n.ip.into()) && !n.name.is_empty() && n.guid.starts_with('{'));
            let _ = is_public(&n.guid);
            assert_ne!(speed(&n.guid), Some(0));
        }
        assert!(is_public("{none}").is_none() && speed("{none}").is_none());
    }
}
