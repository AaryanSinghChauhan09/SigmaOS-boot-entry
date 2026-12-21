# Changelog

## Unreleased

### Added

- Add Default impl for BootEntry (clippy) (2026-12-07, `e531b3d`)
- Add persistent store and CLI over the component model (2026-12-06, `5287770`)

### Fixed

- --help prints usage to stdout and exits 0 (2026-12-15, `ee1db16`)

### Changed

- satisfy clippy -D warnings gate (2026-12-07, `5af5054`)
- Drop unused import (clippy) (2026-12-07, `a99b291`)
- Replace generated CRUD stub with real systemd-boot .conf entry manager (2026-12-07, `ca74fdd`)
- Update wiki: Standardize format with AAA pattern, principles, architecture (2026-11-22, `bbbc53d`)
