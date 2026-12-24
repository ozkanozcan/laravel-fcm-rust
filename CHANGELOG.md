# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (0.x releases may change the API between minor versions).

## [0.1.4] - 2026-12-25

### Changed

- Accept Laravel Rust 0.5 as well as 0.1 to 0.4 (`laravel-rust = ">=0.1, <0.6"`). No code changes; the package builds
  and its tests pass on 0.5.

## [0.1.3] - 2026-12-18

### Changed

- The `laravel` feature now accepts Laravel Rust 0.4 as well as 0.1 to 0.3 (`laravel-rust = ">=0.1, <0.5"`). No
  code changes; the package builds and its tests pass on 0.4.

## [0.1.2] - 2026-12-09

### Changed

- The `laravel` feature now accepts Laravel Rust 0.3 as well as 0.1 and 0.2 (`laravel-rust = ">=0.1, <0.4"`). No
  code changes; the package builds and its tests pass on 0.3.

## [0.1.1] - 2026-12-05

### Changed

- The `laravel` feature now accepts Laravel Rust 0.2 as well as 0.1 (`laravel-rust = ">=0.1, <0.3"`). No code
  changes; the package builds and its tests pass on both lines.

## [0.1.0] - 2026-12-05

First release, a Rust counterpart of the PHP package `laravel-notification-channels/fcm`.

### Added

- `FcmClient`, a framework-independent client for the FCM HTTP v1 API (`POST /v1/projects/{project}/messages:send`):
  `send`, `validate` (`validate_only`), `send_multicast` (one request per token, bounded concurrency, per-token
  results) and `send_report`.
- Service account authentication without extra crypto crates: RS256 JWT bearer grant signed with `ring`, scope
  `https://www.googleapis.com/auth/firebase.messaging`, access token cached until 60 seconds before it expires.
  Credentials come from a file or inline JSON; the private key is redacted from `Debug` output.
- `FcmMessage` (`name`, `token`, `topic`, `condition`, `data`, `notification`, custom `android`, `apns`/`ios`,
  `webpush` and `fcm_options` sections, `custom`) and `FcmNotification` (`title`, `body`, `image`), with the PHP
  `array_filter` payload semantics.
- Typed errors: `ApiError` with the FCM `ErrorCode` (`UNREGISTERED`, `INVALID_ARGUMENT`, `QUOTA_EXCEEDED`,
  `UNAVAILABLE`, ...), `Retry-After`, `is_invalid_token()` and `is_retryable()`.
- `MulticastReport` and `SendReport` with `valid_tokens()` and `invalid_tokens()` for pruning dead tokens.
- `FcmManager` with named Firebase projects, selected per message with `using_project()`.
- Laravel Rust integration behind the `laravel` feature: `FcmServiceProvider`, the `fcm` config section
  (`FCM_*` variables, `FIREBASE_*` fallbacks, named projects via `FCM_PROJECTS`), the `Fcm` and `FcmTopic`
  notification channels, the `FcmNotificationFailed` event and the `fcm:test` command.
