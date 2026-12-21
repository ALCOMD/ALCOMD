//! Move candidate results into the public DTOs, leaving internal search data behind.
use alcomd_application as app;
use alcomd_protocol as rpc;

macro_rules! unit_enum {
    ($convert:ident, $name:ident, $($variant:ident),+ $(,)?) => {
        pub(crate) fn $convert(value: app::$name) -> rpc::$name {
            match value {
                $(app::$name::$variant => rpc::$name::$variant,)+
            }
        }
    };
}

fn map_candidate_snapshot(val: app::CandidateSnapshot) -> rpc::CandidateSnapshot {
    rpc::CandidateSnapshot {
        fingerprint: val.fingerprint,
        content_revision: val.content_revision,
        config_revision: val.config_revision,
    }
}

unit_enum!(
    map_presentation_state,
    PresentationState,
    Complete,
    Partial,
    Unobserved
);

fn map_package_localization(val: app::PackageLocalization) -> rpc::PackageLocalization {
    rpc::PackageLocalization {
        display_name: val.display_name,
        description: val.description,
    }
}

fn map_candidate_links(val: app::CandidateLinks) -> rpc::CandidateLinks {
    rpc::CandidateLinks {
        documentation: val.documentation,
        changelog: val.changelog,
    }
}

unit_enum!(
    map_candidate_filter_source,
    CandidateFilterSource,
    Local,
    Remote,
    UserPackage
);

fn map_candidate_source(val: app::PackageSourceSelector) -> rpc::CandidateSource {
    match val {
        app::PackageSourceSelector::Repository { repository_id } => {
            rpc::CandidateSource::Repository { repository_id }
        }
        app::PackageSourceSelector::UserPackage { user_package_id } => {
            rpc::CandidateSource::UserPackage {
                user_package_id: user_package_id.to_string(),
            }
        }
    }
}

fn map_candidate_provider(val: app::CandidateProvider) -> rpc::CandidateProvider {
    rpc::CandidateProvider {
        display_name: val.display_name,
        name: val.name,
        origin: crate::m3_rpc::resource_origin(val.origin),
        source_kind: map_candidate_filter_source(val.source_kind),
        display_order: val.display_order,
        source: map_candidate_source(val.source),
        source_revision: val.source_revision,
    }
}

unit_enum!(
    map_candidate_reason,
    CandidateReason,
    NoVisibleCandidate,
    SourceUnavailable,
    AllYanked,
    PrereleaseExcluded,
    StableUnavailable,
    UnityIncompatible,
    ProjectUnityUnknown,
    CatalogIncomplete,
    MetadataInvalid,
    ClassificationUnknown,
    InstalledEvidenceUnknown,
    LegacyMetadata,
    SourceAmbiguous
);

fn map_candidate_installed(val: app::CandidateInstalled) -> rpc::CandidateInstalled {
    match val {
        app::CandidateInstalled::Absent => rpc::CandidateInstalled::Absent,
        app::CandidateInstalled::Locked { version } => rpc::CandidateInstalled::Locked { version },
        app::CandidateInstalled::Unknown { reason } => rpc::CandidateInstalled::Unknown {
            reason: map_candidate_reason(reason),
        },
    }
}

unit_enum!(
    map_candidate_classification,
    CandidateClassification,
    Stable,
    Prerelease,
    Unknown
);

unit_enum!(
    map_candidate_relation,
    CandidateRelation,
    NotInstalled,
    Newer,
    SamePrecedence,
    Older,
    Unknown
);

unit_enum!(
    map_candidate_unity,
    CandidateUnity,
    NotRequired,
    Compatible,
    Incompatible,
    Unknown
);

unit_enum!(
    map_candidate_eligibility,
    CandidateEligibility,
    Eligible,
    Blocked,
    Unknown
);

fn map_candidate_evidence(val: app::CandidateEvidence) -> rpc::CandidateEvidence {
    rpc::CandidateEvidence {
        manual_unity_override_allowed: val.manual_unity_override_allowed,
        version: val.version,
        source: map_candidate_source(val.source),
        source_revision: val.source_revision,
        classification: map_candidate_classification(val.classification),
        relation: map_candidate_relation(val.relation),
        unity: map_candidate_unity(val.unity),
        eligibility: map_candidate_eligibility(val.eligibility),
        reasons: val.reasons.into_iter().map(map_candidate_reason).collect(),
    }
}

fn map_candidate_choice(val: app::CandidateChoice) -> rpc::CandidateChoice {
    match val {
        app::CandidateChoice::Candidate { candidate } => rpc::CandidateChoice::Candidate {
            candidate: map_candidate_evidence(candidate),
        },
        app::CandidateChoice::None { reasons } => rpc::CandidateChoice::None {
            reasons: reasons.into_iter().map(map_candidate_reason).collect(),
        },
        app::CandidateChoice::Unknown { reasons } => rpc::CandidateChoice::Unknown {
            reasons: reasons.into_iter().map(map_candidate_reason).collect(),
        },
        app::CandidateChoice::Ambiguous { reason } => rpc::CandidateChoice::Ambiguous {
            reason: map_candidate_reason(reason),
        },
    }
}

unit_enum!(
    map_candidate_no_update_reason,
    CandidateNoUpdateReason,
    SamePrecedence,
    InstalledNewer,
    NotInstalled
);

fn map_candidate_update(val: app::CandidateUpdate) -> rpc::CandidateUpdate {
    match val {
        app::CandidateUpdate::Target { candidate } => rpc::CandidateUpdate::Target {
            candidate: map_candidate_evidence(candidate),
        },
        app::CandidateUpdate::NoUpdate { reason } => rpc::CandidateUpdate::NoUpdate {
            reason: map_candidate_no_update_reason(reason),
        },
        app::CandidateUpdate::Unavailable { reasons } => rpc::CandidateUpdate::Unavailable {
            reasons: reasons.into_iter().map(map_candidate_reason).collect(),
        },
    }
}

fn map_candidate_summary(val: app::CandidateSummary) -> rpc::CandidateSummary {
    rpc::CandidateSummary {
        requested_range: val.requested_range,
        description: val.description,
        installed_yanked: val.installed_yanked,
        presentation_state: map_presentation_state(val.presentation_state),
        package_id: val.package_id,
        display_name: val.display_name,
        localizations: val
            .localizations
            .into_iter()
            .map(|(k, val)| (k, map_package_localization(val)))
            .collect(),
        links: val.links.map(map_candidate_links),
        providers: val
            .providers
            .into_iter()
            .map(map_candidate_provider)
            .collect(),
        direct: val.direct,
        installed: map_candidate_installed(val.installed),
        latest: map_candidate_choice(val.latest),
        latest_stable: map_candidate_choice(val.latest_stable),
        recommended: map_candidate_choice(val.recommended),
        project_latest: map_candidate_choice(val.project_latest),
        project_latest_stable: map_candidate_choice(val.project_latest_stable),
        update: map_candidate_update(val.update),
        stable_update: map_candidate_update(val.stable_update),
    }
}

fn map_candidate_page_items(val: app::CandidatePageItems) -> rpc::CandidatePageItems {
    match val {
        app::CandidatePageItems::Summary { items } => rpc::CandidatePageItems::Summary {
            items: items.into_iter().map(map_candidate_summary).collect(),
        },
        app::CandidatePageItems::Versions { package_id, items } => {
            rpc::CandidatePageItems::Versions {
                package_id,
                items: items.into_iter().map(map_candidate_evidence).collect(),
            }
        }
    }
}

fn map_candidate_cursor(val: app::CandidateCursor) -> rpc::CandidateCursor {
    rpc::CandidateCursor {
        snapshot_fingerprint: val.snapshot_fingerprint,
        query_fingerprint: val.query_fingerprint,
        offset: val.offset,
    }
}

fn map_candidate_bulk_intent(val: app::CandidateBulkIntent) -> rpc::CandidateBulkIntent {
    match val {
        app::CandidateBulkIntent::Install {
            package_id,
            source,
            include_prerelease,
        } => rpc::CandidateBulkIntent::Install {
            package_id,
            source: source.map(map_candidate_source),
            include_prerelease,
        },
        app::CandidateBulkIntent::Upgrade {
            package_id,
            source,
            include_prerelease,
        } => rpc::CandidateBulkIntent::Upgrade {
            package_id,
            source: source.map(map_candidate_source),
            include_prerelease,
        },
        app::CandidateBulkIntent::Remove { package_id } => {
            rpc::CandidateBulkIntent::Remove { package_id }
        }
        app::CandidateBulkIntent::Reinstall { package_id, source } => {
            rpc::CandidateBulkIntent::Reinstall {
                package_id,
                source: source.map(map_candidate_source),
            }
        }
    }
}

fn map_candidate_bulk_exclusion(val: app::CandidateBulkExclusion) -> rpc::CandidateBulkExclusion {
    rpc::CandidateBulkExclusion {
        package_id: val.package_id,
        update: map_candidate_update(val.update),
    }
}

fn map_candidate_bulk_action(val: app::CandidateBulkAction) -> rpc::CandidateBulkAction {
    rpc::CandidateBulkAction {
        target_count: val.target_count,
        intents: val
            .intents
            .into_iter()
            .map(map_candidate_bulk_intent)
            .collect(),
        exclusions: val
            .exclusions
            .into_iter()
            .map(map_candidate_bulk_exclusion)
            .collect(),
        omitted_exclusions: val.omitted_exclusions,
    }
}

fn map_candidate_bulk_actions(val: app::CandidateBulkActions) -> rpc::CandidateBulkActions {
    rpc::CandidateBulkActions {
        update_all: map_candidate_bulk_action(val.update_all),
        update_all_stable: val.update_all_stable.map(map_candidate_bulk_action),
        install_update: map_candidate_bulk_action(val.install_update),
        install_update_stable: val.install_update_stable.map(map_candidate_bulk_action),
        remove: val
            .remove
            .into_iter()
            .map(map_candidate_bulk_intent)
            .collect(),
        reinstall: val
            .reinstall
            .into_iter()
            .map(map_candidate_bulk_intent)
            .collect(),
    }
}

pub(super) fn page(val: app::ProjectCandidatePage) -> Option<rpc::ProjectCandidatePage> {
    // Only summary pages can carry bulk actions in the public contract.
    if val.bulk.is_some() && matches!(val.page, app::CandidatePageItems::Versions { .. }) {
        return None;
    }
    Some(rpc::ProjectCandidatePage {
        presentation_complete: val.presentation_complete,
        project_id: val.project_id,
        snapshot: map_candidate_snapshot(val.snapshot),
        show_prerelease: val.show_prerelease,
        catalog_complete: val.catalog_complete,
        page: map_candidate_page_items(val.page),
        next_cursor: val.next_cursor.map(map_candidate_cursor),
        bulk: val.bulk.map(map_candidate_bulk_actions),
    })
}
