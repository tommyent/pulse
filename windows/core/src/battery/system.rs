//! The battery as Windows reports it: the charge from GetSystemPowerStatus, the rest from each battery's driver.

use super::{Details, Pack, PowerStatus, Reading, from_power_status};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_POWER_SAVING_STATUS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

fn status() -> Option<(Reading, bool, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: `s` is a valid SYSTEM_POWER_STATUS that outlives the call.
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return None;
    }
    from_power_status(PowerStatus {
        line: s.ACLineStatus,
        flag: s.BatteryFlag,
        percent: s.BatteryLifePercent,
        saver: s.SystemStatusFlag,
        seconds: s.BatteryLifeTime,
    })
}

/// `None` on a PC without a battery.
pub fn read() -> Option<Reading> {
    status().map(|(reading, ..)| reading)
}

/// For the card. Asks every battery's driver, so not for the interface's thread.
pub fn details() -> Details {
    let (charging, saver) = status().map_or((false, false), |(_, charging, saver)| (charging, saver));
    Details::of(charging, saver, &packs())
}

/// Calls `changed` on a thread of Windows' own when the charge, the power source or Battery saver changes, for as long
/// as Pulse runs. `false` when Windows took none of the three.
pub fn watch(changed: impl Fn() + Send + Sync + 'static) -> bool {
    type Changed = Box<dyn Fn() + Send + Sync>;
    unsafe extern "system" fn call(context: *const c_void, _: u32, _: *const c_void) -> u32 {
        // SAFETY: the context is the callback leaked below, never freed.
        unsafe { (*context.cast::<Changed>())() };
        0
    }
    let changed: Changed = Box::new(changed);
    let context = Box::into_raw(Box::new(changed)).cast();
    // Leaked with the callback: the documentation doesn't say whether Windows copies it.
    let to = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(call), Context: context }));
    let to: HANDLE = std::ptr::from_mut(to).cast();
    let mut any = false;
    for setting in [GUID_BATTERY_PERCENTAGE_REMAINING, GUID_ACDC_POWER_SOURCE, GUID_POWER_SAVING_STATUS] {
        let mut registration = null_mut();
        // SAFETY: the subscription and its context live for ever; the other pointers outlive the call.
        any |=
            unsafe { PowerSettingRegisterNotification(&setting, DEVICE_NOTIFY_CALLBACK, to, &mut registration) } == 0;
    }
    any
}

/// The PC's own batteries, without a UPS.
fn packs() -> Vec<Pack> {
    let mut packs = Vec::new();
    // SAFETY: documented arguments; the list is destroyed below.
    let list = unsafe {
        SetupDiGetClassDevsW(&GUID_DEVCLASS_BATTERY, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
    };
    if list == INVALID_HANDLE_VALUE as HDEVINFO {
        return packs;
    }
    for index in 0..16 {
        // SAFETY: a plain C struct, for which zeros are valid.
        let mut found: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
        found.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        // SAFETY: `list` is open and `found` has its size set.
        if unsafe { SetupDiEnumDeviceInterfaces(list, null(), &GUID_DEVCLASS_BATTERY, index, &mut found) } == 0 {
            break;
        }
        packs.extend(device_path(list, &found).and_then(|path| pack(&path)));
    }
    // SAFETY: opened above, not used after this.
    unsafe { SetupDiDestroyDeviceInfoList(list) };
    packs
}

/// The battery's device path, ending in a zero.
fn device_path(list: HDEVINFO, found: &SP_DEVICE_INTERFACE_DATA) -> Option<Vec<u16>> {
    let mut bytes = 0u32;
    // SAFETY: asks only for the size.
    unsafe { SetupDiGetDeviceInterfaceDetailW(list, found, null_mut(), 0, &mut bytes, null_mut()) };
    let header = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
    if (bytes as usize) < header {
        return None;
    }
    let mut buffer = vec![0u32; (bytes as usize).div_ceil(4)]; // aligned for the struct at its start
    buffer[0] = header as u32;
    // SAFETY: the buffer holds `bytes` bytes and starts with the size the call asks for.
    let ok = unsafe {
        SetupDiGetDeviceInterfaceDetailW(list, found, buffer.as_mut_ptr().cast(), bytes, null_mut(), null_mut())
    };
    // The path follows the four bytes of the size.
    let mut path: Vec<u16> = buffer[1..].iter().flat_map(|w| [*w as u16, (*w >> 16) as u16]).collect();
    path.push(0);
    (ok != 0).then_some(path)
}

struct Device(HANDLE);

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: opened by `pack`, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

impl Device {
    /// # Safety
    /// `In` and `Out` must be the plain structs the control code is documented with.
    unsafe fn ask<In, Out: Default>(&self, code: u32, input: &In) -> Option<Out> {
        let mut out = Out::default();
        let mut written = 0u32;
        // SAFETY: both pointers go with their own sizes and outlive the call, which waits for its answer.
        let ok = unsafe {
            DeviceIoControl(
                self.0,
                code,
                std::ptr::from_ref(input).cast(),
                size_of::<In>() as u32,
                std::ptr::from_mut(&mut out).cast(),
                size_of::<Out>() as u32,
                &mut written,
                null_mut(),
            )
        };
        (ok != 0 && written as usize == size_of::<Out>()).then_some(out)
    }
}

fn pack(path: &[u16]) -> Option<Pack> {
    // SAFETY: `path` ends in a zero.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let device = Device(handle);
    // SAFETY: each code goes with the structs its documentation names. A zero wait answers at once.
    let (info, status) = unsafe {
        let tag = device.ask::<u32, u32>(IOCTL_BATTERY_QUERY_TAG, &0).filter(|t| *t != BATTERY_TAG_INVALID)?;
        // Information level 0 is BatteryInformation.
        let query = BATTERY_QUERY_INFORMATION { BatteryTag: tag, ..Default::default() };
        let wait = BATTERY_WAIT_STATUS { BatteryTag: tag, ..Default::default() };
        (
            device.ask::<_, BATTERY_INFORMATION>(IOCTL_BATTERY_QUERY_INFORMATION, &query)?,
            device.ask::<_, BATTERY_STATUS>(IOCTL_BATTERY_QUERY_STATUS, &wait),
        )
    };
    if info.Capabilities & BATTERY_SYSTEM_BATTERY == 0 || info.Capabilities & BATTERY_IS_SHORT_TERM != 0 {
        return None;
    }
    let capacity = |mwh: u32| Some(mwh).filter(|c| *c != 0 && *c != BATTERY_UNKNOWN_CAPACITY);
    Some(Pack {
        relative: info.Capabilities & BATTERY_CAPACITY_RELATIVE != 0,
        designed: capacity(info.DesignedCapacity),
        full: capacity(info.FullChargedCapacity),
        cycles: Some(info.CycleCount).filter(|c| *c != 0), // zero is "has no counter"
        rate: status.map(|s| s.Rate).filter(|r| *r != BATTERY_UNKNOWN_RATE as i32),
    })
}
