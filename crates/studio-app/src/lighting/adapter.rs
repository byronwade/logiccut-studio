//! A real private-LAN Key Light and an independently acknowledged rehearsal
//! fixture. No discovery, DNS, automatic power changes or credential handling.
use super::{check, Guard, Reading, Result, Slot};
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::{json, Value};
use std::{
    io::Read,
    net::Ipv4Addr,
    sync::{Arc, Mutex},
    time::Duration,
};

const UNREACHABLE: &str = "Light offline. Check its power and local address, then reconnect.";
const UNEXPECTED: &str = "No matching Key Light reported a valid state. Control stopped.";
const CHANGE: &str = "A light changed outside Studio. Check it before arming again.";
const TIMEOUT: Duration = Duration::from_millis(850);
const ACCESSORY: &str = "accessory-info";
const LIGHTS: &str = "lights";

#[derive(Clone)]
pub(super) struct Device {
    pub(super) model: String,
    serial: String,
    link: Link,
}

#[derive(Clone)]
enum Link {
    Rehearsal(Arc<Mutex<TestLight>>),
    KeyLight { ip: Ipv4Addr, client: Client },
}

struct TestLight {
    current: Reading,
    fault: Option<Fault>,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Fault {
    Manual,
    Offline,
    Unconfirmed,
    Identity,
}

fn identity(v: &Value) -> Result<(String, String)> {
    let model = v["productName"].as_str().ok_or(UNEXPECTED)?;
    let serial = v["serialNumber"].as_str().ok_or(UNEXPECTED)?;
    if !matches!(
        model,
        "Elgato Key Light" | "Elgato Key Light Air" | "Key Light" | "Key Light Air"
    ) || !(4..=80).contains(&serial.len())
        || !serial
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(UNEXPECTED);
    }
    Ok((model.into(), serial.into()))
}

fn unpack(v: &Value) -> Result<Reading> {
    if v["numberOfLights"] != 1 || !v["lights"].as_array().is_some_and(|a| a.len() == 1) {
        return Err(UNEXPECTED);
    }
    let light = &v["lights"][0];
    if light["on"] == 0 {
        return Err("Switch the panel on manually, then check its address again.");
    }
    let level = light["brightness"].as_u64().ok_or(UNEXPECTED)?;
    let mired = light["temperature"].as_u64().ok_or(UNEXPECTED)?;
    if light["on"] != 1 || !(1..=100).contains(&level) || !(143..=344).contains(&mired) {
        return Err(UNEXPECTED);
    }
    Ok(Reading {
        level: level as u16,
        mired: mired as u16,
    })
}

fn pack(v: Reading) -> Value {
    json!({"numberOfLights":1,"lights":[{"brightness":v.level,"temperature":v.mired}]})
}

fn private_address(input: &str) -> Result<Ipv4Addr> {
    input
        .parse::<Ipv4Addr>()
        .ok()
        .filter(|ip| ip.is_private() && !matches!(ip.octets()[3], 0 | 255))
        .ok_or("Enter a private IPv4 address on your trusted network.")
}

fn request(
    client: &Client,
    ip: Ipv4Addr,
    path: &'static str,
    body: Option<Reading>,
    guard: &Guard,
) -> Result<Value> {
    let address = format!("http://{ip}:9123/elgato/{path}");
    let request = match body {
        None => client.get(address),
        Some(v) if path == LIGHTS => client.put(address).json(&pack(v)),
        Some(_) => return Err(UNEXPECTED),
    };
    check(guard)?;
    let response = request.send().map_err(|_| UNREACHABLE)?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > 8192) {
        return Err(UNEXPECTED);
    }
    let mut bytes = Vec::new();
    response
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREACHABLE)?;
    if bytes.len() > 8192 {
        return Err(UNEXPECTED);
    }
    check(guard)?;
    // Some panels return an empty 2xx for PUT. A fresh GET must agree.
    if body.is_some() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|_| UNEXPECTED)
}

pub(super) fn disabled() -> bool {
    cfg!(test)
        || std::env::args_os().any(|s| s.to_string_lossy().starts_with("--verify"))
        || ["LOGICCUT_ARTIFACT_DIR", "LOGICCUT_MOCK_OBS"]
            .iter()
            .any(|k| std::env::var_os(k).is_some())
}

impl Device {
    pub(super) fn demo(slot: Slot, current: Reading) -> Self {
        Self {
            model: "Test panel".into(),
            serial: format!("Demo-{slot:?}"),
            link: Link::Rehearsal(Arc::new(Mutex::new(TestLight {
                current,
                fault: None,
            }))),
        }
    }

    pub(super) fn probe(host: &str, guard: &Guard) -> Result<(Self, Reading)> {
        let ip = private_address(host)?;
        if disabled() {
            return Err("Real lights are unavailable in a test session.");
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_millis(420))
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| UNREACHABLE)?;
        let (model, serial) = identity(&request(&client, ip, ACCESSORY, None, guard)?)?;
        let current = unpack(&request(&client, ip, LIGHTS, None, guard)?)?;
        Ok((
            Self {
                model,
                serial,
                link: Link::KeyLight { ip, client },
            },
            current,
        ))
    }

    pub(super) fn same_device(&self, other: &Self) -> bool {
        self.serial == other.serial
            || matches!((&self.link, &other.link),
            (Link::KeyLight { ip:a,.. },Link::KeyLight {ip:b,..}) if a==b)
    }

    pub(super) fn simulated(&self) -> bool {
        matches!(self.link, Link::Rehearsal(_))
    }

    pub(super) fn simulate(&self, fault: Fault) -> Result<()> {
        let Link::Rehearsal(state) = &self.link else {
            return Err("Use test panels to rehearse a fault.");
        };
        let mut test = state.lock().map_err(|_| UNREACHABLE)?;
        if matches!(fault, Fault::Manual) {
            test.current.level = if test.current.level > 90 {
                70
            } else {
                test.current.level + 7
            };
        } else {
            test.fault = Some(fault);
        }
        Ok(())
    }

    pub(super) fn read(&self, guard: &Guard) -> Result<Reading> {
        check(guard)?;
        match &self.link {
            Link::Rehearsal(v) => {
                let test = v.lock().map_err(|_| UNREACHABLE)?;
                match test.fault {
                    Some(Fault::Identity) => Err(UNEXPECTED),
                    Some(Fault::Offline) => Err(UNREACHABLE),
                    _ => Ok(test.current),
                }
            }
            Link::KeyLight { ip, client } => {
                let (name, serial) = identity(&request(client, *ip, ACCESSORY, None, guard)?)?;
                if self.serial != serial || self.model != name {
                    return Err(UNEXPECTED);
                }
                unpack(&request(client, *ip, LIGHTS, None, guard)?)
            }
        }
    }

    pub(super) fn apply(&self, before: Reading, next: Reading, guard: &Guard) -> Result<()> {
        if self.read(guard)? != before {
            return Err(CHANGE);
        }
        if before == next {
            return Ok(());
        }
        check(guard)?;
        let actual = match &self.link {
            Link::Rehearsal(v) => {
                let mut test = v.lock().map_err(|_| UNREACHABLE)?;
                if test.current != before {
                    return Err(CHANGE);
                }
                if !matches!(test.fault, Some(Fault::Unconfirmed)) {
                    test.current = next;
                }
                test.current
            }
            Link::KeyLight { ip, client } => {
                request(client, *ip, LIGHTS, Some(next), guard)?;
                unpack(&request(client, *ip, LIGHTS, None, guard)?)?
            }
        };
        if actual != next {
            return Err("No matching readback. Verify the panel and reconnect.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_is_local_and_never_probed_in_tests() {
        for host in [
            "0.0.0.0",
            "127.0.0.1",
            "100.64.0.2",
            "8.8.8.8",
            "169.254.1.1",
            "192.168.1.255",
            "10.1.1.0",
            "172.32.1.1",
            "10.1.0.1:9123",
            "http://192.168.1.1",
            "keylight.local",
            "::1",
        ] {
            assert!(private_address(host).is_err());
        }
        for host in ["10.1.1.10", "172.23.45.67", "192.168.1.2"] {
            assert!(private_address(host).is_ok());
            assert!(Device::probe(host, &Guard::default()).is_err());
        }
    }
    #[test]
    fn validates_panel_identity_and_never_writes_power_or_effects() {
        let mut info = json!({"serialNumber":"123456","productName":"Elgato Key Light Air"});
        assert!(identity(&info).is_ok());
        info["productName"] = json!("Light Strip");
        assert!(identity(&info).is_err());
        let mut light =
            json!({"numberOfLights":1,"lights":[{"on":1,"brightness":37,"temperature":195}]});
        let v = unpack(&light).unwrap();
        assert_eq!(
            pack(v),
            json!({"numberOfLights":1,"lights":[{"brightness":37,"temperature":195}]})
        );
        light["lights"][0]["on"] = json!(0);
        assert!(unpack(&light).is_err());
        light["lights"][0]["on"] = json!(1);
        light["lights"][0]["temperature"] = json!(600);
        assert!(unpack(&light).is_err());
    }
}
