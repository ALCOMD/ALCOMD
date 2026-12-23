#![allow(unsafe_code)]

use std::{
    io,
    mem::size_of,
    path::Path,
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_ASSOCIATION, ERROR_NO_MORE_ITEMS,
        ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE, S_OK,
    },
    System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE,
        REG_CREATE_KEY_DISPOSITION, REG_NONE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_NONE, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
        RegDeleteKeyValueW, RegDeleteKeyW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW,
        RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW,
    },
    UI::Shell::{
        ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, AssocQueryStringW,
        SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify,
    },
};

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn missing(status: u32) -> bool {
    matches!(status, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
}

fn registry_status(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn write_user_value(key: &str, name: &str, value: Option<&str>) -> io::Result<()> {
    let key = wide(key);
    let name = wide(name);
    let mut handle = null_mut();
    let mut disposition = 0 as REG_CREATE_KEY_DISPOSITION;
    // SAFETY: Strings are terminated and the outputs are writable.
    registry_status(unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut handle,
            &mut disposition,
        )
    })?;
    let handle = ReadOnlyRegistryKey(handle);
    let data = value.map(wide);
    let (kind, bytes, size) = match data.as_deref() {
        Some(data) => (REG_SZ, data.as_ptr().cast(), size_of_val(data) as u32),
        None => (REG_NONE, null(), 0),
    };
    // SAFETY: The key and buffers remain live for the call.
    registry_status(unsafe { RegSetValueExW(handle.0, name.as_ptr(), 0, kind, bytes, size) })
}

fn owned_association(name: &str, identifier: &str) -> io::Result<(String, String)> {
    if name.is_empty()
        || !name.bytes().all(|byte| byte.is_ascii_alphanumeric())
        || identifier.is_empty()
        || !identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let prog_id = format!("{identifier}.{name}");
    Ok((format!(r"Software\Classes\{prog_id}"), prog_id))
}

fn association_value(name: &str, protocol: bool, identifier: &str) -> (String, String) {
    let group = if protocol {
        "URLAssociations"
    } else {
        "FileAssociations"
    };
    let value = if protocol {
        name.to_owned()
    } else {
        format!(".{name}")
    };
    (
        format!(r"Software\{identifier}\Capabilities\{group}"),
        value,
    )
}

/// Query the application-owned, current-user association independently of the system default.
pub fn user_desktop_association_registered(
    name: &str,
    protocol: bool,
    identifier: &str,
    exe: &Path,
) -> io::Result<bool> {
    let (key, prog_id) = owned_association(name, identifier)?;
    let (capabilities, value_name) = association_value(name, protocol, identifier);
    let app = format!(r"Software\{identifier}\Capabilities");
    if !matches_named_value(r"Software\RegisteredApplications", identifier, &app)?
        || !matches_named_value(&capabilities, &value_name, &prog_id)?
        || !class_matches(&key, protocol, identifier, exe)?
    {
        return Ok(false);
    }
    let Some(metadata) = open_read_only(HKEY_CURRENT_USER, &app, 0)? else {
        return Ok(false);
    };
    for field in ["ApplicationName", "ApplicationDescription"] {
        if metadata.value(field)?.is_none_or(|s| s.trim().is_empty()) {
            return Ok(false);
        }
    }
    if protocol {
        Ok(
            empty_marker(HKEY_CURRENT_USER, &key, "URL Protocol", false)?
                && empty_marker(HKEY_CLASSES_ROOT, name, "URL Protocol", false)?
                && shared_protocol_state(name, exe)? == ProtocolState::Ready,
        )
    } else {
        empty_marker(
            HKEY_CURRENT_USER,
            &format!(r"Software\Classes\.{name}\OpenWithProgids"),
            &prog_id,
            true,
        )
    }
}

// Windows accepts both empty REG_SZ and zero-byte REG_NONE for OpenWithProgids.
fn empty_marker(root: HKEY, key: &str, name: &str, allow_none: bool) -> io::Result<bool> {
    let flags = RRF_RT_REG_SZ | if allow_none { RRF_RT_REG_NONE } else { 0 };
    let mut kind = 0;
    let mut data = 0u16;
    let mut bytes = size_of_val(&data) as u32;
    // SAFETY: Registry strings are terminated and the output is bounded to one UTF-16 unit.
    let status = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            flags,
            &mut kind,
            std::ptr::from_mut(&mut data).cast(),
            &mut bytes,
        )
    };
    match status {
        ERROR_SUCCESS => {
            Ok((kind == REG_SZ && data == 0) || (allow_none && kind == REG_NONE && bytes == 0))
        }
        ERROR_MORE_DATA | ERROR_UNSUPPORTED_TYPE => Ok(false),
        status if missing(status) => Ok(false),
        status => Err(io::Error::from_raw_os_error(status as i32)),
    }
}

#[derive(Debug, PartialEq)]
enum ProtocolState {
    Missing,
    Stale,
    Ready,
}

// Only recognize the exact invocation of our GUI inside this installation.
// Never probe a path supplied by a registry command.
fn stale_gui_command(command: &str, exe: &Path) -> bool {
    let Some(path) = command
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix("\" \"%1\""))
    else {
        return false;
    };
    let Some(parent) = exe.parent().and_then(Path::to_str) else {
        return false;
    };
    let Some(prefix) = path.get(..parent.len()) else {
        return false;
    };
    if !prefix.eq_ignore_ascii_case(parent) || path.contains('"') {
        return false;
    }
    let Some(relative) = path[parent.len()..].strip_prefix('\\') else {
        return false;
    };
    let relative = Path::new(relative);
    let Some(file) = exe.file_name() else {
        return false;
    };
    relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
        && relative
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(file))
        && !path.eq_ignore_ascii_case(exe.to_str().unwrap_or_default())
}

fn shared_protocol_state(name: &str, exe: &Path) -> io::Result<ProtocolState> {
    let command = format!(r"{name}\shell\open\command");
    let Some(key) = open_read_only(HKEY_CLASSES_ROOT, &command, 0)? else {
        return Ok(ProtocolState::Missing);
    };
    // An opaque command or delegate belongs to another application.
    if key.has_value("DelegateExecute")? {
        return Ok(ProtocolState::Ready);
    }
    match key.value("")? {
        Some(value) if value.is_empty() => Ok(ProtocolState::Missing),
        Some(value) if stale_gui_command(&value, exe) => Ok(ProtocolState::Stale),
        Some(_) => Ok(ProtocolState::Ready),
        None if key.has_value("")? => Ok(ProtocolState::Ready),
        None => Ok(ProtocolState::Missing),
    }
}

fn register_protocol(name: &str, identifier: &str, exe: &Path) -> io::Result<()> {
    let key = format!(r"Software\Classes\{name}");
    let state = shared_protocol_state(name, exe)?;
    if state != ProtocolState::Ready {
        let path = exe.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        write_user_value(&key, "", Some(&format!("URL:{identifier} protocol")))?;
        write_user_value(
            &format!(r"{key}\shell\open\command"),
            "",
            Some(&format!("\"{path}\" \"%1\"")),
        )?;
    }
    if state != ProtocolState::Ready
        || !empty_marker(HKEY_CLASSES_ROOT, name, "URL Protocol", false)?
    {
        write_user_value(&key, "URL Protocol", Some(""))?;
    }
    Ok(())
}

fn class_matches(key: &str, protocol: bool, identifier: &str, exe: &Path) -> io::Result<bool> {
    let exe = exe.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let description = if protocol {
        format!("URL:{identifier} protocol")
    } else {
        identifier.to_owned()
    };
    Ok(matches_default(key, &description)?
        && matches_default(
            &format!(r"{key}\shell\open\command"),
            &format!("\"{exe}\" \"%1\""),
        )?)
}

/// Add or remove an owned candidate without changing UserChoice or another owner's classes.
pub fn set_user_desktop_association(
    name: &str,
    protocol: bool,
    identifier: &str,
    display_name: &str,
    exe: &Path,
    enabled: bool,
) -> io::Result<()> {
    let (key, prog_id) = owned_association(name, identifier)?;
    let capabilities = format!(r"Software\{identifier}\Capabilities");
    let (association, value_name) = association_value(name, protocol, identifier);
    let open_with = format!(r"Software\Classes\.{name}\OpenWithProgids");
    if enabled {
        let exe = exe.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        if exe.contains('"') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let description = if protocol {
            format!("URL:{identifier} protocol")
        } else {
            identifier.to_owned()
        };
        write_user_value(&key, "", Some(&description))?;
        if protocol {
            write_user_value(&key, "URL Protocol", Some(""))?;
        }
        write_user_value(
            &format!(r"{key}\shell\open\command"),
            "",
            Some(&format!("\"{exe}\" \"%1\"")),
        )?;
        if protocol {
            register_protocol(name, identifier, Path::new(exe))?;
        } else {
            write_user_value(&open_with, &prog_id, None)?;
        }
        write_user_value(&capabilities, "ApplicationName", Some(display_name))?;
        write_user_value(&capabilities, "ApplicationDescription", Some(display_name))?;
        write_user_value(&association, &value_name, Some(&prog_id))?;
        write_user_value(
            r"Software\RegisteredApplications",
            identifier,
            Some(&capabilities),
        )?;
    } else {
        if protocol {
            unregister_owned_url_handler(name, identifier, exe)?;
        }
        if !class_matches(&key, protocol, identifier, exe)? {
            return Ok(());
        }
        if matches_named_value(&association, &value_name, &prog_id)? {
            delete_value(&association, &value_name)?;
        }
        if !protocol && empty_marker(HKEY_CURRENT_USER, &open_with, &prog_id, true)? {
            delete_value(&open_with, &prog_id)?;
        }
        // SAFETY: This verified current-user class is identified by a NUL-terminated string.
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
        if !missing(status) {
            registry_status(status)?;
        }
    }
    // SAFETY: This notification uses no item payload.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) };
    Ok(())
}

/// Reads the current shell handler, including the logged-in user's default selection.
pub fn default_association_executable(
    name: &str,
    protocol: bool,
) -> io::Result<Option<std::path::PathBuf>> {
    use std::os::windows::ffi::OsStringExt;

    let mut output = vec![0_u16; 32_768];
    let mut length = output.len() as u32;
    let name = wide(name);
    let flags = ASSOCF_INIT_IGNOREUNKNOWN | if protocol { ASSOCF_IS_PROTOCOL } else { 0 };
    // SAFETY: The association name is terminated and the output buffer is writable for length units.
    let result = unsafe {
        AssocQueryStringW(
            flags,
            ASSOCSTR_EXECUTABLE,
            name.as_ptr(),
            null(),
            output.as_mut_ptr(),
            &mut length,
        )
    };
    if result == S_OK && length > 1 && (length as usize) <= output.len() {
        return Ok(Some(
            std::ffi::OsString::from_wide(&output[..length as usize - 1]).into(),
        ));
    }
    // AssocQueryString reports Win32 errors as HRESULT_FROM_WIN32.
    if result == (0x8007_0000 | ERROR_NO_ASSOCIATION) as i32 {
        return Ok(None);
    }
    Err(io::Error::other(format!(
        "shell association query failed ({result:#x})"
    )))
}

fn matches_default(key: &str, value: &str) -> io::Result<bool> {
    matches_named_value(key, "", value)
}

fn matches_named_value(key: &str, name: &str, value: &str) -> io::Result<bool> {
    let key = wide(key);
    let name = wide(name);
    let expected = wide(value);
    let mut buffer = vec![0_u16; expected.len()];
    let mut bytes =
        u32::try_from(buffer.len() * size_of::<u16>()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: The key is NUL-terminated and the buffer is writable for the stated byte count.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match status {
        ERROR_SUCCESS => {
            Ok(buffer == expected && bytes as usize == expected.len() * size_of::<u16>())
        }
        ERROR_MORE_DATA => Ok(false),
        status if missing(status) => Ok(false),
        status => Err(io::Error::from_raw_os_error(status as i32)),
    }
}

/// Removes the per-user registration written by this app for the current executable.
pub fn unregister_owned_url_handler(scheme: &str, identifier: &str, exe: &Path) -> io::Result<()> {
    if scheme.is_empty() || !scheme.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let exe = exe.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let key = format!(r"Software\Classes\{scheme}");
    if !matches_default(&key, &format!("URL:{identifier} protocol"))?
        || !matches_default(
            &format!(r"{key}\shell\open\command"),
            &format!("\"{exe}\" \"%1\""),
        )?
    {
        return Ok(());
    }
    let command = format!(r"{key}\shell\open\command");
    if let Some(entry) = open_read_only(HKEY_CURRENT_USER, &command, 0)?
        && entry.has_value("DelegateExecute")?
    {
        return Ok(());
    }
    // A protocol is a shared namespace. Leave additional verbs and values intact.
    delete_value(&command, "")?;
    if empty_marker(HKEY_CURRENT_USER, &key, "URL Protocol", false)? {
        delete_value(&key, "URL Protocol")?;
    }
    delete_value(&key, "")?;
    for path in [
        command,
        format!(r"{key}\shell\open"),
        format!(r"{key}\shell"),
        key,
    ] {
        delete_empty_key(&path)?;
    }
    Ok(())
}

fn delete_value(key: &str, name: &str) -> io::Result<()> {
    // SAFETY: Both key and value name are live NUL-terminated strings.
    let status =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
    if missing(status) {
        Ok(())
    } else {
        registry_status(status)
    }
}

fn delete_empty_key(path: &str) -> io::Result<()> {
    let Some(key) = open_read_only(HKEY_CURRENT_USER, path, 0)? else {
        return Ok(());
    };
    let (mut children, mut values) = (0, 0);
    // SAFETY: Only the two counters are requested, both have writable storage.
    registry_status(unsafe {
        RegQueryInfoKeyW(
            key.0,
            null_mut(),
            null_mut(),
            null(),
            &mut children,
            null_mut(),
            null_mut(),
            &mut values,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    })?;
    if children == 0 && values == 0 {
        // SAFETY: The path names the checked key; this API never deletes subtrees.
        let status = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(path).as_ptr()) };
        if !missing(status) {
            registry_status(status)?;
        }
    }
    Ok(())
}

pub(crate) struct ReadOnlyRegistryKey(HKEY);

impl Drop for ReadOnlyRegistryKey {
    fn drop(&mut self) {
        // SAFETY: The handle was returned by RegOpenKeyExW and is owned by this wrapper.
        unsafe { RegCloseKey(self.0) };
    }
}

pub(crate) fn open_read_only(
    parent: HKEY,
    name: &str,
    view: u32,
) -> io::Result<Option<ReadOnlyRegistryKey>> {
    let mut key = null_mut();
    // SAFETY: The path is terminated and the output handle is writable.
    let status =
        unsafe { RegOpenKeyExW(parent, wide(name).as_ptr(), 0, KEY_READ | view, &mut key) };
    match status {
        ERROR_SUCCESS => Ok(Some(ReadOnlyRegistryKey(key))),
        status if missing(status) => Ok(None),
        status => Err(io::Error::from_raw_os_error(status as i32)),
    }
}

impl ReadOnlyRegistryKey {
    fn has_value(&self, name: &str) -> io::Result<bool> {
        // SAFETY: The handle is live, the name terminated, and no data is requested.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                wide(name).as_ptr(),
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if missing(status) {
            return Ok(false);
        }
        registry_status(status)?;
        Ok(true)
    }

    pub(crate) fn child(&self, name: &str, view: u32) -> io::Result<Option<Self>> {
        open_read_only(self.0, name, view)
    }

    pub(crate) fn value(&self, name: &str) -> io::Result<Option<String>> {
        let mut data = [0_u16; 4097];
        let mut size = size_of_val(&data) as u32;
        // SAFETY: The key is live. The name and returned value buffer outlive the call.
        let status = unsafe {
            RegGetValueW(
                self.0,
                null(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match status {
            ERROR_SUCCESS => {
                let end = data
                    .iter()
                    .position(|unit| *unit == 0)
                    .unwrap_or(data.len());
                Ok(String::from_utf16(&data[..end]).ok())
            }
            status if missing(status) || status == ERROR_MORE_DATA => Ok(None),
            // An unrelated registry value of another type is not a discovery failure.
            ERROR_UNSUPPORTED_TYPE => Ok(None),
            status => Err(io::Error::from_raw_os_error(status as i32)),
        }
    }

    pub(crate) fn child_name(&self, index: u32) -> io::Result<Option<String>> {
        let mut data = [0_u16; 256];
        let mut size = data.len() as u32;
        // SAFETY: The key is live and the buffer capacity is supplied in UTF-16 units.
        let status = unsafe {
            RegEnumKeyExW(
                self.0,
                index,
                data.as_mut_ptr(),
                &mut size,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        match status {
            ERROR_SUCCESS => Ok(Some(String::from_utf16_lossy(&data[..size as usize]))),
            ERROR_NO_MORE_ITEMS => Ok(None),
            status => Err(io::Error::from_raw_os_error(status as i32)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Output},
        time::{SystemTime, UNIX_EPOCH},
    };

    fn reg(args: &[&str]) -> Output {
        Command::new("reg.exe")
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .args(args)
            .output()
            .expect("Windows registry tool")
    }

    #[test]
    fn stale_command_requires_our_exact_invocation_in_the_install_tree() {
        let exe = Path::new(r"C:\Apps\Product\gui.exe");
        assert!(stale_gui_command(
            r#""c:\apps\product\sub\gui.exe" "%1""#,
            exe
        ));
        for command in [
            r#""C:\Apps\Product\gui.exe" "%1""#,
            r#""C:\Apps\Product2\gui.exe" "%1""#,
            r#""C:\Apps\Product\..\other\gui.exe" "%1""#,
            r#""C:\Apps\Product\sub\other.exe" "%1""#,
            r#""C:\Apps\Product\sub\gui.exe" link "%1""#,
            r#""\\server\share\gui.exe" "%1""#,
        ] {
            assert!(!stale_gui_command(command, exe), "{command}");
        }
    }

    #[test]
    #[ignore = "uses an isolated child process and disposable HKCU test subtree"]
    fn desktop_associations_isolated_registry() -> io::Result<()> {
        use windows_sys::Win32::System::Registry::{KEY_ALL_ACCESS, RegOverridePredefKey};
        // Override predefined handles only in a child running this single test.
        const CHILD: &str = "ALCOMD_TEST_REGISTRY_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let result = Command::new(std::env::current_exe()?)
                .args([
                    "--ignored",
                    "--exact",
                    "windows_url_handler::tests::desktop_associations_isolated_registry",
                ])
                .env(CHILD, "1")
                .status()?;
            assert!(result.success());
            return Ok(());
        }
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = format!(r"Software\AssociationFixture{id:x}");
        struct Fixture(String);
        impl Drop for Fixture {
            fn drop(&mut self) {
                // SAFETY: Restore both predefined handles before deleting our unique subtree.
                unsafe {
                    RegOverridePredefKey(HKEY_CLASSES_ROOT, null_mut());
                    if RegOverridePredefKey(HKEY_CURRENT_USER, null_mut()) == ERROR_SUCCESS {
                        RegDeleteTreeW(HKEY_CURRENT_USER, wide(&self.0).as_ptr());
                    }
                }
            }
        }
        fn create(path: &str) -> io::Result<ReadOnlyRegistryKey> {
            let mut key = null_mut();
            let mut disposition = 0;
            // SAFETY: Fresh fixture subkey with terminated name and valid output pointers.
            registry_status(unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide(path).as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_ALL_ACCESS,
                    null(),
                    &mut key,
                    &mut disposition,
                )
            })?;
            let key = ReadOnlyRegistryKey(key);
            assert_eq!(
                disposition,
                windows_sys::Win32::System::Registry::REG_CREATED_NEW_KEY
            );
            Ok(key)
        }
        let root = create(&path)?;
        let _fixture = Fixture(path.clone());
        let classes = create(&format!(r"{path}\Software\Classes"))?;
        // SAFETY: Both disposable keys live through the test. Abort before any
        // association write if either process-local override fails.
        unsafe {
            registry_status(RegOverridePredefKey(HKEY_CURRENT_USER, root.0))?;
            registry_status(RegOverridePredefKey(HKEY_CLASSES_ROOT, classes.0))?;
        }
        let exe = Path::new(r"C:\Example\gui.exe");
        let identifier = "org.example.associationtest";
        let set = |name, protocol, enabled| {
            set_user_desktop_association(name, protocol, identifier, "Example", exe, enabled)
        };
        let registered =
            |name, protocol| user_desktop_association_registered(name, protocol, identifier, exe);
        for (name, protocol) in [
            ("alcomd", true),
            ("vcc", true),
            ("alcom", true),
            ("alcomdrepositories", false),
            ("alcomdtemplate", false),
            ("alcomdextension", false),
            ("alcomrepositories", false),
            ("alcomtemplate", false),
        ] {
            assert!(!registered(name, protocol)?);
            set(name, protocol, true)?;
            assert!(registered(name, protocol)?, "{name}");
            let (class, prog_id) = owned_association(name, identifier)?;
            if protocol {
                let scheme = format!(r"Software\Classes\{name}");
                let command = format!(r"{scheme}\shell\open\command");
                delete_value(&scheme, "URL Protocol")?;
                assert!(!registered(name, true)?);
                set(name, true, true)?;
                assert!(registered(name, true)?);
                delete_value(&class, "URL Protocol")?;
                assert!(!registered(name, true)?);
                set(name, true, true)?;
                write_user_value(&command, "", Some(r#""C:\Example\sub\gui.exe" "%1""#))?;
                assert!(!registered(name, true)?);
                set(name, true, true)?;
                assert!(matches_default(&command, r#""C:\Example\gui.exe" "%1""#)?);
                if name == "vcc" {
                    let other = r#""D:\Other.exe" link "%1""#;
                    write_user_value(&command, "", Some(other))?;
                    set(name, true, true)?;
                    assert!(registered(name, true)?);
                    set(name, true, false)?;
                    assert!(matches_default(&command, other)?);
                } else {
                    set(name, true, false)?;
                    assert!(open_read_only(HKEY_CURRENT_USER, &scheme, 0)?.is_none());
                }
            } else {
                let open_with = format!(r"Software\Classes\.{name}\OpenWithProgids");
                delete_value(&open_with, &prog_id)?;
                assert!(!registered(name, false)?);
                write_user_value(&open_with, &prog_id, Some(""))?;
                assert!(registered(name, false)?);
                write_user_value(&open_with, "Other.App", Some(""))?;
                delete_value(r"Software\RegisteredApplications", identifier)?;
                assert!(!registered(name, false)?);
                set(name, false, true)?;
                assert!(registered(name, false)?);
                set(name, false, false)?;
                assert!(matches_named_value(&open_with, "Other.App", "")?);
            }
            assert!(!registered(name, protocol)?);
        }
        Ok(())
    }

    #[test]
    fn unregistered_protocol_and_extension_have_no_default_executable() {
        let name = "alcomd-association-reader-unregistered-fixture";
        assert_eq!(
            default_association_executable(name, true).expect("query unregistered protocol"),
            None
        );
        assert_eq!(
            default_association_executable(&format!(".{name}"), false)
                .expect("query unregistered file extension"),
            None
        );
    }

    #[test]
    #[ignore = "writes an isolated randomized HKCU scheme and removes it on exit"]
    fn vcc_opt_out_removes_only_its_own_user_handler() {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let scheme = format!("alcomdvccfixture{id:x}");
        let key = format!(r"HKCU\Software\Classes\{scheme}");
        let command = format!(r"{key}\shell\open\command");
        assert!(!reg(&["query", &key]).status.success());
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = reg(&["delete", &self.0, "/f"]);
            }
        }
        let _cleanup = Cleanup(key.clone());
        let identifier = "com.vrclearn.alcomd.fixture";
        let exe = std::env::current_exe().expect("fixture executable");
        let path = exe.to_str().expect("fixture path");
        let add = |name: &str, data: &str| {
            assert!(
                reg(&["add", name, "/ve", "/d", data, "/f"])
                    .status
                    .success()
            );
        };
        add(&key, &format!("URL:{identifier} protocol"));
        let set_command = |exe: &str| add(&command, &format!("\"{exe}\" \"%1\""));
        set_command(r"C:\Other Handler.exe");
        unregister_owned_url_handler(&scheme, identifier, &exe).expect("leave other executable");
        assert!(reg(&["query", &command, "/ve"]).status.success());
        set_command(path);
        unregister_owned_url_handler(&scheme, "other.owner", &exe).expect("leave other identifier");
        assert!(reg(&["query", &key]).status.success());
        unregister_owned_url_handler(&scheme, identifier, &exe).expect("remove own handler");
        assert!(!reg(&["query", &key]).status.success());
        unregister_owned_url_handler(&scheme, identifier, &exe).expect("already absent");
    }
}
