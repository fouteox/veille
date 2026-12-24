//! Where the code of each application is, for the links of the dashboard to GitHub.
use crate::{
    cli::Settings,
    storage::{Application, FIRST},
};
use anyhow::{Context, Result};
use reqwest::Url;
use secrecy::ExposeSecret;

const SCHEME: &str = "https://";

#[derive(Default)]
pub struct Repositories(Vec<Repository>);

struct Repository {
    /// Empty for the first application, whatever its name.
    application: String,
    address: String,
}

impl Repositories {
    pub fn new(settings: &Settings) -> Result<Self> {
        let Some(list) = &settings.repository else {
            return Ok(Self::default());
        };
        // An address copied from Git may hold a token: the error does not show it.
        parse(list.expose_secret()).map(Self).context(
            "VEILLE_REPOSITORY: expected an address such as https://github.com/acme/shop, or a list such as \
             Shop=https://github.com/acme/shop,Blog=https://github.com/acme/blog",
        )
    }

    /// Empty when nobody told. An address without a name never serves another application than the first one: it would
    /// lead to the wrong code, and its issues to the wrong readers.
    pub fn of(&self, application: &Application) -> &str {
        let find = |name: &str| self.0.iter().find(|known| known.application == name);
        let named = Some(&*application.name).filter(|name| !name.is_empty());
        let unnamed = (application.id == FIRST).then_some("");
        let found = named.and_then(find).or_else(|| unnamed.and_then(find));
        found.map_or("", |known| &known.address)
    }
}

/// A name may hold any character, and an address holds no comma.
fn parse(mut list: &str) -> Option<Vec<Repository>> {
    let mut repositories = Vec::new();
    while !list.trim().is_empty() {
        let (name, rest) = list.split_once(SCHEME)?;
        let (path, rest) = rest.split_once(',').unwrap_or((rest, ""));
        let name = name.trim();
        let application = match name.strip_suffix('=') {
            Some(name) => Some(name.trim()).filter(|name| !name.is_empty())?,
            None => Some(name).filter(|name| name.is_empty())?,
        };
        repositories.push(Repository {
            application: application.to_owned(),
            address: normalize(path)?,
        });
        list = rest;
    }
    Some(repositories)
}

/// The repository, then the folder of the application when it is not at the root, as in
/// `https://github.com/acme/shop/apps/api`.
fn normalize(path: &str) -> Option<String> {
    let address = Url::parse(&format!("{SCHEME}{}", path.trim())).ok()?;
    let segments = address.path_segments()?.filter(|part| !part.is_empty());
    let segments: Vec<_> = segments.collect();
    let [owner, name, folder @ ..] = &*segments else {
        return None;
    };
    // The address that a browser shows in a folder also names a branch.
    let folder = match folder {
        ["tree", _branch, folder @ ..] => folder,
        folder => folder,
    };
    let name = name.strip_suffix(".git").unwrap_or(name);
    // Without the user and the password.
    let origin = address.origin().ascii_serialization();
    Some([&[&*origin, *owner, name], folder].concat().join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let one = told("https://github.com/acme/shop").unwrap();
        assert_eq!(
            one.of(&application(1, "Shop")),
            "https://github.com/acme/shop"
        );
        assert_eq!(one.of(&application(1, "")), "https://github.com/acme/shop");
        // Not the code of the first one.
        assert_eq!(one.of(&application(2, "Blog")), "");

        let several = "Shop, A=B=https://github.com/acme/shop, Blog = https://git.test/acme/blog,";
        let several = told(several).unwrap();
        assert_eq!(
            several.of(&application(1, "Shop, A=B")),
            "https://github.com/acme/shop"
        );
        assert_eq!(
            several.of(&application(2, "Blog")),
            "https://git.test/acme/blog"
        );
        assert_eq!(several.of(&application(1, "Other")), "");
        assert_eq!(several.of(&application(1, "")), "");

        let none = Repositories::new(&Settings::from_args(&[])).unwrap();
        assert_eq!(none.of(&application(1, "")), "");
    }

    #[test]
    fn an_address_is_understood_as_people_copy_it() {
        for (copied, address) in [
            (
                "https://github.com/acme/shop/",
                "https://github.com/acme/shop",
            ),
            (
                "https://github.com/acme/shop.git",
                "https://github.com/acme/shop",
            ),
            (
                "https://me:secret@github.com/acme/shop?tab=readme#top",
                "https://github.com/acme/shop",
            ),
            (
                "https://github.com/acme/shop/apps/api",
                "https://github.com/acme/shop/apps/api",
            ),
            (
                "https://github.com/acme/shop/tree/main/apps/api",
                "https://github.com/acme/shop/apps/api",
            ),
            (
                "https://github.com/acme/shop/tree/main",
                "https://github.com/acme/shop",
            ),
        ] {
            assert_eq!(
                told(copied).unwrap().of(&application(1, "")),
                address,
                "{copied}"
            );
        }
    }

    #[test]
    fn a_wrong_address_is_refused_without_showing_it() {
        for wrong in [
            "hidden",
            "http://github.com/acme/hidden",
            "git@github.com:acme/hidden.git",
            "https://github.com/hidden",
            "https://",
            "=https://github.com/acme/hidden",
            "Shop https://github.com/acme/hidden",
            "https://github.com/acme/shop,hidden",
        ] {
            let error = told(wrong).err().expect(wrong);
            let error = format!("{error:#}");
            assert!(error.starts_with("VEILLE_REPOSITORY: "), "{error}");
            assert!(!error.contains("hidden"), "{error}");
        }
    }
}
