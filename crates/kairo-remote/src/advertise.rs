//! Advertises the server over mDNS so Companion lists it by name.
//! Discovery only finds the machine: identity is the pinned certificate.

use mdns_sd::{ServiceDaemon, ServiceInfo};

pub(crate) struct Advertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertiser {
    pub fn start(name: &str, port: u16) -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
        let host = format!("{}.local.", host_label(name));
        let props = [("name", name), ("api", "1")];
        let info = ServiceInfo::new(crate::SERVICE_TYPE, name, &host, "", port, &props[..])
            .map_err(|e| e.to_string())?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_owned();
        daemon.register(info).map_err(|e| e.to_string())?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// A DNS label from a machine name: letters, digits and `-`.
fn host_label(name: &str) -> String {
    let label: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(63)
        .collect();
    if label.is_empty() {
        "kairo".into()
    } else {
        format!("kairo-{label}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_labels_are_dns_safe() {
        assert_eq!(super::host_label("Booth Mac’s"), "kairo-Booth-Mac-s");
        assert_eq!(super::host_label("—"), "kairo");
    }
}
