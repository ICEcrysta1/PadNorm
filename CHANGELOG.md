# Changelog

本文件记录项目主要变更。

## [Unreleased]

### Added


### Breaking Changes


### Changed

- 测试代码从各模块内联的 `#[cfg(test)] mod tests` 抽离到 `tests/`，目录同 `src/` 一一对应、文件名加 `_test` 后缀，并经 `#[path]` 挂回所属模块

### Fixed
