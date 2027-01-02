# Changelog

## [0.9.0](https://github.com/fouteox/veille/compare/v0.8.0...v0.9.0) (2027-01-02)


### Features

* erase a user from their trace ([#126](https://github.com/fouteox/veille/issues/126)) ([e28709c](https://github.com/fouteox/veille/commit/e28709cff5fdd9f282d6bd447d5fb2b439dd75bf))
* erase an issue and everything it left ([#122](https://github.com/fouteox/veille/issues/122)) ([b14e88d](https://github.com/fouteox/veille/commit/b14e88d22581d394f1f191ea70a171d9da333485))


### Bug Fixes

* names kept too long, last traces, long runs and searches of many words ([#124](https://github.com/fouteox/veille/issues/124)) ([f26a5db](https://github.com/fouteox/veille/commit/f26a5db599da120d294da9fafcc20132c3995b3f))
* **server:** never give the number of a removed issue or application again ([#123](https://github.com/fouteox/veille/issues/123)) ([a8ad439](https://github.com/fouteox/veille/commit/a8ad439851979866bd50c3228c0f5ed293d0e359))
* **server:** show a trace while one of its errors is erased ([#127](https://github.com/fouteox/veille/issues/127)) ([88548f0](https://github.com/fouteox/veille/commit/88548f032430f11f99e51e4310ca505282e71966))

## [0.8.0](https://github.com/fouteox/veille/compare/v0.7.1...v0.8.0) (2027-01-02)


### ⚠ BREAKING CHANGES

* in Go and Rust, what an email, sign-in or AI service answers is no longer shown after its status, as in `Resend rejected the email with HTTP 422`.
* in Go and Rust, the open issues of workflows come back once, as new, under the name of their workflow. Resolve the former ones.
* scheduled tasks that run the same command at different times now have their schedule in their name. Their history stays under the former name, and their issues start again under the new one. Resolve the former ones.

### Features

* add their schedule to the scheduled tasks that have the same name ([#112](https://github.com/fouteox/veille/issues/112)) ([9d9f0ff](https://github.com/fouteox/veille/commit/9d9f0ff8d2481179feb562d5c5653841c69df486))
* **dashboard:** name the columns after what they hold, and link a trace to its code ([#107](https://github.com/fouteox/veille/issues/107)) ([a4143f9](https://github.com/fouteox/veille/commit/a4143f96437a05eaf5f1734dd6f27c9b99f6e267))
* keep the names of classes, tables and columns in the message of an error ([#109](https://github.com/fouteox/veille/issues/109)) ([94b347c](https://github.com/fouteox/veille/commit/94b347cd4ffb42ffeebb4cbb45ab5f54f0fca77d))
* name the jobs of Laravel for Go and Rust that advance a workflow after it ([#114](https://github.com/fouteox/veille/issues/114)) ([b29d618](https://github.com/fouteox/veille/commit/b29d61872a9d248bd9a189d27b663e7e357b4699))
* show the data of the log on the page of an error ([#115](https://github.com/fouteox/veille/issues/115)) ([8a03ff7](https://github.com/fouteox/veille/commit/8a03ff7cdc31605ac41cdd6732c660302a1dd67c))


### Bug Fixes

* **chart:** give Veille its token under any service account, and update the development tools ([#102](https://github.com/fouteox/veille/issues/102)) ([dc43d7f](https://github.com/fouteox/veille/commit/dc43d7f451a710da125ac459bfa76a9dce3ec73a))
* **dashboard:** keep what is typed in the log, and find French words on the site ([#104](https://github.com/fouteox/veille/issues/104)) ([bd87882](https://github.com/fouteox/veille/commit/bd87882760fd05612ec19cd374b126813956b556))
* keep a full stream to Veille instead of opening another ([#110](https://github.com/fouteox/veille/issues/110)) ([2b3a251](https://github.com/fouteox/veille/commit/2b3a2511f931c5c7912a4f8ef00e2cd36346c7e3))
* recognize more names and forms of private values ([#117](https://github.com/fouteox/veille/issues/117)) ([bc42b2e](https://github.com/fouteox/veille/commit/bc42b2e7204aefaa7994f588d97f41fe51839703))
* record the late errors of Go and the debug spans of Rust, and read dotted names in SQLite ([#101](https://github.com/fouteox/veille/issues/101)) ([c08822b](https://github.com/fouteox/veille/commit/c08822b829afac85c9e2e4188d8d1c29e48b025d))
* **server:** compare a choice with the errors of the same second ([#93](https://github.com/fouteox/veille/issues/93)) ([13489dd](https://github.com/fouteox/veille/commit/13489ddae9b725bbe92d8db694ad375a07da32df))
* **server:** one application that cannot be written keeps its losses to itself ([#118](https://github.com/fouteox/veille/issues/118)) ([3ccc55f](https://github.com/fouteox/veille/commit/3ccc55fb2ac1bc709df6514db047154d59e683a0))
* **symfony:** keep the data out of the cache, and record what Symfony 7.4 hid ([#103](https://github.com/fouteox/veille/issues/103)) ([f7aacbc](https://github.com/fouteox/veille/commit/f7aacbc29a5a2aeefdc32d0ef1fd4f0ce5f1fa49))

## [0.7.1](https://github.com/fouteox/veille/compare/v0.7.0...v0.7.1) (2026-12-31)


### Bug Fixes

* **php:** run the commands of an application with Laravel 13.50 ([53bf13e](https://github.com/fouteox/veille/commit/53bf13e6695ed0cacdc8817bf7e7c6fbe7cff499))
* **server:** a refused alert no longer holds back the others ([#91](https://github.com/fouteox/veille/issues/91)) ([53bf13e](https://github.com/fouteox/veille/commit/53bf13e6695ed0cacdc8817bf7e7c6fbe7cff499))

## [0.7.0](https://github.com/fouteox/veille/compare/v0.6.0...v0.7.0) (2026-12-27)


### Features

* monitor Symfony applications ([#86](https://github.com/fouteox/veille/issues/86)) ([185770b](https://github.com/fouteox/veille/commit/185770b58c0bbc3e08b13ee99c0a43e223d2bc4d))
* monitor the messages, scheduled tasks and outgoing requests of Symfony ([#87](https://github.com/fouteox/veille/issues/87)) ([9747565](https://github.com/fouteox/veille/commit/9747565f313162d392c43e78ca3076b22d667bac))


### Bug Fixes

* **rust:** accept Laravel for Rust 0.6 and 0.7, and complete the documentation for Symfony ([#88](https://github.com/fouteox/veille/issues/88)) ([e348d0a](https://github.com/fouteox/veille/commit/e348d0ab21de7f63d46ca08bbc6208f6919fd999))
* **site:** open the demo in the language of the page that leads to it ([#82](https://github.com/fouteox/veille/issues/82)) ([198d585](https://github.com/fouteox/veille/commit/198d5858a9daabdae1ab92bb68f1d771aeab2e1b))

## [0.6.0](https://github.com/fouteox/veille/compare/v0.5.0...v0.6.0) (2026-12-26)


### ⚠ BREAKING CHANGES

* in Go and Rust, an error that `LOG_LEVEL` leaves out is still an issue, but it is no longer among the lines of the log before an error.
* update Veille, then its relays, then the packages, and only then turn `VEILLE_LOGS` on. It is off by default. An older Veille refuses everything that a newer relay sends with the lines of the log, errors included. The data of 0.5 is kept, and 0.5 can still open it, without these lines.
* Veille no longer starts with a GitLab address that holds a branch, such as `VEILLE_REPOSITORY=https://gitlab.com/acme/shop/-/tree/main/api`, whose links were wrong. Write `https://gitlab.com/acme/shop/-/api`.

### Features

* keep and search the whole log, with `VEILLE_LOGS=true` ([#78](https://github.com/fouteox/veille/issues/78)) ([4f73476](https://github.com/fouteox/veille/commit/4f734768aaabcbc4fb9abb01fd4feee12421fb4c))
* link to the code on GitLab and Bitbucket, and open an issue already filled in on GitLab ([#69](https://github.com/fouteox/veille/issues/69)) ([f3df966](https://github.com/fouteox/veille/commit/f3df9668c4aa8e15beecc2921664590e10a0b1bc))
* send the whole log from Laravel for Go and Laravel for Rust ([#80](https://github.com/fouteox/veille/issues/80)) ([583355e](https://github.com/fouteox/veille/commit/583355e27bfc06a4a92eec9c17da5ac4fb7bbca0))
* **site:** add an online demo of the dashboard ([#70](https://github.com/fouteox/veille/issues/70)) ([e077bda](https://github.com/fouteox/veille/commit/e077bda7f9e1dd1f28da65d3f634574204abb3ca))


### Bug Fixes

* keep room for the errors when the whole log is long ([#81](https://github.com/fouteox/veille/issues/81)) ([db6c45f](https://github.com/fouteox/veille/commit/db6c45f65c701b55f277014365a419140888b2db))

## [0.5.0](https://github.com/fouteox/veille/compare/v0.4.0...v0.5.0) (2026-12-25)


### ⚠ BREAKING CHANGES

* behind the certificate of a company, `php artisan veille` needs the path of this certificate in the `verify` option of the HTTP client of Laravel. Turning the check off no longer works.
* **chart:** in the chart, a value of `settings` where each `$` was doubled must now have it once.
* some issues come back once, as new: in PHP, those of a lack of memory or of time, now one for each route, job or command; in Rust, the logged errors, now one for each function. Resolve the former ones.
* the data of 0.4 is kept, but once updated, an older Veille can no longer open it: [back it up](https://veille.fadogen.app/docs/maintenance/#back-up) first. Then update Veille, its relays and the packages, in this order: an older Veille refuses what a newer relay sends, and these events are lost.

### Features

* open the issue of a trace, an error or a repeated query in one click, and list every issue ([#73](https://github.com/fouteox/veille/issues/73)) ([4cc109c](https://github.com/fouteox/veille/commit/4cc109c0593177bfaa26e0dbcbd79854ab2d3a00))
* resolve an issue at the next deployment ([#72](https://github.com/fouteox/veille/issues/72)) ([5746aaf](https://github.com/fouteox/veille/commit/5746aaf103a320eee968001af0dd9a503d8eb703))
* show the last lines of the log before an error ([#66](https://github.com/fouteox/veille/issues/66)) ([258f963](https://github.com/fouteox/veille/commit/258f963bc600c2a77938cd0eea692019aa7df625))


### Bug Fixes

* **chart:** give the settings to Veille as they are written ([#75](https://github.com/fouteox/veille/issues/75)) ([5d16c97](https://github.com/fouteox/veille/commit/5d16c97d8db5339bc7c40d4f138ce4c9d244758f))
* check the certificate of the program that "php artisan veille" downloads, whatever the HTTP settings of the application ([#75](https://github.com/fouteox/veille/issues/75)) ([5d16c97](https://github.com/fouteox/veille/commit/5d16c97d8db5339bc7c40d4f138ce4c9d244758f))
* **dashboard:** write long durations in minutes and hours ([#75](https://github.com/fouteox/veille/issues/75)) ([5d16c97](https://github.com/fouteox/veille/commit/5d16c97d8db5339bc7c40d4f138ce4c9d244758f))
* name the version that an issue waits for, and mask what a long message cuts ([#76](https://github.com/fouteox/veille/issues/76)) ([6707a70](https://github.com/fouteox/veille/commit/6707a704423c02bd64c21504af6bfe6b8be408ba))
* separate by route what PHP runs out of, and by function what Rust logs ([#74](https://github.com/fouteox/veille/issues/74)) ([4f3c190](https://github.com/fouteox/veille/commit/4f3c1900fd9f45fe01d51907eac4d4defe693549))


### Performance Improvements

* **dashboard:** make the script a tenth smaller ([#71](https://github.com/fouteox/veille/issues/71)) ([68f50d1](https://github.com/fouteox/veille/commit/68f50d1ac0b5bd959cc2ea379c1f2311bdfbdc50))

## [0.4.0](https://github.com/fouteox/veille/compare/v0.3.1...v0.4.0) (2026-12-25)


### Features

* link each alert to its issue, and name vague errors by their message ([#48](https://github.com/fouteox/veille/issues/48)) ([5166471](https://github.com/fouteox/veille/commit/516647131c9ae436f28c3abb425aacd448dfabe1))
* open the faulty line on GitHub, and a new issue already filled in ([#51](https://github.com/fouteox/veille/issues/51)) ([ee0c92f](https://github.com/fouteox/veille/commit/ee0c92f67d48cac34eb577df80f6d27b30dd6709))
* tell a monitoring service that Veille works, so that it warns when Veille stops ([#50](https://github.com/fouteox/veille/issues/50)) ([e81bb02](https://github.com/fouteox/veille/commit/e81bb027aefb360efaad7f905b1426f35f476ac2))


### Bug Fixes

* **dashboard:** keep every screen readable with a finger, a keyboard and a screen reader ([#56](https://github.com/fouteox/veille/issues/56)) ([2dec733](https://github.com/fouteox/veille/commit/2dec733d29d417a7479f3f7878d8f31b10f0e596))
* **dashboard:** keep the actions in view in a narrow window, and go back to the list as it was ([#64](https://github.com/fouteox/veille/issues/64)) ([a7d1fa6](https://github.com/fouteox/veille/commit/a7d1fa6820a88d8d63b5ab43693a0a4be7be8fa5))
* give new settings to applications that published the configuration, and record late timeouts ([#55](https://github.com/fouteox/veille/issues/55)) ([dd49b05](https://github.com/fouteox/veille/commit/dd49b056f71a04bdc136b3c0bf1f71336bb430ba))
* record what the Go and Rust packages missed, and limit the memory of what waits ([#58](https://github.com/fouteox/veille/issues/58)) ([d24c69a](https://github.com/fouteox/veille/commit/d24c69a9503ca49c519e6e4b567f3a55232f4bc0))
* report startup and scheduler errors under their own name, and align masking in the PHP, Go and Rust packages ([#63](https://github.com/fouteox/veille/issues/63)) ([08f476d](https://github.com/fouteox/veille/commit/08f476dce172a0626f8b8c11d1e4d618665634bd))
* **server:** count what a full disk kept from being written, and use less memory with several applications ([#62](https://github.com/fouteox/veille/issues/62)) ([d14d00e](https://github.com/fouteox/veille/commit/d14d00efcc1069248e125af08166addabdcd698c))
* **server:** keep every application working when one file is damaged, and count each event once ([#60](https://github.com/fouteox/veille/issues/60)) ([2b25d29](https://github.com/fouteox/veille/commit/2b25d29f78067171bd13219ce867283d5b2dbbe6))
* **site:** say in both languages that a page is missing, and translate the search ([#57](https://github.com/fouteox/veille/issues/57)) ([151916e](https://github.com/fouteox/veille/commit/151916e58e22ae34420b269ff6207e229b6b6cea))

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
