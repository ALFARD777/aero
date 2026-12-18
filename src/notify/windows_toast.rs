use super::Kind;
use std::{io, os::windows::ffi::OsStrExt, ptr, sync::Mutex};
use windows::{
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HRESULT, HSTRING},
};
use windows_sys::{
    Win32::{
        Foundation::ERROR_NOT_FOUND,
        Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYSTEM},
        System::Registry::{
            HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
            RegCreateKeyExW, RegSetValueExW,
        },
    },
    w,
};

const APP_ID: &str = "Aero.Desktop";
static REGISTERED: Mutex<bool> = Mutex::new(false);

fn register() -> Result<(), Box<dyn std::error::Error>> {
    let mut registered = REGISTERED.lock()?;
    if *registered {
        return Ok(());
    }

    let dirs = directories::ProjectDirs::from("", "", "Aero")
        .ok_or_else(|| io::Error::other("Aero's local data directory is unavailable"))?;
    let dir = dirs.data_local_dir();
    std::fs::create_dir_all(dir)?;
    let icon_path = dir.join("notification-icon.png");
    let icon = crate::icon::app_icon();
    image::save_buffer(
        &icon_path,
        &icon.rgba,
        icon.width,
        icon.height,
        image::ColorType::Rgba8,
    )?;

    let key_path: Vec<_> = format!(r"Software\Classes\AppUserModelId\{APP_ID}")
        .encode_utf16()
        .chain([0])
        .collect();
    let name: Vec<_> = "Aero".encode_utf16().chain([0]).collect();
    let icon: Vec<_> = icon_path.as_os_str().encode_wide().chain([0]).collect();
    let mut key = ptr::null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key_path.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }

    let result = [(w!("DisplayName"), name), (w!("IconUri"), icon)]
        .into_iter()
        .try_for_each(|(property, value)| {
            let status = unsafe {
                RegSetValueExW(
                    key,
                    property,
                    0,
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * size_of::<u16>()) as u32,
                )
            };
            if status == 0 {
                Ok(())
            } else {
                Err(io::Error::from_raw_os_error(status as i32))
            }
        });
    unsafe { RegCloseKey(key) };
    result?;
    *registered = true;
    Ok(())
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub(super) fn send(title: &str, body: &str, kind: Kind) -> Result<(), Box<dyn std::error::Error>> {
    register()?;
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
    let _apartment = Apartment;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
    let first_toast = match notifier.Setting() {
        Ok(NotificationSetting::Enabled) => false,
        Ok(_) => return Ok(()),
        // Windows only creates the user's settings entry after the first toast.
        Err(error) if error.code() == HRESULT::from_win32(ERROR_NOT_FOUND) => true,
        Err(error) => return Err(error.into()),
    };
    let xml = XmlDocument::new()?;
    let audio = if kind == Kind::AllDone {
        r#"<audio silent="true"/>"#
    } else {
        ""
    };
    xml.LoadXml(&HSTRING::from(format!(
        r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual>{audio}</toast>"#,
    )))?;
    let lines = xml.GetElementsByTagName(&HSTRING::from("text"))?;
    for (index, text) in [title, body].into_iter().enumerate() {
        let line = lines.Item(index as u32)?;
        line.AppendChild(&xml.CreateTextNode(&HSTRING::from(text))?)?;
    }
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    notifier.Show(&toast)?;

    if kind == Kind::AllDone
        && (!first_toast || notifier.Setting()? == NotificationSetting::Enabled)
    {
        // Unpackaged WinRT toasts can't resolve an ms-appx audio asset.
        const CHIME: &[u8] = include_bytes!("..\\..\\assets\\agents-done.wav");
        let played = unsafe {
            PlaySoundW(
                CHIME.as_ptr().cast(),
                ptr::null_mut(),
                SND_MEMORY | SND_NODEFAULT | SND_SYSTEM,
            )
        };
        if played == 0 {
            return Err(io::Error::other("could not play the Aero completion chime").into());
        }
    }
    Ok(())
}
