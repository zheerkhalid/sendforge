//! A second QR code that lets a phone join the Wi-Fi this PC uses. The
//! password is read from Windows only when the user asks for this code, is
//! only drawn in it, and is never stored or sent.

use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanFreeMemory, WlanGetProfile, WlanOpenHandle,
    WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_PROFILE_GET_PLAINTEXT_KEY,
};

#[derive(Debug, PartialEq, Clone)]
pub struct Wifi {
    pub name: String,
    /// What the QR code says.
    pub code: String,
}

/// The value of the first `<tag>` in Windows' description of a network.
fn value(xml: &str, tag: &str) -> Option<String> {
    let a = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    let b = a + xml[a..].find(&format!("</{tag}>"))?;
    Some(
        xml[a..b]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

fn escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if "\\;,:\"".contains(c) {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// The code of a network whose name and password are known.
pub fn with_password(name: &str, key: &str) -> Wifi {
    Wifi {
        code: format!("WIFI:T:WPA;S:{};P:{};;", escape(name), escape(key)),
        name: name.into(),
    }
}

pub fn from_profile(xml: &str) -> Result<Wifi, String> {
    let ssid = value(xml, "SSID").unwrap_or_default();
    let name = value(&ssid, "name")
        .or_else(|| value(xml, "name"))
        .ok_or("Windows did not say which Wi-Fi this is.")?;
    let auth = value(xml, "authentication").unwrap_or_default();
    let hidden = if value(xml, "nonBroadcast").as_deref() == Some("true") {
        "H:true;"
    } else {
        ""
    };
    let kind = match auth.as_str() {
        "open" | "OWE" => {
            return Ok(Wifi {
                code: format!("WIFI:T:nopass;S:{};{hidden};", escape(&name)),
                name,
            })
        }
        // Phones read "WPA" for all versions, WPA3 included.
        "WPAPSK" | "WPA2PSK" | "WPA3SAE" => "WPA",
        _ => return Err("This Wi-Fi uses a sign-in of its own, so a code cannot be made for it.".into()),
    };
    let key = value(xml, "keyMaterial")
        .filter(|_| value(xml, "protected").as_deref() != Some("true"))
        .ok_or("Windows does not give out the password of this Wi-Fi.")?;
    Ok(Wifi {
        code: format!("WIFI:T:{kind};S:{};P:{};{hidden};", escape(&name), escape(&key)),
        name,
    })
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened by us, closed once.
        unsafe {
            WlanCloseHandle(self.0, None);
        }
    }
}

/// Windows' library ends the program on a text that is no identity, so it is
/// looked at first.
pub fn identity(s: &str) -> Option<GUID> {
    let s = s.trim_matches(['{', '}']);
    let right = s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        });
    right.then(|| GUID::from(s))
}

/// For the adapter with this identity ("{...}").
pub fn current(guid: &str) -> Result<Wifi, String> {
    let id = identity(guid).ok_or("This network is not Wi-Fi.")?;
    let (mut v, mut h) = (0, HANDLE::default());
    // SAFETY: every pointer Windows returns is checked, copied and freed.
    unsafe {
        if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
            return Err("Windows' Wi-Fi service is not running.".into());
        }
        let h = Handle(h);
        let (mut size, mut data) = (0u32, std::ptr::null_mut());
        let r = WlanQueryInterface(
            h.0,
            &id,
            wlan_intf_opcode_current_connection,
            None,
            &mut size,
            &mut data,
            None,
        );
        if r != 0 || data.is_null() || (size as usize) < std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
            return Err(
                "Windows does not say which Wi-Fi is in use. It may want the location permission for it.".into(),
            );
        }
        let name = (*(data as *const WLAN_CONNECTION_ATTRIBUTES)).strProfileName;
        WlanFreeMemory(data);
        let (mut xml, mut flags) = (PWSTR::null(), WLAN_PROFILE_GET_PLAINTEXT_KEY);
        let r = WlanGetProfile(h.0, &id, PCWSTR(name.as_ptr()), None, &mut xml, Some(&mut flags), None);
        if r != 0 || xml.is_null() {
            return Err("Windows does not give out the password of this Wi-Fi.".into());
        }
        let text = xml.to_string().unwrap_or_default();
        WlanFreeMemory(xml.0 as *const _);
        from_profile(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xml(auth: &str, protected: &str, key: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?><WLANProfile><name>Profile</name><SSIDConfig><SSID><hex>41</hex><name>Caf&amp;e; 5G</name></SSID></SSIDConfig>\
             <MSM><security><authEncryption><authentication>{auth}</authentication></authEncryption>\
             <sharedKey><protected>{protected}</protected><keyMaterial>{key}</keyMaterial></sharedKey></security></MSM></WLANProfile>"
        )
    }

    #[test]
    fn odd_identities_do_not_crash() {
        assert!(identity("{01234567-89ab-CDEF-0123-456789abcdef}").is_some());
        for s in ["", "{}", "01234567x89ab-CDEF-0123-456789abcdef", "ش", "{01234567-89ab}"] {
            assert!(identity(s).is_none());
        }
        assert!(current("nonsense").is_err());
    }

    #[test]
    fn codes_for_phones() {
        let w = from_profile(&xml("WPA2PSK", "false", "a:b\\c&quot;")).unwrap();
        assert_eq!(w.name, "Caf&e; 5G");
        assert_eq!(w.code, "WIFI:T:WPA;S:Caf&e\\; 5G;P:a\\:b\\\\c\\\";;");
        assert_eq!(
            from_profile(&xml("open", "", "")).unwrap().code,
            "WIFI:T:nopass;S:Caf&e\\; 5G;;"
        );
        assert_eq!(
            with_password("Zana's; PC", "p:1").code,
            "WIFI:T:WPA;S:Zana's\\; PC;P:p\\:1;;"
        );
        // Still locked, or a company network.
        assert!(from_profile(&xml("WPA2PSK", "true", "01AB")).is_err());
        assert!(from_profile(&xml("WPA2", "false", "x")).is_err() && from_profile("").is_err());
    }
}
