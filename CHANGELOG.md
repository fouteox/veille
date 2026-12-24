# Changelog

## [0.3.1](https://github.com/fouteox/veille/compare/v0.3.0...v0.3.1) (2026-12-24)


### Bug Fixes

* **rust:** file a scheduled command that fails under one issue, not two ([#45](https://github.com/fouteox/veille/issues/45)) ([098cd96](https://github.com/fouteox/veille/commit/098cd96d70cdd010add5bfcd0a499dff92e96ffd))
* say errors instead of exceptions, which Go and Rust do not have ([#43](https://github.com/fouteox/veille/issues/43)) ([822a7b8](https://github.com/fouteox/veille/commit/822a7b8c92c371e1ebe0288bab6918e5f14c7ae4))
* stop giving PHP advice to applications in Go and Rust ([#41](https://github.com/fouteox/veille/issues/41)) ([72f59d8](https://github.com/fouteox/veille/commit/72f59d851f16e4fc5b63eff72f5b02d6bc7405f5))

## [0.3.0](https://github.com/fouteox/veille/compare/v0.2.0...v0.3.0) (2026-12-23)


### ⚠ BREAKING CHANGES

* the data of 0.2 is kept, but once updated, an older Veille can no longer open it: back it up first. Update Veille, then its relays, then the packages.

### Features

* accept a token for the assistants chosen in advance ([#37](https://github.com/fouteox/veille/issues/37)) ([b1c54de](https://github.com/fouteox/veille/commit/b1c54ded990ff4b69b821984c5a431e0d8d87695))
* **dashboard:** choose the application to look at ([#29](https://github.com/fouteox/veille/issues/29)) ([6340e83](https://github.com/fouteox/veille/commit/6340e83fee39f4f0e5e550b32c9d9d2f13530174))
* keep the events of several applications apart ([#26](https://github.com/fouteox/veille/issues/26)) ([b14682a](https://github.com/fouteox/veille/commit/b14682a7ba9d520d2549c6694338ce8417a587e8))
* let coding assistants read the issues, traces and slow queries ([#35](https://github.com/fouteox/veille/issues/35)) ([dcb2fb8](https://github.com/fouteox/veille/commit/dcb2fb845ee5513184495421fae1a16f724f407c))
* monitor several applications with one Veille ([#31](https://github.com/fouteox/veille/issues/31)) ([83bfd94](https://github.com/fouteox/veille/commit/83bfd94b49fcd6db2122a5fb341d0562d6858f75))


### Bug Fixes

* keep the proxy in front of the site from changing its pages ([#30](https://github.com/fouteox/veille/issues/30)) ([243d3ef](https://github.com/fouteox/veille/commit/243d3effbfd71626983a73860b7861cd0e7c9135))

## [0.2.0](https://github.com/fouteox/veille/compare/v0.1.0...v0.2.0) (2026-12-23)


### Features

* follow the applications of Laravel for Rust ([#16](https://github.com/fouteox/veille/issues/16)) ([7a433c4](https://github.com/fouteox/veille/commit/7a433c4776e10bc4e920986034d2264b92ee37f9))
* **go:** follow the applications of Laravel for Go ([#9](https://github.com/fouteox/veille/issues/9)) ([5a685e9](https://github.com/fouteox/veille/commit/5a685e9d462a919fc98b28b778e0f6c1c611bf80))
* let the owner choose the keys of the relays ([#15](https://github.com/fouteox/veille/issues/15)) ([c4a8fde](https://github.com/fouteox/veille/commit/c4a8fded14d2bd4d380e3591dc96efc1ef6a00be))
* run without any right in Kubernetes ([#10](https://github.com/fouteox/veille/issues/10)) ([39d04eb](https://github.com/fouteox/veille/commit/39d04eb73fb064a1014ad41e52d6e9cba3d8c28f))


### Bug Fixes

* require Laravel 13.17, where a package can add its command to "composer dev" ([#23](https://github.com/fouteox/veille/issues/23)) ([01faff5](https://github.com/fouteox/veille/commit/01faff59f2ddd15dc29f2ea110a2bcd5af3806fa))

## 0.1.0 (2026-12-23)


### Features

* monitor Laravel applications with a single program ([109cc96](https://github.com/fouteox/veille/commit/109cc961af7a5a12ecf103cb19c18e1589f3162f))


### Bug Fixes

* **dashboard:** translate the name of the requests without a route ([#3](https://github.com/fouteox/veille/issues/3)) ([a958f78](https://github.com/fouteox/veille/commit/a958f78f996ad92098ae142c8b90556a460caa8c))


### Performance Improvements

* **dashboard:** open the first screen sooner ([#2](https://github.com/fouteox/veille/issues/2)) ([051068f](https://github.com/fouteox/veille/commit/051068fbc1ba2d7637ca852cda2830273f0f6172))
