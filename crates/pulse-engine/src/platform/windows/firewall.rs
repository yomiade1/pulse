//! Windows Defender Firewall state through `INetFwPolicy2`, which a standard user may read.

use crate::firewall::{Facts, Rule};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, NET_FW_ACTION_ALLOW, NET_FW_ACTION_BLOCK, NET_FW_PROFILE_TYPE2,
    NET_FW_RULE_DIR_IN, NetFwPolicy2,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH, VariantClear};
use windows::core::Interface;

const PROFILES: [i32; 3] = [1, 2, 4];

/// `%SystemRoot%\x.exe` and similar, as rules often store them.
fn expand(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn rule_of(r: &INetFwRule) -> windows::core::Result<Rule> {
    // SAFETY: plain property reads on a live COM object.
    unsafe {
        let application = r
            .ApplicationName()
            .map(|b| b.to_string())
            .unwrap_or_default();
        let service = r.ServiceName().map(|b| b.to_string()).unwrap_or_default();
        Ok(Rule {
            name: r.Name()?.to_string(),
            enabled: r.Enabled()?.as_bool(),
            inbound: r.Direction()? == NET_FW_RULE_DIR_IN,
            allow: r.Action()? == NET_FW_ACTION_ALLOW,
            application: (!application.is_empty()).then(|| expand(&application)),
            protocol: r.Protocol()?,
            local_ports: r.LocalPorts().map(|b| b.to_string()).unwrap_or_default(),
            profiles: r.Profiles()?,
            scoped: !service.is_empty() && service != "*",
        })
    }
}

fn read() -> windows::core::Result<Facts> {
    // SAFETY: COM objects are released on drop; VARIANTs are cleared after use.
    unsafe {
        let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
        let mut facts = Facts {
            current_profiles: policy.CurrentProfileTypes()?,
            ..Facts::default()
        };
        for p in PROFILES {
            let t = NET_FW_PROFILE_TYPE2(p);
            if policy.get_FirewallEnabled(t)?.as_bool() {
                facts.enabled_profiles |= p;
            }
            if policy.get_DefaultInboundAction(t)? == NET_FW_ACTION_BLOCK {
                facts.default_block_profiles |= p;
            }
        }
        let rules = policy.Rules()?;
        let items: IEnumVARIANT = rules._NewEnum()?.cast()?;
        loop {
            let mut v = [VARIANT::default()];
            let mut fetched = 0u32;
            if items.Next(&mut v, &mut fetched).is_err() || fetched == 0 {
                break;
            }
            let inner = &v[0].Anonymous.Anonymous;
            if inner.vt == VT_DISPATCH
                && let Some(d) = inner.Anonymous.pdispVal.as_ref()
                && let Ok(rule) = d.cast::<INetFwRule>()
                && let Ok(r) = rule_of(&rule)
                && r.inbound
            {
                facts.rules.push(r);
            }
            let _ = VariantClear(&mut v[0]);
            if facts.rules.len() > 20_000 {
                break;
            }
        }
        Ok(facts)
    }
}

/// The firewall facts, or why they could not be read.
pub fn read_firewall() -> Result<Facts, String> {
    // SAFETY: COM is initialised and uninitialised on this thread around the read.
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = read().map_err(|e| e.message());
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn expands_environment_variables() {
        // SAFETY: test-only environment change before any thread reads it.
        unsafe { std::env::set_var("PULSE_FW_TEST", r"C:\Win") };
        assert_eq!(super::expand(r"%PULSE_FW_TEST%\a.exe"), r"C:\Win\a.exe");
        assert_eq!(super::expand(r"%NOPE_X%\a"), r"%NOPE_X%\a");
        assert_eq!(super::expand("50%"), "50%");
    }
}
