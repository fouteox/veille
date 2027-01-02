//! Where the code of each application is, for the links of the dashboard.
use crate::{
    cli::Settings,
    storage::{Application, FIRST},
};
use anyhow::{Context, Result};
use reqwest::Url;
use secrecy::ExposeSecret;
use serde::Serialize;

const SCHEME: &str = "https://";

/// By the name of its application, which is empty for the first one, whatever its name.
#[derive(Default)]
pub struct Repositories(Vec<(String, Repository)>);

#[derive(Clone, Serialize)]
pub struct Repository {
    service: Service,
    address: String,
    /// Where the application is in the repository. Empty at the root.
    folder: String,
}

/// Each one has its own links: see `code.ts` in the dashboard.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Service {
    Github,
    Gitlab,
    Bitbucket,
    /// On a server of its own. Its addresses share nothing with those of bitbucket.org.
    BitbucketDataCenter,
}

impl Repositories {
    pub fn new(settings: &Settings) -> Result<Self> {
        let Some(list) = &settings.repository else {
            return Ok(Self::default());
        };
        // An address copied from Git may hold a token: the error does not show it.
        parse(list.expose_secret()).map(Self).context(
            "VEILLE_REPOSITORY: expected an address such as https://github.com/acme/shop, with the \
             folder of the application but no branch, or a list such as \
             Shop=https://github.com/acme/shop,Blog=https://github.com/acme/blog",
        )
    }

    /// None when nobody told. An address without a name never serves another application than the first one: it would
    /// lead to the wrong code, and its issues to the wrong readers.
    pub fn of(&self, application: &Application) -> Option<&Repository> {
        let find = |name: &str| self.0.iter().find(|(known, _)| known == name);
        let named = Some(&*application.name).filter(|name| !name.is_empty());
        let unnamed = (application.id == FIRST).then_some("");
        let found = named.and_then(find).or_else(|| unnamed.and_then(find));
        found.map(|(_, repository)| repository)
    }
}

/// A name may hold any character, and an address holds no comma.
fn parse(mut list: &str) -> Option<Vec<(String, Repository)>> {
    let mut repositories = Vec::new();
    while !list.trim().is_empty() {
        let (name, rest) = list.split_once(SCHEME)?;
        let (path, rest) = rest.split_once(',').unwrap_or((rest, ""));
        let name = name.trim();
        let application = match name.strip_suffix('=') {
            Some(name) => Some(name.trim()).filter(|name| !name.is_empty())?,
            None => Some(name).filter(|name| name.is_empty())?,
        };
        repositories.push((application.to_owned(), Repository::new(path)?));
        list = rest;
    }
    Some(repositories)
}

impl Repository {
    /// The repository, then the folder of the application when it is not at the root, as in
    /// `https://github.com/acme/shop/apps/api`.
    fn new(path: &str) -> Option<Self> {
        let address = Url::parse(&format!("{SCHEME}{}", path.trim())).ok()?;
        let segments = address.path_segments()?.filter(|part| !part.is_empty());
        let segments: Vec<_> = segments.collect();
        let (service, length) = recognize(address.host_str()?, &segments);
        let (repository, folder) = segments.split_at_checked(length)?;
        if repository.len() < 2 {
            return None;
        }
        let folder = match (service, folder) {
            // A browser shows a branch before a folder. It can hold a `/`, so nothing tells where the folder starts.
            (Service::Github, ["tree" | "blob", ..])
            | (Service::Gitlab, ["-", "tree" | "blob", ..]) => return None,
            // Here the folder is easy to find: a branch with a `/` has no page on bitbucket.org, and a Data Center puts the
            // branch at the end of the address.
            (Service::Gitlab, ["-", folder @ ..])
            | (Service::Bitbucket, ["src", _, folder @ ..])
            | (Service::BitbucketDataCenter, ["browse", folder @ ..])
            | (_, folder) => folder,
        };
        // Without the user and the password.
        let origin = address.origin().ascii_serialization();
        let repository = match (service, repository) {
            // What Git clones. Its pages are elsewhere.
            (Service::BitbucketDataCenter, [server @ .., "scm", key, name]) if is_git(name) => {
                [server, &["projects", key, "repos", name]]
                    .concat()
                    .join("/")
            }
            _ => repository.join("/"),
        };
        let repository = repository.strip_suffix(".git").unwrap_or(&repository);
        Some(Self {
            service,
            address: format!("{origin}/{repository}"),
            folder: folder.join("/"),
        })
    }
}

fn is_git(name: &str) -> bool {
    name.strip_suffix(".git").is_some()
}

/// The service, and how many parts of the path name the repository. An unknown server is a GitHub Enterprise one, unless
/// its address has the shape of another service.
fn recognize(host: &str, path: &[&str]) -> (Service, usize) {
    // GitLab ends the name of a project with `/-/`, because its groups can hold other groups.
    let dash = path.iter().position(|part| *part == "-");
    let page = |part: &[&str]| matches!(part, ["projects" | "users", _, "repos", _]);
    let page = path.windows(4).position(page).map(|start| start + 4);
    let clone = |part: &[&str]| matches!(part, ["scm", _, name] if is_git(name));
    let clone = path.windows(3).position(clone).map(|start| start + 3);
    match (host.trim_start_matches("www."), dash, page.or(clone)) {
        ("github.com", ..) => (Service::Github, 2),
        ("bitbucket.org", ..) => (Service::Bitbucket, 2),
        (_, Some(end), _) => (Service::Gitlab, end),
        _ if host.contains("gitlab") => (Service::Gitlab, path.len()),
        (_, _, Some(end)) => (Service::BitbucketDataCenter, end),
        _ => (Service::Github, 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn told(list: &str) -> Result<Repositories> {
        Repositories::new(&Settings::from_args(&["--repository", list]))
    }

    fn application(id: u32, name: &str) -> Application {
        Application {
            id,
            name: name.into(),
            todo: 0,
            received: true,
        }
    }

    #[test]
    fn each_application_has_its_repository() {
        let address = |list: &str, id, name| {
            let repositories = told(list).unwrap();
            let found = repositories.of(&application(id, name));
            found.map(|repository| repository.address.clone())
        };
        let shop = Some("https://github.com/acme/shop".to_owned());
        let one = "https://github.com/acme/shop";
        assert_eq!(address(one, 1, "Shop"), shop);
        assert_eq!(address(one, 1, ""), shop);
        // Not the code of the first one.
        assert_eq!(address(one, 2, "Blog"), None);

        let several = "Shop, A=B=https://github.com/acme/shop, Blog = https://git.test/acme/blog,";
        assert_eq!(address(several, 1, "Shop, A=B"), shop);
        let blog = Some("https://git.test/acme/blog".to_owned());
        assert_eq!(address(several, 2, "Blog"), blog);
        assert_eq!(address(several, 1, "Other"), None);
        assert_eq!(address(several, 1, ""), None);

        let none = Repositories::new(&Settings::from_args(&[])).unwrap();
        assert!(none.of(&application(1, "")).is_none());
    }

    /// What the dashboard reads for each address: its repository, then the folder. `schemas.ts` has the same services.
    fn check(service: &str, addresses: &[(&str, &str, &str)]) {
        for (copied, address, folder) in addresses {
            let address = format!("{SCHEME}{address}");
            let expected = json!({"service": service, "address": address, "folder": folder});
            assert_eq!(json!(Repository::new(copied)), expected, "{copied}");
        }
    }

    #[test]
    fn an_address_of_github_is_understood_as_people_copy_it() {
        let shop = "github.com/acme/shop";
        check(
            "github",
            &[
                ("github.com/acme/shop/", shop, ""),
                ("github.com/acme/shop.git", shop, ""),
                ("me:secret@github.com/acme/shop?tab=readme#top", shop, ""),
                ("github.com/acme/shop/apps/api", shop, "apps/api"),
                (
                    "git.test/acme/shop/apps/api",
                    "git.test/acme/shop",
                    "apps/api",
                ),
                ("github.com/acme/shop/scm/a/b.git", shop, "scm/a/b.git"),
                ("git.test/scm/shop/api", "git.test/scm/shop", "api"),
                // These names say nothing of another service.
                (
                    "github.com/gitlab/-/projects/a/repos/b",
                    "github.com/gitlab/-",
                    "projects/a/repos/b",
                ),
            ],
        );
    }

    #[test]
    fn an_address_of_gitlab_ends_its_project_with_a_dash() {
        let shop = "gitlab.com/acme/web/shop";
        check(
            "gitlab",
            &[
                ("gitlab.com/acme/shop", "gitlab.com/acme/shop", ""),
                ("me:secret@gitlab.com/acme/web/shop.git", shop, ""),
                ("gitlab.com/acme/web/shop/-/apps/-/api", shop, "apps/-/api"),
                (
                    "my-gitlab.test:8443/a/shop",
                    "my-gitlab.test:8443/a/shop",
                    "",
                ),
                (
                    "gitlab.com/scm/acme/shop.git",
                    "gitlab.com/scm/acme/shop",
                    "",
                ),
                // Nothing else tells that this server is a GitLab.
                ("acme.test/git/acme/shop/-/", "acme.test/git/acme/shop", ""),
            ],
        );
    }

    #[test]
    fn an_address_of_bitbucket_is_understood_as_the_browser_shows_it() {
        let shop = "bitbucket.org/acme/shop";
        check(
            "bitbucket",
            &[
                ("bitbucket.org/acme/shop.git", shop, ""),
                (
                    "www.bitbucket.org/acme/shop",
                    "www.bitbucket.org/acme/shop",
                    "",
                ),
                ("bitbucket.org/acme/shop/src/main/", shop, ""),
                ("bitbucket.org/acme/shop/src/v2/src/api", shop, "src/api"),
                ("bitbucket.org/acme/shop/src", shop, "src"),
                ("bitbucket.org/acme/shop/apps/api", shop, "apps/api"),
            ],
        );
        let shop = "git.test/projects/ACME/repos/shop";
        let ann = "acme.test/git/users/ann/repos/shop";
        check(
            "bitbucket_data_center",
            &[
                (
                    "git.test/projects/ACME/repos/shop/browse/apps/api?at=main",
                    shop,
                    "apps/api",
                ),
                (
                    "git.test/projects/ACME/repos/shop/apps/api",
                    shop,
                    "apps/api",
                ),
                ("ann@git.test/scm/ACME/shop.git", shop, ""),
                ("git.test/scm/ACME/shop.git/apps/api", shop, "apps/api"),
                (ann, ann, ""),
            ],
        );
    }

    #[test]
    fn a_wrong_address_is_refused_without_showing_it() {
        for wrong in [
            "hidden",
            "http://github.com/acme/hidden",
            "git@github.com:acme/hidden.git",
            "https://github.com/hidden",
            "https://gitlab.com/hidden",
            "https://gitlab.com/hidden/-/apps",
            "https://git.test/-/hidden",
            "https://",
            "=https://github.com/acme/hidden",
            "Shop https://github.com/acme/hidden",
            "https://github.com/acme/shop,hidden",
            "https://github.com/acme/hidden/tree/release/1.4/apps/api",
            "https://github.com/acme/hidden/blob/main/README.md",
            "https://gitlab.com/acme/hidden/-/tree/release/1.4/apps/api",
            "https://gitlab.com/acme/hidden/-/blob/main/README.md",
        ] {
            let error = told(wrong).err().expect(wrong);
            let error = format!("{error:#}");
            assert!(error.starts_with("VEILLE_REPOSITORY: "), "{error}");
            assert!(!error.contains("hidden"), "{error}");
        }
    }
}
