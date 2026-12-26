use crate::ProductConfig;

pub(super) struct Value {
    pub key: String,
    pub name: String,
    pub data: String,
}

pub(super) fn protocols(product: &ProductConfig) -> [&str; 3] {
    [&product.identity.uri_scheme, "vcc", "alcom"]
}

/// Register application-owned candidates. Windows chooses the user's default separately.
pub(super) fn values(product: &ProductConfig, executable: &str) -> Vec<Value> {
    let id = &product.identity.bundle_identifier;
    let display = &product.product.display_name;
    let capabilities = format!(r"Software\{id}\Capabilities");
    let mut values = Vec::new();
    let mut add = |key: String, name: &str, data: String| {
        values.push(Value {
            key,
            name: name.to_owned(),
            data,
        });
    };
    add(
        r"Software\RegisteredApplications".into(),
        id,
        capabilities.clone(),
    );
    add(capabilities.clone(), "ApplicationName", display.clone());
    add(
        capabilities.clone(),
        "ApplicationDescription",
        display.clone(),
    );
    for (kind, names) in [
        ("URLAssociations", &protocols(product)[..]),
        (
            "FileAssociations",
            &product.formats.desktop_extensions()[..],
        ),
    ] {
        let protocol = kind == "URLAssociations";
        for name in names {
            let prog_id = format!("{id}.{name}");
            let class = format!(r"Software\Classes\{prog_id}");
            let description = if protocol {
                format!("URL:{id} protocol")
            } else {
                id.clone()
            };
            add(class.clone(), "", description);
            add(
                format!(r"{class}\shell\open\command"),
                "",
                format!("\"{executable}\" \"%1\""),
            );
            if protocol {
                add(class, "URL Protocol", String::new());
                add(format!(r"{capabilities}\{kind}"), name, prog_id);
            } else {
                let extension = format!(".{name}");
                add(
                    format!(r"Software\Classes\{extension}\OpenWithProgids"),
                    &prog_id,
                    String::new(),
                );
                add(format!(r"{capabilities}\{kind}"), &extension, prog_id);
            }
        }
    }
    values
}
