use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use semver::Version;
use serde_json::Value;

use crate::range::compare_precedence;
use crate::unity_version::{UnityVersion, meets_minimum, package_minimum};
use alcomd_application::{PackageSourceSelector, ResolverCatalog, ResolverCatalogSource};
use alcomd_domain::vpm_range::VpmRange;

const MAX_REQUIREMENTS: usize = 4_096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageSource {
    pub authority: PackageSourceAuthority,
    pub source_identity: String,
    pub manifest_fingerprint: [u8; 32],
    pub archive_sha256: Option<[u8; 32]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageSourceAuthority {
    Repository {
        repository_locator: Option<String>,
        repository_id: String,
        repository_revision: u64,
        priority: u64,
        artifact_url: String,
        credential_reference: Option<String>,
        download_headers_present: bool,
    },
    UserPackage {
        user_package_id: alcomd_application::UserPackageId,
        source_revision: u64,
    },
}

impl PackageSource {
    pub(crate) fn download_headers(&self) -> Option<alcomd_application::PackageDownloadHeaders> {
        let PackageSourceAuthority::Repository {
            repository_locator,
            download_headers_present: true,
            ..
        } = &self.authority
        else {
            return None;
        };
        Some(alcomd_application::PackageDownloadHeaders {
            local_path: repository_locator
                .clone()
                .filter(|_| self.source_identity.starts_with("local-fileid-v1:")),
        })
    }
    fn priority(&self) -> u64 {
        match self.authority {
            PackageSourceAuthority::Repository { priority, .. } => priority,
            PackageSourceAuthority::UserPackage { .. } => u64::MAX,
        }
    }

    fn deterministic_key(&self) -> String {
        match &self.authority {
            PackageSourceAuthority::Repository { repository_id, .. } => {
                format!("repository:{repository_id}")
            }
            PackageSourceAuthority::UserPackage {
                user_package_id, ..
            } => format!("user-package:{user_package_id}"),
        }
    }

    fn matches_selector(&self, selector: &PackageSourceSelector) -> bool {
        match (&self.authority, selector) {
            (
                PackageSourceAuthority::Repository { repository_id, .. },
                PackageSourceSelector::Repository {
                    repository_id: selected,
                },
            ) => repository_id == selected,
            (
                PackageSourceAuthority::UserPackage {
                    user_package_id, ..
                },
                PackageSourceSelector::UserPackage {
                    user_package_id: selected,
                },
            ) => user_package_id == selected,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageDependency {
    pub package_id: String,
    pub range: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageCandidate {
    pub package_id: String,
    pub version: Version,
    pub yanked: bool,
    pub unity_minimum: Option<UnityVersion>,
    pub legacy_metadata_present: bool,
    pub dependencies: Vec<PackageDependency>,
    pub source: PackageSource,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolveRequest {
    pub allow_unity_incompatible: bool,
    pub package_id: String,
    pub range: String,
    pub source: Option<PackageSourceSelector>,
    pub include_prerelease: bool,
    pub unity_version: Option<UnityVersion>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPackage {
    pub package_id: String,
    pub version: Version,
    pub source: PackageSource,
    pub direct: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Resolution {
    pub packages: Vec<ResolvedPackage>,
    pub dependency_edges: Vec<PackageDependencyEdge>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct PackageDependencyEdge {
    pub from_package_id: String,
    pub to_package_id: String,
    pub range: String,
    pub direct: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolveError {
    InvalidPackageId,
    InvalidVersion,
    InvalidRange,
    TooManyRequirements,
    PackageNotFound { package_id: String },
    DependencyMissing { package_id: String },
    DependencyConflict { package_id: String },
    DuplicatePackage { package_id: String },
    UnityIncompatible { package_id: String },
    VersionYanked { package_id: String },
    SourceAmbiguous { package_id: String, version: String },
    LegacyCleanupRequired { package_id: String },
}

pub fn candidates_from_catalog(
    catalog: &ResolverCatalog,
) -> Result<Vec<PackageCandidate>, ResolveError> {
    let mut candidates = Vec::with_capacity(catalog.entries.len());
    for row in &catalog.entries {
        let version = Version::parse(&row.version).map_err(|_| ResolveError::InvalidVersion)?;
        let unity_minimum = package_minimum(row.unity.as_deref(), row.unity_release.as_deref())
            .map_err(|_| ResolveError::InvalidRange)?;
        let dependencies = serde_json::from_str::<Value>(&row.dependencies_json)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .ok_or(ResolveError::InvalidRange)?
            .into_iter()
            .map(|(package_id, value)| {
                let range = value.as_str().ok_or(ResolveError::InvalidRange)?;
                validate_package_id(&package_id)?;
                VpmRange::parse(range).map_err(|_| ResolveError::InvalidRange)?;
                Ok(PackageDependency {
                    package_id,
                    range: range.to_owned(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let source = match &row.source {
            ResolverCatalogSource::Repository {
                repository_locator,
                repository_id,
                repository_revision,
                repository_priority,
                source_identity,
                artifact_url,
                credential_reference,
                download_headers_present,
                zip_sha256,
                local_zip_sha256,
                manifest_fingerprint,
            } => PackageSource {
                authority: PackageSourceAuthority::Repository {
                    repository_locator: (!repository_locator.is_empty())
                        .then(|| repository_locator.clone()),
                    repository_id: repository_id.clone(),
                    repository_revision: *repository_revision,
                    priority: *repository_priority,
                    artifact_url: artifact_url.clone(),
                    credential_reference: credential_reference.clone(),
                    download_headers_present: *download_headers_present,
                },
                source_identity: source_identity.clone(),
                manifest_fingerprint: *manifest_fingerprint,
                archive_sha256: zip_sha256
                    .as_deref()
                    .map(parse_digest)
                    .transpose()?
                    .or(*local_zip_sha256),
            },
            ResolverCatalogSource::UserPackage {
                user_package_id,
                source_revision,
                source_identity,
                archive_sha256,
                manifest_fingerprint,
            } => PackageSource {
                authority: PackageSourceAuthority::UserPackage {
                    user_package_id: *user_package_id,
                    source_revision: *source_revision,
                },
                source_identity: source_identity.clone(),
                manifest_fingerprint: *manifest_fingerprint,
                archive_sha256: Some(*archive_sha256),
            },
        };
        candidates.push(PackageCandidate {
            package_id: row.package_id.clone(),
            version,
            yanked: row.yanked,
            unity_minimum,
            legacy_metadata_present: row.legacy_metadata_present,
            dependencies,
            source,
        });
    }
    candidates.sort_by(|left, right| {
        left.package_id
            .as_bytes()
            .cmp(right.package_id.as_bytes())
            .then_with(|| compare_precedence(&left.version, &right.version))
            .then_with(|| left.source.priority().cmp(&right.source.priority()))
            .then_with(|| {
                left.source
                    .deterministic_key()
                    .cmp(&right.source.deterministic_key())
            })
    });
    Ok(candidates)
}

impl fmt::Display for ResolveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPackageId => formatter.write_str("invalid package identifier"),
            Self::InvalidVersion => formatter.write_str("invalid package version"),
            Self::InvalidRange => formatter.write_str("invalid VPM version range"),
            Self::TooManyRequirements => formatter.write_str("dependency graph exceeds its limit"),
            Self::PackageNotFound { package_id } => {
                write!(
                    formatter,
                    "no compatible package candidate for {package_id}"
                )
            }
            Self::DependencyMissing { package_id } => {
                write!(formatter, "package dependency is missing: {package_id}")
            }
            Self::DuplicatePackage { package_id } => {
                write!(formatter, "duplicate package: {package_id}")
            }
            Self::DependencyConflict { package_id } => {
                write!(
                    formatter,
                    "package dependency constraints conflict: {package_id}"
                )
            }
            Self::UnityIncompatible { package_id } => {
                write!(
                    formatter,
                    "package is incompatible with Unity: {package_id}"
                )
            }
            Self::VersionYanked { package_id } => {
                write!(formatter, "package version is yanked: {package_id}")
            }
            Self::SourceAmbiguous {
                package_id,
                version,
            } => write!(
                formatter,
                "package source is ambiguous for {package_id}@{version}"
            ),
            Self::LegacyCleanupRequired { package_id } => {
                write!(
                    formatter,
                    "package requires unsupported legacy cleanup: {package_id}"
                )
            }
        }
    }
}

impl std::error::Error for ResolveError {}

#[derive(Clone, Debug)]
struct Requirement {
    from_package_id: String,
    range_text: String,
    range: VpmRange,
    source: Option<PackageSourceSelector>,
    direct: bool,
}

struct Solved<'a> {
    selected: BTreeMap<String, Selection<'a>>,
    requirements: BTreeMap<String, Vec<Requirement>>,
}

#[derive(Clone, Copy)]
enum Selection<'a> {
    Catalog(&'a PackageCandidate),
    Installed(&'a LockedPackage),
}

impl Selection<'_> {
    fn version(&self) -> &Version {
        match self {
            Self::Catalog(candidate) => &candidate.version,
            Self::Installed(locked) => &locked.version,
        }
    }

    fn dependencies(&self) -> &[PackageDependency] {
        match self {
            Self::Catalog(candidate) => &candidate.dependencies,
            Self::Installed(locked) => &locked.dependencies,
        }
    }

    fn satisfies(&self, requirements: &[Requirement], options: SolveOptions<'_>) -> bool {
        match self {
            Self::Catalog(candidate) => candidate_satisfies(
                candidate,
                requirements,
                options.include_prerelease,
                options.unity_version,
                options.unity_overrides.get(&candidate.package_id) == Some(&candidate.version),
            ),
            Self::Installed(locked) => requirements.iter().all(|requirement| {
                requirement.source.is_none()
                    && requirement.range.matches(
                        &locked.version,
                        options.include_prerelease || !locked.version.pre.is_empty(),
                    )
            }),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct LockedPackage {
    pub version: Version,
    pub dependencies: Vec<PackageDependency>,
    pub installed: bool,
}

pub(super) struct ProjectResolutionRules {
    pub locked: BTreeMap<String, LockedPackage>,
    pub direct: BTreeMap<String, VpmRange>,
    pub explicit: BTreeSet<String>,
    // Resolve restores the locked graph without cleaning up dependencies.
    pub preserve_unselected: bool,
    pub unlocked: BTreeMap<String, LockedPackage>,
    pub previous_edges: Vec<PackageDependencyEdge>,
    pub removed: BTreeSet<String>,
}

impl ProjectResolutionRules {
    fn validate_preserved(
        &self,
        selected: &BTreeMap<String, Selection<'_>>,
        include_prerelease: bool,
    ) -> Result<(), ResolveError> {
        if !self.preserve_unselected {
            return Ok(());
        }
        let unused = self.unused_after_selection(selected);
        for (id, choice) in selected {
            let version = choice.version();
            if self
                .locked
                .get(id)
                .is_some_and(|old| &old.version == version)
            {
                continue;
            }
            let conflict = || ResolveError::DependencyConflict {
                package_id: id.clone(),
            };
            if !self.explicit.contains(id)
                && self
                    .direct
                    .get(id)
                    .is_some_and(|range| !range.matches(version, include_prerelease))
            {
                return Err(conflict());
            }
            for (dependent, locked) in &self.locked {
                if unused.contains(dependent)
                    || selected
                        .get(dependent)
                        .is_some_and(|selected| selected.version() != &locked.version)
                {
                    continue;
                }
                for dependency in locked
                    .dependencies
                    .iter()
                    .filter(|dependency| &dependency.package_id == id)
                {
                    let range = VpmRange::parse(&dependency.range)
                        .map_err(|_| ResolveError::InvalidRange)?;
                    if !range.matches(
                        version,
                        include_prerelease || !locked.version.pre.is_empty(),
                    ) {
                        return Err(conflict());
                    }
                }
            }
            for package in self.unlocked.values() {
                for dependency in package
                    .dependencies
                    .iter()
                    .filter(|dependency| &dependency.package_id == id)
                {
                    if !VpmRange::parse(&dependency.range)
                        .map_err(|_| ResolveError::InvalidRange)?
                        .matches(version, include_prerelease)
                    {
                        return Err(conflict());
                    }
                }
            }
        }
        Ok(())
    }

    fn unused_after_selection(
        &self,
        selected: &BTreeMap<String, Selection<'_>>,
    ) -> BTreeSet<String> {
        let catalog_selections = selected.iter().filter_map(|(id, choice)| match choice {
            Selection::Catalog(candidate) => Some((id, *candidate)),
            Selection::Installed(_) => None,
        });
        let changed = catalog_selections
            .clone()
            .filter(|(id, candidate)| {
                self.locked
                    .get(*id)
                    .is_none_or(|old| old.version != candidate.version)
            })
            .map(|(id, _)| id.clone())
            .collect::<BTreeSet<_>>();
        let mut graph = crate::plan::graph_from_edges(self.previous_edges.iter().filter(|edge| {
            !changed.contains(&edge.from_package_id)
                && !self.removed.contains(&edge.from_package_id)
        }));
        for (id, candidate) in catalog_selections
            .clone()
            .filter(|(id, _)| changed.contains(*id))
        {
            graph.insert(
                id,
                candidate
                    .dependencies
                    .iter()
                    .map(|dependency| dependency.package_id.as_str())
                    .collect(),
            );
        }
        crate::plan::unused_locked_packages(
            &self.previous_edges,
            &graph,
            self.locked.keys(),
            self.direct
                .keys()
                .chain(self.unlocked.keys())
                .chain(catalog_selections.map(|(id, _)| id)),
            &changed,
            &self.removed,
        )
    }
}

#[derive(Clone, Copy)]
struct SolveOptions<'a> {
    prefer_prerelease: bool,
    unity_overrides: &'a BTreeMap<String, Version>,
    include_prerelease: bool,
    unity_version: Option<UnityVersion>,
    legacy_handling: LegacyCandidateHandling,
    project: Option<&'a ProjectResolutionRules>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LegacyCandidateHandling {
    Reject,
    CollectCleanupObligations,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct LegacyCleanupObligation {
    pub package_id: String,
    pub version: Version,
    pub source: PackageSource,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct UnityMigrationResolution {
    pub resolution: Resolution,
    pub legacy_cleanup_obligations: Vec<LegacyCleanupObligation>,
}

pub fn resolve_packages(
    catalog: &[PackageCandidate],
    requests: &[ResolveRequest],
) -> Result<Resolution, ResolveError> {
    resolve_packages_internal(
        catalog,
        requests,
        LegacyCandidateHandling::Reject,
        None,
        false,
    )
    .map(|resolved| resolved.resolution)
}

pub(super) fn resolve_unity_migration_packages(
    catalog: &[PackageCandidate],
    requests: &[ResolveRequest],
) -> Result<UnityMigrationResolution, ResolveError> {
    resolve_packages_internal(
        catalog,
        requests,
        LegacyCandidateHandling::CollectCleanupObligations,
        None,
        false,
    )
}

pub(super) fn resolve_project_change(
    catalog: &[PackageCandidate],
    requests: &[ResolveRequest],
    project: Option<&ProjectResolutionRules>,
    prefer_prerelease: bool,
) -> Result<UnityMigrationResolution, ResolveError> {
    resolve_packages_internal(
        catalog,
        requests,
        LegacyCandidateHandling::CollectCleanupObligations,
        project,
        prefer_prerelease,
    )
}

fn resolve_packages_internal(
    catalog: &[PackageCandidate],
    requests: &[ResolveRequest],
    legacy_handling: LegacyCandidateHandling,
    project: Option<&ProjectResolutionRules>,
    prefer_prerelease: bool,
) -> Result<UnityMigrationResolution, ResolveError> {
    if requests.is_empty() || requests.len() > MAX_REQUIREMENTS {
        return Err(ResolveError::TooManyRequirements);
    }

    let mut requirements = BTreeMap::<String, Vec<Requirement>>::new();
    let mut include_prerelease = false;
    let mut unity_version = None;
    let mut unity_overrides = BTreeMap::new();
    for request in requests {
        validate_package_id(&request.package_id)?;
        if request.allow_unity_incompatible {
            if request.unity_version.is_none() {
                return Err(ResolveError::InvalidRange);
            }
            let version = request
                .range
                .strip_prefix('=')
                .and_then(|value| Version::parse(value).ok())
                .ok_or(ResolveError::InvalidRange)?;
            if unity_overrides
                .insert(request.package_id.clone(), version)
                .is_some()
                || unity_overrides.len() > 1
            {
                return Err(ResolveError::InvalidRange);
            }
        }
        include_prerelease |= request.include_prerelease;
        if let Some(request_unity) = request.unity_version {
            if unity_version.is_some_and(|existing| existing != request_unity) {
                return Err(ResolveError::InvalidRange);
            }
            unity_version = Some(request_unity);
        }
        let range = VpmRange::parse(&request.range).map_err(|_| ResolveError::InvalidRange)?;
        requirements
            .entry(request.package_id.clone())
            .or_default()
            .push(Requirement {
                from_package_id: request.package_id.clone(),
                range_text: range.canonical(),
                range,
                source: request.source.clone(),
                direct: true,
            });
    }

    let mut catalog_by_id = BTreeMap::<&str, Vec<&PackageCandidate>>::new();
    for candidate in catalog {
        validate_candidate(candidate)?;
        catalog_by_id
            .entry(candidate.package_id.as_str())
            .or_default()
            .push(candidate);
    }

    let solved = solve(
        &catalog_by_id,
        requirements.clone(),
        BTreeMap::new(),
        SolveOptions {
            prefer_prerelease,
            unity_overrides: &unity_overrides,
            include_prerelease,
            unity_version,
            legacy_handling,
            project,
        },
    )?;
    let direct_ids = requests
        .iter()
        .map(|request| request.package_id.as_str())
        .collect::<BTreeSet<_>>();
    let legacy_cleanup_obligations = solved
        .selected
        .values()
        .filter_map(|selection| match selection {
            Selection::Catalog(candidate) => Some(*candidate),
            Selection::Installed(_) => None,
        })
        .filter(|candidate| candidate.legacy_metadata_present)
        .map(|candidate| LegacyCleanupObligation {
            package_id: candidate.package_id.clone(),
            version: candidate.version.clone(),
            source: candidate.source.clone(),
        })
        .collect();
    let packages = solved
        .selected
        .into_values()
        .filter_map(|selection| match selection {
            Selection::Catalog(candidate) => Some(candidate),
            Selection::Installed(_) => None,
        })
        .map(|candidate| ResolvedPackage {
            package_id: candidate.package_id.clone(),
            version: candidate.version.clone(),
            source: candidate.source.clone(),
            direct: direct_ids.contains(candidate.package_id.as_str()),
        })
        .collect();
    let mut dependency_edges = solved
        .requirements
        .into_iter()
        .flat_map(|(to_package_id, requirements)| {
            requirements
                .into_iter()
                .map(move |requirement| PackageDependencyEdge {
                    from_package_id: requirement.from_package_id,
                    to_package_id: to_package_id.clone(),
                    range: requirement.range_text,
                    direct: requirement.direct,
                })
        })
        .collect::<Vec<_>>();
    dependency_edges.sort();
    dependency_edges.dedup();
    Ok(UnityMigrationResolution {
        resolution: Resolution {
            packages,
            dependency_edges,
        },
        legacy_cleanup_obligations,
    })
}

fn solve<'a>(
    catalog: &BTreeMap<&str, Vec<&'a PackageCandidate>>,
    requirements: BTreeMap<String, Vec<Requirement>>,
    selected: BTreeMap<String, Selection<'a>>,
    options: SolveOptions<'a>,
) -> Result<Solved<'a>, ResolveError> {
    for (package_id, package_requirements) in &requirements {
        if let Some(candidate) = selected.get(package_id)
            && !candidate.satisfies(package_requirements, options)
        {
            return Err(ResolveError::PackageNotFound {
                package_id: package_id.clone(),
            });
        }
    }

    let Some((package_id, package_requirements)) = requirements
        .iter()
        .find(|(package_id, _)| !selected.contains_key(*package_id))
    else {
        if let Some(project) = options.project {
            project.validate_preserved(&selected, options.include_prerelease)?;
        }
        return Ok(Solved {
            selected,
            requirements,
        });
    };

    if let Some(local) = options
        .project
        .and_then(|project| project.unlocked.get(package_id))
    {
        if !local.installed {
            return Err(ResolveError::DuplicatePackage {
                package_id: package_id.clone(),
            });
        }
        let choice = Selection::Installed(local);
        if !choice.satisfies(package_requirements, options) {
            return Err(ResolveError::DependencyConflict {
                package_id: package_id.clone(),
            });
        }
        return solve_after_choice(
            catalog,
            &requirements,
            &selected,
            options,
            package_id,
            choice,
        );
    }
    let locked = options
        .project
        .filter(|project| !project.explicit.contains(package_id))
        .and_then(|project| project.locked.get(package_id));
    let mut last_error = None;
    if let Some(locked) = locked.filter(|locked| locked.installed)
        && options
            .project
            .is_some_and(|project| project.preserve_unselected)
    {
        let choice = Selection::Installed(locked);
        if choice.satisfies(package_requirements, options) {
            match solve_after_choice(
                catalog,
                &requirements,
                &selected,
                options,
                package_id,
                choice,
            ) {
                Ok(solution) => return Ok(solution),
                Err(
                    error @ (ResolveError::SourceAmbiguous { .. }
                    | ResolveError::LegacyCleanupRequired { .. }
                    | ResolveError::TooManyRequirements),
                ) => return Err(error),
                Err(error) => last_error = Some(error),
            }
        }
    }
    let mut candidates = catalog
        .get(package_id.as_str())
        .into_iter()
        .flatten()
        .copied()
        .filter(|candidate| {
            candidate_satisfies(
                candidate,
                package_requirements,
                options.include_prerelease,
                options.unity_version,
                options.unity_overrides.get(&candidate.package_id) == Some(&candidate.version),
            )
        })
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        return Err(last_error.unwrap_or_else(|| {
            classify_no_candidates(
                catalog,
                package_id,
                package_requirements,
                options.include_prerelease,
                options.unity_version,
            )
        }));
    }
    let preferred = |candidate: &PackageCandidate| {
        locked.is_some_and(|locked| {
            compare_precedence(&locked.version, &candidate.version) == Ordering::Equal
        })
    };
    let prefer_stable = |candidate: &PackageCandidate| {
        !options.prefer_prerelease
            && candidate.version.pre.is_empty()
            && options
                .project
                .and_then(|project| project.locked.get(package_id))
                .is_none_or(|installed| {
                    !candidate.version.cmp_precedence(&installed.version).is_lt()
                })
    };
    candidates.sort_by(|left, right| {
        preferred(right)
            .cmp(&preferred(left))
            .then_with(|| prefer_stable(right).cmp(&prefer_stable(left)))
            .then_with(|| candidate_order(left, right))
    });

    let mut index = 0;
    while index < candidates.len() {
        let precedence_end = candidates[index..]
            .iter()
            .position(|candidate| {
                compare_precedence(&candidate.version, &candidates[index].version)
                    != Ordering::Equal
            })
            .map_or(candidates.len(), |offset| index + offset);
        let precedence_group = &candidates[index..precedence_end];
        let best_priority = precedence_group
            .iter()
            .map(|candidate| candidate.source.priority())
            .min()
            .expect("non-empty candidate group");
        let preferred = precedence_group
            .iter()
            .copied()
            .filter(|candidate| candidate.source.priority() == best_priority)
            .collect::<Vec<_>>();
        let has_repository = precedence_group.iter().any(|candidate| {
            matches!(
                candidate.source.authority,
                PackageSourceAuthority::Repository { .. }
            )
        });
        let has_user_package = precedence_group.iter().any(|candidate| {
            matches!(
                candidate.source.authority,
                PackageSourceAuthority::UserPackage { .. }
            )
        });
        let source_is_explicit = package_requirements
            .iter()
            .any(|requirement| requirement.source.is_some());
        if source_group_is_ambiguous(
            source_is_explicit,
            has_repository,
            has_user_package,
            preferred.len(),
        ) {
            return Err(ResolveError::SourceAmbiguous {
                package_id: package_id.clone(),
                version: candidates[index].version.to_string(),
            });
        }
        let candidate = preferred[0];
        if candidate.legacy_metadata_present
            && options.legacy_handling == LegacyCandidateHandling::Reject
        {
            return Err(ResolveError::LegacyCleanupRequired {
                package_id: package_id.clone(),
            });
        }

        match solve_after_choice(
            catalog,
            &requirements,
            &selected,
            options,
            package_id,
            Selection::Catalog(candidate),
        ) {
            Ok(solution) => return Ok(solution),
            Err(error @ ResolveError::SourceAmbiguous { .. })
            | Err(error @ ResolveError::LegacyCleanupRequired { .. })
            | Err(error @ ResolveError::TooManyRequirements) => return Err(error),
            Err(error) => last_error = Some(error),
        }
        index = precedence_end;
    }

    Err(last_error.unwrap_or_else(|| ResolveError::PackageNotFound {
        package_id: package_id.clone(),
    }))
}

fn solve_after_choice<'a>(
    catalog: &BTreeMap<&str, Vec<&'a PackageCandidate>>,
    requirements: &BTreeMap<String, Vec<Requirement>>,
    selected: &BTreeMap<String, Selection<'a>>,
    options: SolveOptions<'a>,
    package_id: &str,
    choice: Selection<'a>,
) -> Result<Solved<'a>, ResolveError> {
    let mut next_requirements = requirements.clone();
    for dependency in choice.dependencies() {
        let range = VpmRange::parse(&dependency.range).map_err(|_| ResolveError::InvalidRange)?;
        next_requirements
            .entry(dependency.package_id.clone())
            .or_default()
            .push(Requirement {
                from_package_id: package_id.to_owned(),
                range_text: range.canonical(),
                range,
                source: None,
                direct: false,
            });
    }
    if next_requirements.values().map(Vec::len).sum::<usize>() > MAX_REQUIREMENTS {
        return Err(ResolveError::TooManyRequirements);
    }
    let mut next_selected = selected.clone();
    next_selected.insert(package_id.to_owned(), choice);
    solve(catalog, next_requirements, next_selected, options)
}

fn classify_no_candidates(
    catalog: &BTreeMap<&str, Vec<&PackageCandidate>>,
    package_id: &str,
    requirements: &[Requirement],
    include_prerelease: bool,
    unity_version: Option<UnityVersion>,
) -> ResolveError {
    let Some(candidates) = catalog.get(package_id) else {
        return if requirements.iter().any(|requirement| !requirement.direct) {
            ResolveError::DependencyMissing {
                package_id: package_id.to_owned(),
            }
        } else {
            ResolveError::PackageNotFound {
                package_id: package_id.to_owned(),
            }
        };
    };
    let source_and_range_match = |candidate: &&PackageCandidate| {
        requirements.iter().all(|requirement| {
            requirement
                .source
                .as_ref()
                .is_none_or(|selector| candidate.source.matches_selector(selector))
                && requirement
                    .range
                    .matches(&candidate.version, include_prerelease)
        })
    };
    if candidates
        .iter()
        .copied()
        .filter(source_and_range_match)
        .any(|candidate| candidate.yanked)
    {
        return ResolveError::VersionYanked {
            package_id: package_id.to_owned(),
        };
    }
    if candidates
        .iter()
        .copied()
        .filter(source_and_range_match)
        .any(|candidate| !meets_minimum(unity_version, candidate.unity_minimum))
    {
        return ResolveError::UnityIncompatible {
            package_id: package_id.to_owned(),
        };
    }
    if requirements.len() > 1 || requirements.iter().any(|requirement| !requirement.direct) {
        ResolveError::DependencyConflict {
            package_id: package_id.to_owned(),
        }
    } else {
        ResolveError::PackageNotFound {
            package_id: package_id.to_owned(),
        }
    }
}

fn candidate_satisfies(
    candidate: &PackageCandidate,
    requirements: &[Requirement],
    include_prerelease: bool,
    unity_version: Option<UnityVersion>,
    allow_unity_incompatible: bool,
) -> bool {
    !candidate.yanked
        && (allow_unity_incompatible || meets_minimum(unity_version, candidate.unity_minimum))
        && requirements.iter().all(|requirement| {
            requirement
                .source
                .as_ref()
                .is_none_or(|selector| candidate.source.matches_selector(selector))
                && requirement
                    .range
                    .matches(&candidate.version, include_prerelease)
        })
}

fn candidate_order(left: &&PackageCandidate, right: &&PackageCandidate) -> Ordering {
    compare_precedence(&right.version, &left.version)
        .then_with(|| left.source.priority().cmp(&right.source.priority()))
        .then_with(|| left.package_id.as_bytes().cmp(right.package_id.as_bytes()))
}

/// Shared source selection rule; display ordering must never decide ambiguity.
pub(crate) fn source_group_is_ambiguous(
    explicit: bool,
    has_repository: bool,
    has_user_package: bool,
    preferred_count: usize,
) -> bool {
    (!explicit && has_repository && has_user_package) || preferred_count > 1
}

fn validate_candidate(candidate: &PackageCandidate) -> Result<(), ResolveError> {
    validate_package_id(&candidate.package_id)?;
    let authority_valid = match &candidate.source.authority {
        PackageSourceAuthority::Repository {
            repository_id,
            repository_revision,
            priority,
            artifact_url,
            ..
        } => {
            !repository_id.is_empty()
                && *repository_revision != 0
                && *priority != 0
                && !artifact_url.is_empty()
        }
        PackageSourceAuthority::UserPackage {
            source_revision, ..
        } => *source_revision != 0,
    };
    if !authority_valid
        || candidate.source.source_identity.is_empty()
        || candidate.dependencies.len() > MAX_REQUIREMENTS
    {
        return Err(ResolveError::InvalidPackageId);
    }
    for dependency in &candidate.dependencies {
        validate_package_id(&dependency.package_id)?;
        VpmRange::parse(&dependency.range).map_err(|_| ResolveError::InvalidRange)?;
    }
    Ok(())
}

fn validate_package_id(value: &str) -> Result<(), ResolveError> {
    if value.is_empty()
        || value.len() > 128
        || !value.as_bytes()[0].is_ascii_alphanumeric()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(ResolveError::InvalidPackageId);
    }
    Ok(())
}

fn parse_digest(value: &str) -> Result<[u8; 32], ResolveError> {
    if value.len() != 64
        || value
            .bytes()
            .any(|byte| !byte.is_ascii_digit() && !(b'a'..=b'f').contains(&byte))
    {
        return Err(ResolveError::InvalidRange);
    }
    let mut digest = [0_u8; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        digest[index] = (digest_nibble(pair[0]) << 4) | digest_nibble(pair[1]);
    }
    Ok(digest)
}

fn digest_nibble(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(
        package_id: &str,
        version: &str,
        priority: u64,
        repository_id: &str,
        dependencies: &[(&str, &str)],
    ) -> PackageCandidate {
        PackageCandidate {
            package_id: package_id.to_owned(),
            version: Version::parse(version).expect("version"),
            yanked: false,
            unity_minimum: None,
            legacy_metadata_present: false,
            dependencies: dependencies
                .iter()
                .map(|(package_id, range)| PackageDependency {
                    package_id: (*package_id).to_owned(),
                    range: (*range).to_owned(),
                })
                .collect(),
            source: PackageSource {
                authority: PackageSourceAuthority::Repository {
                    credential_reference: None,
                    download_headers_present: false,
                    repository_locator: None,
                    repository_id: repository_id.to_owned(),
                    repository_revision: 1,
                    priority,
                    artifact_url: format!("https://example.invalid/{package_id}-{version}.zip"),
                },
                source_identity: format!("source:{repository_id}"),
                manifest_fingerprint: [priority as u8; 32],
                archive_sha256: Some([priority as u8; 32]),
            },
        }
    }

    fn request(package_id: &str, range: &str) -> ResolveRequest {
        ResolveRequest {
            allow_unity_incompatible: false,
            package_id: package_id.to_owned(),
            range: range.to_owned(),
            source: None,
            include_prerelease: false,
            unity_version: Some(UnityVersion::major_minor(2022, 3)),
        }
    }

    #[test]
    fn manual_unity_override_is_exact_root_only_and_preserves_other_checks() {
        let mut root = candidate(
            "com.example.root",
            "1.0.0",
            1,
            "repo-a",
            &[("com.example.child", "=1.0.0")],
        );
        root.unity_minimum = Some(UnityVersion::major_minor(2023, 1));
        let mut child = candidate("com.example.child", "1.0.0", 1, "repo-a", &[]);
        child.unity_minimum = Some(UnityVersion::major_minor(2023, 1));
        let mut target = request("com.example.root", "=1.0.0");
        assert!(resolve_packages(&[root.clone(), child.clone()], &[target.clone()]).is_err());
        target.allow_unity_incompatible = true;
        assert!(
            resolve_packages(&[root.clone(), child.clone()], &[target.clone()]).is_err(),
            "dependency remains constrained"
        );
        child.unity_minimum = None;
        assert_eq!(
            resolve_packages(&[root.clone(), child.clone()], &[target.clone()])
                .expect("manual root")
                .packages
                .len(),
            2
        );
        root.yanked = true;
        assert!(resolve_packages(&[root.clone(), child.clone()], &[target.clone()]).is_err());
        root.yanked = false;
        target.unity_version = None;
        assert_eq!(
            resolve_packages(&[root.clone(), child.clone()], &[target.clone()]),
            Err(ResolveError::InvalidRange)
        );
        target.unity_version = Some(UnityVersion::major_minor(2022, 3));
        target.range = "^1.0.0".into();
        assert_eq!(
            resolve_packages(&[root.clone(), child.clone()], &[target.clone()]),
            Err(ResolveError::InvalidRange)
        );
        target.range = "=1.0.0".into();
        let mut other_source = root.clone();
        other_source.source = candidate("com.example.root", "1.0.0", 1, "repo-b", &[]).source;
        assert!(matches!(
            resolve_packages(&[root, other_source, child], &[target]),
            Err(ResolveError::SourceAmbiguous { .. })
        ));
    }

    fn user_candidate(package_id: &str, version: &str) -> PackageCandidate {
        PackageCandidate {
            package_id: package_id.to_owned(),
            version: Version::parse(version).expect("version"),
            yanked: false,
            unity_minimum: None,
            legacy_metadata_present: false,
            dependencies: Vec::new(),
            source: PackageSource {
                authority: PackageSourceAuthority::UserPackage {
                    user_package_id: alcomd_application::UserPackageId::new(),
                    source_revision: 1,
                },
                source_identity: "user-package-source".to_owned(),
                manifest_fingerprint: [8; 32],
                archive_sha256: Some([9; 32]),
            },
        }
    }

    #[test]
    fn direct_and_transitive_resolution_is_deterministic_across_input_order() {
        let catalog = vec![
            candidate(
                "com.example.root",
                "1.0.0",
                1,
                "repo-a",
                &[("com.example.dep", "^1.0.0")],
            ),
            candidate("com.example.dep", "1.1.0", 2, "repo-b", &[]),
            candidate("com.example.dep", "1.2.0", 1, "repo-a", &[]),
        ];
        let mut reversed = catalog.clone();
        reversed.reverse();
        let left = resolve_packages(&catalog, &[request("com.example.root", "1.0.0")])
            .expect("resolution");
        let right = resolve_packages(&reversed, &[request("com.example.root", "1.0.0")])
            .expect("resolution");
        assert_eq!(left, right);
        assert_eq!(
            left.packages
                .iter()
                .map(|package| (package.package_id.as_str(), package.version.to_string()))
                .collect::<Vec<_>>(),
            [
                ("com.example.dep", "1.2.0".to_owned()),
                ("com.example.root", "1.0.0".to_owned())
            ]
        );
    }

    #[test]
    fn same_precedence_and_priority_is_ambiguous_instead_of_using_iteration_order() {
        let catalog = [
            candidate("com.example.pkg", "1.0.0+left", 1, "repo-a", &[]),
            candidate("com.example.pkg", "1.0.0+right", 1, "repo-b", &[]),
        ];
        assert!(matches!(
            resolve_packages(&catalog, &[request("com.example.pkg", ">=1.0.0")]),
            Err(ResolveError::SourceAmbiguous { .. })
        ));
    }

    #[test]
    fn repository_and_user_package_require_explicit_source_without_hidden_priority() {
        let repository = candidate("com.example.pkg", "1.0.0", 1, "repo-a", &[]);
        let user = user_candidate("com.example.pkg", "1.0.0");
        let user_id = match &user.source.authority {
            PackageSourceAuthority::UserPackage {
                user_package_id, ..
            } => *user_package_id,
            PackageSourceAuthority::Repository { .. } => unreachable!(),
        };
        assert!(matches!(
            resolve_packages(
                &[repository.clone(), user.clone()],
                &[request("com.example.pkg", "=1.0.0")]
            ),
            Err(ResolveError::SourceAmbiguous { .. })
        ));

        let mut repository_request = request("com.example.pkg", "=1.0.0");
        repository_request.source = Some(PackageSourceSelector::Repository {
            repository_id: "repo-a".to_owned(),
        });
        let repository_resolution =
            resolve_packages(&[repository.clone(), user.clone()], &[repository_request])
                .expect("explicit repository source");
        assert!(matches!(
            repository_resolution.packages[0].source.authority,
            PackageSourceAuthority::Repository { .. }
        ));

        let mut user_request = request("com.example.pkg", "=1.0.0");
        user_request.source = Some(PackageSourceSelector::UserPackage {
            user_package_id: user_id,
        });
        let user_resolution =
            resolve_packages(&[repository, user], &[user_request]).expect("explicit user source");
        assert!(matches!(
            user_resolution.packages[0].source.authority,
            PackageSourceAuthority::UserPackage { .. }
        ));
    }

    #[test]
    fn build_metadata_never_becomes_a_hidden_version_tiebreak() {
        let catalog = [
            candidate("com.example.pkg", "1.0.0+z", 2, "repo-low", &[]),
            candidate("com.example.pkg", "1.0.0+a", 1, "repo-high", &[]),
        ];
        let resolution = resolve_packages(&catalog, &[request("com.example.pkg", ">=1.0.0")])
            .expect("resolution");
        assert!(matches!(
            &resolution.packages[0].source.authority,
            PackageSourceAuthority::Repository { repository_id, .. }
                if repository_id == "repo-high"
        ));
        assert_eq!(resolution.packages[0].version.to_string(), "1.0.0+a");
    }

    #[test]
    fn yanked_unity_and_source_pin_constraints_fail_closed() {
        let mut blocked = candidate("com.example.pkg", "1.0.0", 1, "repo-a", &[]);
        blocked.yanked = true;
        let mut incompatible = candidate("com.example.pkg", "2.0.0", 1, "repo-a", &[]);
        incompatible.unity_minimum = Some(UnityVersion::major_minor(2023, 1));
        let mut pinned = request("com.example.pkg", ">=1.0.0");
        pinned.source = Some(PackageSourceSelector::Repository {
            repository_id: "repo-b".to_owned(),
        });
        assert!(matches!(
            resolve_packages(&[blocked, incompatible], &[pinned]),
            Err(ResolveError::PackageNotFound { .. })
        ));
    }

    #[test]
    fn normal_resolution_rejects_direct_and_transitive_legacy_candidates() {
        let mut direct = candidate("com.example.legacy", "1.0.0", 1, "repo-a", &[]);
        direct.legacy_metadata_present = true;
        assert_eq!(
            resolve_packages(&[direct], &[request("com.example.legacy", "=1.0.0")]),
            Err(ResolveError::LegacyCleanupRequired {
                package_id: "com.example.legacy".to_owned(),
            })
        );

        let root = candidate(
            "com.example.root",
            "1.0.0",
            1,
            "repo-a",
            &[("com.example.legacy", "=1.0.0")],
        );
        let mut transitive = candidate("com.example.legacy", "1.0.0", 1, "repo-a", &[]);
        transitive.legacy_metadata_present = true;
        assert_eq!(
            resolve_packages(
                &[root, transitive],
                &[request("com.example.root", "=1.0.0")],
            ),
            Err(ResolveError::LegacyCleanupRequired {
                package_id: "com.example.legacy".to_owned(),
            })
        );
    }

    #[test]
    fn migration_resolution_collects_exact_deterministic_legacy_obligations() {
        let root = candidate(
            "com.example.root",
            "1.0.0",
            1,
            "repo-a",
            &[("com.example.legacy", "=2.0.0")],
        );
        let mut legacy = candidate("com.example.legacy", "2.0.0", 7, "repo-b", &[]);
        legacy.legacy_metadata_present = true;
        let expected_source = legacy.source.clone();
        let catalog = vec![root, legacy];
        let mut reversed = catalog.clone();
        reversed.reverse();

        let left =
            resolve_unity_migration_packages(&catalog, &[request("com.example.root", "=1.0.0")])
                .expect("migration resolution");
        let right =
            resolve_unity_migration_packages(&reversed, &[request("com.example.root", "=1.0.0")])
                .expect("migration resolution from reversed input");

        assert_eq!(left, right);
        assert_eq!(
            left.legacy_cleanup_obligations,
            [LegacyCleanupObligation {
                package_id: "com.example.legacy".to_owned(),
                version: Version::parse("2.0.0").expect("version"),
                source: expected_source,
            }]
        );
        assert_eq!(left.resolution.packages.len(), 2);
    }

    #[test]
    fn migration_mode_preserves_ambiguity_and_requirement_limits() {
        let ambiguous = [
            candidate("com.example.pkg", "1.0.0+left", 1, "repo-a", &[]),
            candidate("com.example.pkg", "1.0.0+right", 1, "repo-b", &[]),
        ];
        assert!(matches!(
            resolve_unity_migration_packages(&ambiguous, &[request("com.example.pkg", ">=1.0.0")],),
            Err(ResolveError::SourceAmbiguous { .. })
        ));

        let requests = (0..=MAX_REQUIREMENTS)
            .map(|index| request(&format!("com.example.package{index}"), "=1.0.0"))
            .collect::<Vec<_>>();
        assert_eq!(
            resolve_packages(&[], &requests),
            Err(ResolveError::TooManyRequirements)
        );
        assert_eq!(
            resolve_unity_migration_packages(&[], &requests),
            Err(ResolveError::TooManyRequirements)
        );
    }
}
