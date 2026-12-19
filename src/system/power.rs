use crate::events::PowerSnapshot;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

pub fn query_power_status() -> PowerSnapshot {
    let mut sps = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut sps).is_ok() };
    if !ok {
        return PowerSnapshot::default();
    }

    // BatteryFlag == 128 means no system battery; 255 means unknown.
    let has_battery = sps.BatteryFlag != 128 && sps.BatteryFlag != 255 && sps.BatteryLifePercent <= 100;
    let percent = if sps.BatteryLifePercent <= 100 {
        sps.BatteryLifePercent
    } else {
        100
    };
    let is_charging = sps.ACLineStatus == 1 || (sps.BatteryFlag & 8) != 0;

    PowerSnapshot {
        has_battery,
        percent,
        is_charging,
    }
}

pub fn local_clock_hhmm() -> String {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}
