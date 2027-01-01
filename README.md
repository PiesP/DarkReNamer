# DarkReNamer

[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md)

DarkReNamer is an unofficial Rust port and GitHub fork
of [DarkNamer](https://github.com/nanpuhaha/DarkNamer). It targets DarkNamer
08.02.10 transformation and command semantics, but uses its own safety model
and interface. It is not an official release by `darkwalker`, Seo Jang-won, or
the upstream repository maintainer.

The native Windows interface embeds Korean, English, and Japanese in one
executable. Choose **View > Language · next startup** to select a language.
For the languages included in a downloaded release, check its release notes;
see [language selection](docs/USER-GUIDE.md#language) for startup and settings behavior.

## Download

Download from [GitHub Releases](https://github.com/PiesP/DarkReNamer/releases).
For releases using the new package layout, choose the single recommended
`DarkReNamer-windows-x64.zip`, check it against `SHA256SUMS.txt`, extract it,
and run `DarkReNamer.exe` normally without elevation. The support ZIP is for
debugging and release evidence; it is not needed to run the application.
Published v0.1.9 retains its original separate assets, including the raw EXE.
Current builds are unsigned; read the
[distribution policy](DISTRIBUTION.md#current-unsigned-handoff) for provenance
verification before use.

Regular releases are intended for general use within the supported scope;
prereleases are labeled separately. Both use the documented automated
validation, with regular releases requiring VM-Automated v2. See
[release channels and approval](DISTRIBUTION.md#release-channels-and-approval)
for the publication contract and remaining limitations.

Source is maintained in the
[DarkReNamer repository](https://github.com/PiesP/DarkReNamer). To build it
yourself, follow the [development guide](DEVELOPMENT.md).

## Supported environment

DarkReNamer officially supports Windows 11 and later on x64. Windows 10 may run
the application, but is not tested or officially supported.

The v0.1 filesystem scope is a non-elevated process working on local NTFS in
case-insensitive directories without reparse-point traversal. DarkReNamer
supports:

| Operation | Supported scope |
| --- | --- |
| Rename files and directories | Within the same parent directory |
| Move files | Regular files only, to an existing directory on the same local NTFS volume |

Network and device paths, filesystems other than NTFS, case-sensitive
directories, elevated execution, reparse traversal, cross-volume moves,
directory moves, destination-directory creation, replacement, and folder
merging are unsupported. The runtime checks this boundary and fails closed.

## Quick start

1. Start `DarkReNamer.exe` normally, without administrator elevation.
2. Select **파일 추가...** (Add files) and choose entries in the supported scope.
3. Choose a transformation and review every proposed name and Status value. For
   a blocked row, open **보기 > 선택 항목 진단...** (View > Selected item
   diagnostics).
4. Choose **변경 적용** (Apply), review the freshly validated plan, and confirm.
   Cancelling the confirmation leaves the files unchanged.

To move regular files within the supported scope, first use **편집 > 대상 폴더 >
모든 파일의 대상 폴더 지정...** (Edit > Target folder > Set the target folder
for all files).

## Safety and recovery

- Safe v2 rechecks entry and parent identities before execution, records durable
  intent before mutation, and performs no-replace operations. Existing
  destinations are never overwritten.
- The preview describes the current proposal. It does not validate the live
  filesystem or authorize a change until Apply performs its checks.
- **편집 > 변경 후 이름 초기화** resets proposed names. It does not undo changes
  already made on disk. Resetting a target folder also changes only the proposal.
- If an operation is interrupted or journal state is uncertain, DarkReNamer can
  lock further Apply operations. Keep the journal evidence and follow the
  startup recovery window; do not try to bypass the lock by moving or deleting
  journal files.

The complete mutation and recovery contract is in the
[safety model](SAFETY.md). Detailed appearance, settings, diagnostics, and
recovery directions are in the [user guide](docs/USER-GUIDE.md).

### Use a separate recovery folder

By default DarkReNamer uses `%LOCALAPPDATA%\DarkReNamer\journal`. To opt in
to `%USERPROFILE%\.DarkReNamer\journal`, close all instances, check that
the original location has no pending recovery, then run once from the
extracted folder in a normal PowerShell window:

```powershell
$env:DARKRENAMER_STORAGE = 'profile'
try { Start-Process .\DarkReNamer.exe -Wait }
finally { Remove-Item Env:DARKRENAMER_STORAGE }
```

After a successful switch, open the executable normally. Preferences start
fresh under `%USERPROFILE%\.DarkReNamer`. Keep **both** folders, including
both `runtime.lock` and `peer.id` files. Do not redirect the Windows environment
paths, downgrade, or copy or delete recovery files. There is no automatic
migration or switch back. Resolve pending recovery in the original location
before opting in. If an ancestor permission check fails, this option requires
the existing private app folders and original lock, and both journal slots
must be empty. If state is missing, suspect, or conflicting, preserve it and
consult the [safety model](SAFETY.md) before proceeding.

## Validation limits

Release validation is defined by the
[VM-Automated contract](SAFETY.md#vm-automated-release-validation), which binds
automated source checks and a fixed Windows VM profile to the exact candidate
executable. The policy does not show that any particular campaign has passed,
and this README makes no VM campaign pass claim.

VM-Automated v2 checks observed product safety, required environment and owned
resource cleanup. It does not guarantee whole-session OS process stasis.
It does not cover physical-device performance, physical power
loss, VM reset or storage faults, human visual or comprehensive assistive
technology acceptance, or actual IME and Explorer drag-and-drop interaction.
It also does not establish manually verified runtime parity with DarkNamer.
Historical manual and physical acceptance requirements are retained separately
in [Windows acceptance history](docs/history/WINDOWS-ACCEPTANCE.md).

## Documentation

- [User guide](docs/USER-GUIDE.md): appearance, local settings, diagnostics,
  proposal reset, and recovery.
- [Safety model](SAFETY.md): filesystem authority, journal, cancellation, and
  current release-validation contract.
- [Distribution policy](DISTRIBUTION.md): unsigned artifacts, checksums,
  provenance, packaging, and release promotion.
- [Development guide](DEVELOPMENT.md): toolchains, commands, tooling registry,
  native VM execution, and required gates.
- [Windows acceptance history](docs/history/WINDOWS-ACCEPTANCE.md): legacy
  manual, physical-media, and observer procedures.

## Attribution and license

DarkNamer was originally developed by
[`darkwalker`](https://blog.naver.com/darkwalk77). The upstream Git repository
carries `Copyright (c) 2018 Seo, Jang-won` under the MIT License. The Rust port
adds `Copyright (c) 2026-2027 PiesP` under the same terms.

See `LICENSE`, `THIRD_PARTY_NOTICES.md`, and the package-level notices for full
attribution and embedded-resource provenance. Report DarkReNamer bugs in this
repository rather than asking the original DarkNamer maintainers to support
this fork. Compatibility reports should state whether the same behavior occurs
in DarkNamer 08.02.10.

One maintainer develops this project with AI assistance. External pull requests
and patches are not accepted. Submit bug reports and feature requests through
[GitHub Issues](https://github.com/PiesP/DarkReNamer/issues).
