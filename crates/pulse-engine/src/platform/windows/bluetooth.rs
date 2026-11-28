//! Paired and connected classic Bluetooth devices.

use crate::model::BluetoothDevice;
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BluetoothFindDeviceClose,
    BluetoothFindFirstDevice, BluetoothFindNextDevice,
};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};

pub fn bluetooth_devices() -> Result<Vec<BluetoothDevice>, String> {
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: true.into(),
        fReturnRemembered: true.into(),
        fReturnUnknown: false.into(),
        fReturnConnected: true.into(),
        fIssueInquiry: false.into(),
        ..Default::default()
    };
    let mut device = BLUETOOTH_DEVICE_INFO {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: both structures carry their sizes; the find handle is closed below.
    let find = match unsafe { BluetoothFindFirstDevice(&search, &mut device) } {
        Ok(f) => f,
        Err(e)
            if e.code() == ERROR_NO_MORE_ITEMS.to_hresult()
                || e.code() == ERROR_SUCCESS.to_hresult() =>
        {
            return Ok(vec![]);
        }
        Err(e) => return Err(super::message(&e)),
    };
    let mut rows = Vec::new();
    loop {
        // SAFETY: the address union is read as its 64-bit form.
        let address = unsafe { device.Address.Anonymous.ullLong };
        rows.push(BluetoothDevice {
            address: format!("{address:012X}"),
            name: crate::text::name(&super::from_wide(&device.szName)),
            connected: device.fConnected.as_bool(),
            paired: device.fAuthenticated.as_bool(),
            battery: "Not exposed by classic Bluetooth API".into(),
        });
        device.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        // SAFETY: `find` is a live search handle.
        if rows.len() >= 1024 || unsafe { BluetoothFindNextDevice(find, &mut device) }.is_err() {
            break;
        }
    }
    // SAFETY: closes the handle opened above.
    let _ = unsafe { BluetoothFindDeviceClose(find) };
    Ok(rows)
}
