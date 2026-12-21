use std::io;

pub(crate) fn desktop_header(name: &str, image: &str) -> io::Result<String> {
    if name.chars().any(char::is_control)
        || !image.starts_with('/')
        || image.contains('=')
        || image.chars().any(char::is_control)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Desktop strings are unescaped before Exec arguments are parsed.
    let image = image
        .replace('\\', r"\\\\")
        .replace('"', r#"\\""#)
        .replace('$', r"\\$")
        .replace('`', r"\\`")
        .replace('%', "%%");
    let name = name.replace('\\', r"\\");
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{image}\""
    ))
}

fn desktop_entry(name: &str, image: &str, mime: &str) -> io::Result<String> {
    Ok(format!(
        "{} %u\nNoDisplay=true\nTerminal=false\nMimeType={mime};\n",
        desktop_header(name, image)?
    ))
}

#[cfg(target_os = "linux")]
pub(super) fn set_registration(
    applications: &std::path::Path,
    identifier: &str,
    name: &str,
    image: &std::path::Path,
    association: &str,
    mime: &str,
    action: super::Registration,
) -> io::Result<()> {
    use std::{fs, io::Write};
    let enabled = action != super::Registration::Remove;
    let replace = action == super::Registration::MakeDefault;
    if identifier.is_empty()
        || !identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if association.is_empty() || !association.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = applications.join(format!("{identifier}.{association}.desktop"));
    let image = image.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let contents = desktop_entry(name, image, mime)?;
    let existing = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() && fs::read_to_string(&path)? == contents => true,
        Ok(metadata) if enabled && replace && metadata.is_file() => false,
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if !enabled {
        return if existing {
            fs::remove_file(&path)?;
            update_cache(applications)
        } else {
            Ok(())
        };
    }
    if mime.starts_with("application/") {
        let mime_root = applications
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)?
            .join("mime");
        let packages = mime_root.join("packages");
        fs::create_dir_all(&packages)?;
        let definition = packages.join(format!("{identifier}.{association}.xml"));
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\"><mime-type type=\"{mime}\"><glob pattern=\"*.{association}\"/></mime-type></mime-info>\n"
        );
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&definition)
        {
            Ok(mut file) => file.write_all(xml.as_bytes())?,
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && fs::read_to_string(&definition)? == xml => {}
            Err(error) => return Err(error),
        }
        if !std::process::Command::new("update-mime-database")
            .arg(mime_root)
            .status()?
            .success()
        {
            return Err(io::Error::other("desktop MIME database update failed"));
        }
    }
    fs::create_dir_all(applications)?;
    if !existing {
        let temporary = applications.join(format!(".{identifier}.{}.tmp", uuid::Uuid::new_v4()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let written = file.write_all(contents.as_bytes());
        drop(file);
        let published = written.and_then(|()| {
            if replace {
                fs::rename(&temporary, &path)
            } else {
                alcomd_platform::publish_path_no_replace(&temporary, &path)
            }
        });
        let _ = fs::remove_file(&temporary);
        published?;
    }
    update_cache(applications)
}

#[cfg(target_os = "linux")]
fn update_cache(applications: &std::path::Path) -> io::Result<()> {
    let status = std::process::Command::new("update-desktop-database")
        .arg(applications)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("desktop MIME cache update failed"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_binds_only_the_vcc_mime_type_and_quotes_the_image() {
        let contents = desktop_entry(
            "ALCOMD",
            r#"/home/user/App Files/A% $`"\B.AppImage"#,
            "x-scheme-handler/vcc",
        )
        .expect("valid AppImage path");
        assert!(contents.contains(r#"Exec="/home/user/App Files/A%% \\$\\`\\"\\\\B.AppImage" %u"#));
        assert!(contents.contains("MimeType=x-scheme-handler/vcc;\n"));
        assert!(desktop_entry("ALCOMD", "relative.AppImage", "x-scheme-handler/vcc").is_err());
        assert!(desktop_entry("ALCOMD", "/tmp/a\nb.AppImage", "x-scheme-handler/vcc").is_err());
    }
}
