//! Services Windows needs, and what happens without them. Short on purpose: a warning that always comes is not read.
use serde_json::{Map, Value, json};

const LIST: &[(&str, &[&str])] = &[
    ("No program can ask for admin rights any more. This includes this app, so Undo would not work here.", &["Appinfo"]),
    ("Windows may not start or let you sign in.", &[
        "RpcSs", "DcomLaunch", "RpcEptMapper", "LSM", "SamSs", "BrokerInfrastructure", "SystemEventsBroker", "CoreMessagingRegistrar", "Power", "PlugPlay",
        "UserManager", "ProfSvc", "gpsvc",
    ]),
    ("The firewall stops protecting this PC.", &["BFE", "mpssvc"]),
    ("The network may stop working.", &["nsi", "Dhcp", "Dnscache", "NlaSvc", "netprofm"]),
    ("Shared folders and network drives stop working.", &["LanmanWorkstation"]),
    ("Updates and installations may fail.", &["CryptSvc", "TrustedInstaller"]),
    ("Many parts of Windows and other programs may fail.", &["EventLog", "Schedule", "Winmgmt", "StateRepository"]),
];
pub fn consequence(id: &str) -> Option<&'static str> {
    LIST.iter().find(|(_, ids)| ids.iter().any(|i| i.eq_ignore_ascii_case(id))).map(|(text, _)| *text)
}
/// For the page: the name in small letters, and its consequence.
pub fn to_json() -> Value {
    Value::Object(LIST.iter().flat_map(|(text, ids)| ids.iter().map(move |id| (id.to_lowercase(), json!(text)))).collect::<Map<_, _>>())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_match_without_case() {
        assert!(consequence("rpcss").unwrap().contains("sign in"));
        assert!(consequence("APPINFO").unwrap().contains("Undo"));
        assert_eq!(consequence("Spooler"), None);
        assert_eq!(to_json()["rpcss"], consequence("RpcSs").unwrap());
    }
}
