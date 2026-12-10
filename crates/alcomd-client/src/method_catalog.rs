use std::time::Duration;

pub(crate) use alcomd_protocol::NativeMethodKind as MethodKind;
use alcomd_protocol::native_method;

pub(crate) fn public_kind(method: &str) -> Option<MethodKind> {
    native_method(method).map(|method| method.kind)
}

pub(crate) fn read_deadline(method: &str) -> Option<Duration> {
    use alcomd_protocol::{METHOD_EVENTS_SUBSCRIBE, METHOD_SYSTEM_HELLO};
    if matches!(method, METHOD_SYSTEM_HELLO | METHOD_EVENTS_SUBSCRIBE) {
        return Some(Duration::from_secs(5));
    }
    (kind(method) == Some(MethodKind::Read)).then(|| {
        let seconds = native_method(method)
            .and_then(|method| method.read_deadline_seconds)
            .unwrap_or(10);
        Duration::from_secs(seconds)
    })
}

pub(crate) fn kind(method: &str) -> Option<MethodKind> {
    use alcomd_protocol::*;
    match method {
        METHOD_SYSTEM_HELLO | METHOD_MCP_TOOLS_CATALOG | METHOD_MCP_PACKAGES_QUERY => {
            Some(MethodKind::Read)
        }
        METHOD_MCP_PACKAGES_PLAN | METHOD_MCP_TRANSPORT_REPORT => Some(MethodKind::Write),
        _ => public_kind(method),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcomd_protocol::{
        METHOD_REPOSITORIES_INSPECT, METHOD_REPOSITORIES_LIST_IMPORT_LIST_PACKAGES,
        METHOD_REPOSITORIES_LIST_IMPORT_PREVIEW,
    };

    #[test]
    fn repository_import_package_pages_use_the_catalog_download_budget() {
        assert!(matches!(
            public_kind(METHOD_REPOSITORIES_LIST_IMPORT_LIST_PACKAGES),
            Some(MethodKind::Read)
        ));
        assert_eq!(
            read_deadline(METHOD_REPOSITORIES_LIST_IMPORT_LIST_PACKAGES),
            Some(Duration::from_secs(45))
        );
        assert_eq!(
            read_deadline(METHOD_REPOSITORIES_INSPECT),
            Some(Duration::from_secs(30))
        );
        assert_eq!(read_deadline(METHOD_REPOSITORIES_LIST_IMPORT_PREVIEW), None);
    }
}
