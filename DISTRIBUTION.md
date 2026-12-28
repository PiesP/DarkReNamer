# Distribution policy

DarkReNamer publishes Windows builds only from a version tag whose commit is the
current `master` and whose name exactly matches the Cargo workspace version. The
manual Portable prerelease candidate workflow packages and validates the
selected `master` commit, attests those exact files, and retains an immutable
Actions handoff artifact. It cannot create a tag or release. The separate
promotion workflow downloads that artifact by its immutable artifact ID and
creates a new GitHub release or prerelease without rebuilding it.

## Release channels and approval

A regular release is intended for general use within the documented support
and feature scope. Its quality decision uses the existing VM-Automated v2
profile and evidence bound to the exact source and candidate executable.
It does not expand the automated profile's guarantees. Supported use remains
Windows 11 or later on x64, without elevation, on supported local NTFS paths:
file and directory renames within one parent, and regular-file moves to an
existing folder on the same volume.

The next unused product version follows the new-release path below, with
`release_channel=release`. Prereleases remain available through
`release_channel=prerelease`. A regular release requires the
`vm-automated-v2-owned-resources` profile; v1 remains a historical prerelease
option. Both channels require the same five gates and exact identity checks.
Selecting a channel does not authorize publication or bypass validation.

Before creating the tag or dispatching promotion, obtain explicit maintainer
authorization for the version, source SHA, EXE SHA-256, candidate run/attempt,
immutable artifact ID and complete artifact ZIP SHA-256, campaign/profile,
hosted validation run/attempt and statement digest,
and chosen channel. Record the approval in an issue comment or the existing
handoff, including ignored or unexecuted tests and the documented limitations.
The regular-release decision accepts the current unsigned `NotSigned` policy.
Save Names / Save Paths create new files without replacing existing targets,
as described in [the safety model](SAFETY.md). This policy does not claim formal
memory soundness. Human Explorer/IME or visual/accessibility acceptance,
physical-media performance, physical power loss and VM reset/storage faults
remain outside this release guarantee, rather than additional mandatory gates.
New blocking defects or failed mandatory gates still prevent publication.

This policy authorizes preparation of future regular releases, not publication
of an unrecorded candidate. Each new source needs its own immutable candidate,
complete first-attempt campaign and hosted verification. Existing published
prereleases retain their original channel, tags, files and approval records;
changing their metadata into regular releases is not a supported promotion
path. In particular, prior evidence cannot be relabeled for a newer policy or
harness commit.

The `make_latest` workflow input is a separate explicit decision and defaults
to `false`. It may be `true` only for a regular release. Channel selection and
latest designation are distinct; neither changes the supported environment.
Regular-release status does not require a 1.0.0 version number; the tag must
still match the chosen Cargo workspace version exactly.

## Prepared 0.1.10 release notes

The single executable now embeds Korean, English and Japanese for app-owned UI.
Choose **View > Language · next startup** to save System or a manual language;
the change takes effect after a normal restart. System follows the first
supported Windows UI language and falls back to English. Windows-owned dialog
controls and technical OS/provider diagnostics may retain their own language.

Existing readable appearance or column preferences retain the legacy Korean
language when no language record exists; fresh installations use System.
When no readable legacy record establishes prior preferences, unreadable legacy
settings defer automatic migration. An unreadable or corrupt language record is
not overwritten during that run. Settings files
retain independent write authority. A failed language save leaves the last
acknowledged choice checked and reports that the new choice may not persist.
Language selection preserves the current proposals and recovery state and does
not add session restoration or change regional formatting or rename authority.

File/folder pickers preserve exact native UTF-16 results and distinguish failure
from cancellation. Drop admission reports excluded paths instead of silently
discarding them. Existing no-replacement rename, same-volume regular-file move,
journal and recovery boundaries remain unchanged.

The recommended user ZIP contains the executable and required notices and
instructions; the separate support ZIP contains symbols and audit materials.
Verify the finalized ZIPs with `SHA256SUMS.txt`. The canonical validation
statement is a separate fourth asset produced only after candidate qualification.
Published v0.1.9 and its eleven uploaded assets remain unchanged.

Supported use remains non-elevated Windows 11 or later on x64 and the documented
local NTFS paths. The executable remains intentionally unsigned (`NotSigned`).
Bundled languages and tooling changes do not establish smaller binaries,
faster startup, lower memory use or broader hardware/browser coverage. Human
Explorer/IME, comprehensive visual/accessibility, physical-storage performance
and power-loss guarantees remain outside the automated release claim.

Before upgrading, finish active work, close normally and retain a copy of the
previous executable and per-user settings. Replace the executable independently
of `%LOCALAPPDATA%\DarkReNamer`; no settings reset is required. To roll back,
close normally and restore the earlier verified executable. Preserve unfamiliar
settings and recovery journals; do not delete or edit them to bypass recovery.

Version 0.1.10 is a maintenance release within the existing v0.1 support and
filesystem contract. Preparation requires a new immutable candidate, the complete
same-source VM-Automated v2 campaign and independent hosted verification.
These notes do not assert completion of those gates or authorize publication.

## Historical 0.1.9 release notes

Native prompts retain their callback state until window destruction completes,
and failed prompt destruction no longer frees state that the window can still
use. Native initialization and cleanup remain balanced on failure paths.
Shell icon callbacks and drag-and-drop objects retain their thread and lifetime
ownership until their work has finished.

Rename execution retains its directory-handle ownership and no-replacement
behavior. Private-state security checks bound token and ACE SIDs and reject
invalid owner SIDs or ACLs before using them. Existing preferences remain
compatible; supported operations and mutation authorization are unchanged.

The native command rail reuses immutable command metadata, and prompts use
bounded scratch storage. The application icon is packaged as a build asset.
These changes do not establish measured startup, throughput, memory, or
binary-size improvements.

Maintenance tooling restores source-bound native and GUI validation, shares
verified PowerShell bootstraps and fixtures, and rejects incomplete dependency
audit output. The unsafe-policy scanner recognizes Rust lifetimes and exact
Rust whitespace without treating lexical counts as a soundness proof.

The executable remains intentionally unsigned (`NotSigned`). Preparation
requires a fresh immutable candidate, complete same-source VM-Automated v2
campaign, and hosted verification. It does not authorize publication or extend
the existing guarantees to human Explorer/IME or comprehensive accessibility
acceptance, physical-media performance, or power-loss durability.

## Historical 0.1.8 release notes

Confirmation details distinguish exact UTF-16 names, including control code
units, ambiguous whitespace and unpaired surrogates, so distinct selected names
do not collapse into the same displayed spelling. This changes diagnostic
presentation without changing names on disk or mutation authorization.

Supported native rename and recovery operations retain the confirmed parent
namespaces while their primitive runs. Parent protection ends when that primitive
returns; supported same-parent renames and same-volume regular-file moves remain
the documented scope.

Release tooling authenticates the original candidate and every handoff file,
pins downloaded tool bytes, and separates read-only building from fresh signing
and attestation authority. Candidate and private-evidence downloads, ZIP
extraction and PNG ingestion enforce bounded sizes before expansion. The
CycloneDX probe uses its maintained version command before generating the SBOM.

The executable remains intentionally unsigned (`NotSigned`). Existing preferences
remain compatible. These changes do not establish measured performance gains,
human Explorer/IME or visual/accessibility acceptance, physical-media performance,
or power-loss guarantees. Preparation is not publication approval; the complete
same-source VM-Automated v2 campaign and hosted evidence remain required.

## Historical 0.1.7 release notes

This patch clarifies that Reset Names resets proposed names in the list; it does
not undo changes already made on disk. Resetting target folders remains a
separate command. Selected proposal names remain readable in light, dark and
high-contrast themes, including when the list no longer has keyboard focus.
Existing preferences remain compatible and do not need to be reset.

The app's command, appearance, layout and preference code now uses smaller
modules with shared preview-row formatting and ListView update mechanics.
These changes preserve rename behavior, no-replacement mutation authority and
Cancel-default confirmation. They do not establish a new speed, startup,
memory, binary-size or native-paint performance improvement.

Release preparation binds the candidate build to its workflow event source,
retains source-bound metrics and provenance, and enforces private evidence
archive parents and object-bound cleanup. Scheduled and manual dependency
audits reject malformed scanner output. Shared tooling setup is consolidated
without changing the fixed candidate validation profile or its first-attempt
rules.

A Shell or import provider that never returns can keep close pending. The
executable remains intentionally unsigned (`NotSigned`); the supported
environment and automated-validation limitations below remain unchanged.
Preparation is not publication approval.

## Historical 0.1.6 development observations

Published v0.1.6 already includes [PR #45](https://github.com/PiesP/DarkReNamer/pull/45):
full refresh streams one additional complete owned row instead of retaining a
second complete formatted row list. All native column values, including hidden
columns, remain available. Native-count mismatch or partial update failure
retains the explicit authoritative rebuild fallback and Apply blocking when
synchronization cannot be restored. Icon scheduling and file-mutation authority
are unchanged. Optional timestamp reuse was not selected.

In the [previously recorded prepared-VM comparison](https://github.com/PiesP/DarkReNamer/issues/31#issuecomment-5984364932),
the selected 10,000-row workload's median sampled peak Private Bytes decreased
by about 5.77 MiB (11.12%); whole-run sampled peak reduction was about 1.01 MiB.
The 10,000-row elapsed median increased by 3.09% within the predeclared local
adoption screen. These are historical development observations from two runs
per product with 200-ms resource sampling; the workload was four 2,250-row
additions after 1,000 rows. They are not a fresh benchmark of the packaged
candidate or a comparison against published v0.1.5's exact executable.
No general speed improvement is claimed.

The [async-worker normal comparison remains deferred, not verified](https://github.com/PiesP/DarkReNamer/issues/32#issuecomment-5980518916).
A Shell or import provider that never returns can keep close pending; the
executable remains intentionally unsigned (`NotSigned`). Preparation is not
publication approval: every new candidate and evidence tuple still requires
the existing validation and separate authorization. Historical v0.1.5 excluded
this optimization and remains unchanged.

## Current unsigned handoff

The current executable is intentionally Authenticode `NotSigned`. The packaging
workflow fails if that status changes without an explicit policy update. Future
releases prepared under this source publish four uploaded assets:

- `DarkReNamer-windows-x64.zip` is the recommended download. It contains the
  single executable, license, attribution and generated dependency-license
  materials, concise `RUN.txt` instructions, and `release-handoff.json` with
  the source SHA, candidate run/attempt, and executable SHA-256.
- `DarkReNamer-support-windows-x64.zip` contains the zipped PDB, CycloneDX
  SBOM, handoff, metrics, and distribution policy for diagnosis and audit.
- `SHA256SUMS.txt` covers the finalized two candidate ZIPs only.
- `validation-statement.json` is the separately produced canonical
  VM-Automated verdict. Its hosted validation attestation is verified before
  promotion; it cannot be included in the earlier candidate checksum file.

GitHub also shows two automatic source archives. They contain source, not the
Windows application. Published v0.1.9 retains its original eleven uploaded
assets and source archives; this layout does not relabel or replace them.

`DarkReNamer.exe` is the only runnable product file and requires no adjacent
configuration file. “Portable” means an installer-free executable; it does not
make preferences self-contained with the download. UI preferences remain in the
current user's `%LOCALAPPDATA%\DarkReNamer` directory, while the executable can
be replaced or moved independently.

Every successful packaging run also retains the complete 13-file Actions
handoff, including the raw EXE, PDB, SBOM, notices, metadata, both public ZIPs,
and candidate checksums. The `release-handoff.json` schema version 2 and fixed
`portable-windows-x64-v1` marker reject historical handoffs from this path.
The handoff validator checks the exact file layout, bounded public ZIP member
sets and extracted bytes against the raw handoff and source instructions,
symbol archive contents, SBOM format, checksums, unsigned Authenticode status,
provenance and metrics shape, source and toolchain bindings, recorded artifact
sizes, Cargo lockfile package count, executable bytes, and byte-identical copies
of the repository license and policy files. `THIRD_PARTY_LICENSES.html` is
generated from the locked x86-64 Windows dependency graph with build
dependencies included and development-only dependencies excluded. The metrics
are information only; the workflow does not apply release size or
dependency-count thresholds.

The candidate build compiles the standalone measurement verifier from the
checked-out Rust sources with the selected compiler in a fresh temporary
directory. It checks the x64 PE32+ sections and RSDS record, MSF 7.00 PDB
directory and Info stream, and matching GUID and age. The symbol ZIP must
contain exactly one root `DarkReNamer.pdb`. The build compares the actual
expanded bytes with the PDB and checks CRC32. A local ZIP64 length reservation
is accepted only with matching small central sizes. The public package and
handoff ZIP rules are unchanged.

The writer compares the complete measurement JSON with a second reading by
the independent PowerShell parser before generating package metadata.
Both paths use a bounded raw decoder for compressed symbols so that a false
declared length cannot conceal an extra byte. The handoff, attestation,
promotion and VM validators retain the compiler-free reader and its SHA-256
checks. Neither the verifier executable nor its temporary receipts enter the
handoff. Never execute a validator supplied by a candidate archive.

The candidate workflow also uploads a separate information-only footprint detail
for 90 days. It records the measured PE section raw and virtual bytes, EXE/PDB/
symbols ZIP hashes and lengths, source SHA, run/attempt, Rust/LLVM identity,
release-profile source and flag-override digests. Available Windows tool and
runner versions are recorded; unavailable identities are `null`. This detail is
not part of the authenticated handoff or the public release asset list. The
candidate job summary retains the section table and EXE identity. For a size
comparison, select one preceding candidate by its run/attempt and verify its
source, executable hash, target, toolchain, profile and inputs before calculating
a delta. If an older artifact lacks the detail or build conditions differ, record
the missing fields and treat the interval as descriptive, not a causal saving.

Verify the downloaded user ZIP against `SHA256SUMS.txt` before extracting and
running the executable. Inspect its `release-handoff.json` to identify the
source and executable digests. Verify original candidate provenance against the
repository, signer workflow, pinned master ref, and exact source digest:

```text
gh attestation verify DarkReNamer-windows-x64.zip \
  --repo PiesP/DarkReNamer \
  --signer-workflow PiesP/DarkReNamer/.github/workflows/release.yaml \
  --source-ref refs/heads/master \
  --source-digest <release-handoff source_sha> \
  --deny-self-hosted-runners
```

The authenticated original handoff also retains a separate raw EXE subject and
the complete Actions artifact ID/ZIP digest; neither is the user ZIP digest.
Repository-only verification is not the release policy because another ref or
workflow can produce a different attestation. A valid checksum or strict
attestation identifies the produced bytes; it does not replace Authenticode
publisher identity.

## Publish-free packaging validation

Run the Portable prerelease candidate workflow manually on `master` to exercise
the Windows test, build, SBOM, packaging, handoff-validation, and attestation
path without publishing a release. Inspect the retained artifact and its Actions
summary before creating a release tag. The summary identifies the immutable
artifact ID, run ID, and run attempt required by the promotion workflow;
`release-handoff.json` identifies the source and executable digest.

The build job has only read access to repository contents. It uploads one
immutable artifact after finalizing and validating the handoff. A fresh hosted
job holds attestation authority, checks the exact successful build's artifact
ID, approved ZIP digest, source and run/attempt name, and downloads those same
bytes. It treats the candidate as data, validates it using the checked-out
source, and attests the unchanged files and executable SBOM. It does not install
Cargo tools, execute candidate code, rebuild files, or upload another handoff.
A failed or skipped signing job cannot produce a successful candidate run.

Candidate extraction preflights the fixed 13 flat ASCII files before opening a
decompressor. Compressed bytes and total expanded bytes are each limited to
512 MiB, one member to 256 MiB, and central-directory bytes to 32 KiB. Names
are at most 64 bytes; member extra fields/comments and the archive comment are
at most 1024 bytes each. ZIP64, encryption, unsupported compression, links,
directories, collisions and incomplete layouts fail closed. Extraction counts
actual output using a 64 KiB buffer and a 300-second deadline, refuses existing
destinations, and leaves failed partial files only in the new task directory.
The two public ZIPs use the same bounded extractor with their own fixed member
lists. The user ZIP runs without the support ZIP or an adjacent configuration
file. Existing metadata/digest, complete handoff and attestation checks remain
required. The public upload list has one source owner in
`scripts/validate-release-publication.py`; its three candidate assets and the
later hosted statement are read back byte-for-byte after publication.

Candidate builds use `config/release-tool-integrity.json` to approve the official
Windows Rust components and Cargo utility archives by SHA-256 before extraction,
installation or version probes. Rust's version and component owners remain
`rust-toolchain.toml`; the reviewed record owns scanner versions and Windows
artifact identities, as described in the
[dependency-scanner policy](DEVELOPMENT.md#why-both-rust-dependency-scanners-remain).
The installer assembles the verified components as data and links the
release-only `darkrenamer-release` toolchain using the hosted image's rustup.
Product registry source packages retain the reviewed `Cargo.lock` checksums.
The installer builds `cargo-audit` from its verified source archive using
`cargo build --locked` and the separately pinned scanner lock. The other
Cargo utilities come from verified binary archives. See the
[scanner build audit](DEVELOPMENT.md#audit-the-scanner-build-separately).

The hosted Windows image, its PowerShell, Git, rustup, Windows SDK and MSVC
tools, and the pinned Actions runtime remain bootstrap trust anchors. Digest
approval constrains selected upstream bytes; it does not establish that compiler
output is harmless or defeat a compromised trusted signer. To update a pin,
review the exact official version/asset and its bytes, record its URL and digest
with the version owner's change, inspect archive layout, run the integrity
fixtures, and exercise a non-publishing hosted candidate. A downloaded checksum
alone is not repository approval. Stale pins and corrupt retained archives fail
closed instead of reinstalling a floating alternative.

After handoff validation, the workflow copies the effective values from
`release-metrics.json` into the Actions job summary. Use the retained JSON as
the machine-readable record for the build; the summary is an informational
view of the same values.

The workflow exports the source commit timestamp as `SOURCE_DATE_EPOCH` before
the release build. This supplies stable source-time metadata to tools that honor
the variable; it is not a claim that independent EXE or PDB builds are
byte-for-byte reproducible. VM-Automated validation remains separate from
packaging validation. The release scope does not claim power-loss durability.

### Reproducibility and SBOM identity

Keep a fresh UUID for each CycloneDX document. [CycloneDX 1.5](https://cyclonedx.org/docs/1.5/json/#serialNumber)
recommends a distinct serial even when two documents have the same contents.
A UUID derived solely from source would reuse that identity. Including the
run and attempt would still produce different bytes on independent runs.

Defer a mandatory second compilation in the candidate workflow. Comparing
two clean builds of one revision could reveal nondeterministic output.
[Five Windows candidates](https://github.com/PiesP/DarkReNamer/issues/321#issuecomment-7718285048)
took 53.59–67 seconds per product release build (median 60 seconds) in
476–641 second jobs. Those runs used different revisions. The incremental
cost of a clean repeat and the frequency of byte differences remain unknown.

A [paired WSL cross-build](https://github.com/PiesP/DarkReNamer/issues/321#issuecomment-7719353026)
used `4f20cf61`, the same absolute paths and two clean targets. Both
PE timestamps matched the commit time.
The EXEs differed in eight bytes, all in the CodeView PDB identifier.
The PDBs contained different compiler-generated Natvis paths. Keep each
binary paired with its original symbols. This observation applies to that
cross-toolchain and does not establish hosted Windows reproducibility.

Before requiring a match, compare two clean targets with the same source,
Rust toolchain, linker, SDK, path mapping, flags and source time. Record
elapsed times and hashes separately for the EXE, PDB, symbols ZIP, SBOM
and both published packages. The outer ZIP entries use fixed timestamps,
but both packages contain a handoff identifying the run and attempt. The
support package also includes the SBOM and nested symbols archive. A
package difference alone cannot identify a compiler difference.

Keep this comparison at candidate creation. Promotion verifies and uses
the approved immutable files without rebuilding them.

## Immutable release promotion

After inspecting the candidate, create the version tag on that exact `master`
commit and dispatch the Promote portable release workflow. Select the approved
`release_channel` (`release` by default) and `make_latest` decision. Supply the
candidate run ID, run attempt, immutable artifact ID, source SHA, executable
SHA-256 from `release-handoff.json`, complete artifact ZIP SHA-256 from the
independently approved workflow artifact digest, and version tag. Also supply the private
evidence release ID, asset ID, archive SHA-256 and size, and the exact successful
VM validation run ID and attempt. Select the profile explicitly for both hosted
validation and promotion: `vm-automated-v1-win11-ntfs` or
`vm-automated-v2-owned-resources`. Workflow choices, the local validator and
hosted wrapper default to v2; supply v1 explicitly for historical v1 evidence.
Promotion fails unless the selected profile ID, typed revision, source blob
digest and statement schema agree, and all pinned values agree with current
`origin/master`, the successful candidate workflow metadata, the unexpired
artifact metadata, the downloaded handoff
bytes, the original candidate attestations, and the existing remote tag. The
authenticated artifact API digest and the actual downloaded original ZIP bytes
must both match the approved digest; a re-created ZIP or executable digest is
not an equivalent artifact selection. Every candidate-derived public asset,
including both ZIPs and checksums, must pass the original candidate provenance
gate. Raw metadata remains in the immutable handoff and inside the packages.
The publication list and verified subject list have one owner.
The validation statement retains its separate hosted verifier attestation.

Before collecting new raw evidence, use the local POSIX owner-only destination
procedure in [campaign development](DEVELOPMENT.md#vm-automated-campaign-development).
Temporary and final campaign ZIPs are created owner-only before content is
written, rather than restricted after packaging. The supported Linux/WSL
producer enforces an effective-user-owned `0700` ordinary parent, retains its
descriptor, and refuses uncertain cleanup of names it cannot authenticate.
Use local Linux storage with enforced POSIX permissions, keep it private through
upload, and preserve equivalent protection when moving or copying raw evidence.
These checks do not certify filesystem ACLs or support Windows-backed WSL
packaging destinations. They do not retroactively prove creation-time privacy
or the newer parent/cleanup boundaries of historical evidence archives.

The manual VM validation workflow obtains raw evidence from one dedicated,
never-published draft release asset owned and uploaded by the repository owner.
Its numeric identity, digest and length are pinned; arbitrary download URLs are
not accepted. Hosted ingestion validates these source-owned metadata bounds
before transfer, then streams at most the approved length and 512 MiB with a
300-second deadline; size and SHA-256 checks follow the transfer. The archive
remains private and is not uploaded as an Actions
artifact. The workflow independently downloads and verifies the immutable
candidate, validates the bounded archive, re-derives the full profile from raw
observations, and cleans up its private scratch and extracted archive before it
can complete. The next workflow step attests only the canonical path-free
statement. Product, clean harness checkout and hosted verifier must
use the same pinned master source commit.

The selected statement can report `passed` only after the verifier derives all
22 target verdicts from the fixed 20-cell matrix and 10 independent stability executions,
and binds all five gates listed in
[`SAFETY.md`](SAFETY.md#vm-automated-release-validation). Every slot is its
predeclared first attempt. A failed or missing slot stops the remaining VM work
and cannot be replaced by a successful retry; publication requires a new
complete campaign. The policy and profile define this requirement, but do not
claim that a campaign has already passed.

Successful cleanup of resources owned by a failed execution is not release
acceptance. Original product and required-environment failures remain
immutable inputs, even when a separately verified cleanup proof establishes
that the run's resources were removed. V1 retains its strict whole-runner
environment predicate; its failed records cannot become v2 passes. V2 retains
raw ambient process observations but does not require whole-session OS process
stasis. Missing ownership evidence, unresolved owned lifetimes or roots,
incomplete observations, unexpected scheduled-task changes, input/focus
interference, and unsuccessful setting restoration still prevent a passing
statement. A filename, signature, or absence from the owned Job does not alone
establish that an observation is harmless. This distinction does not relax the
fixed first-attempt matrix, the same-source
candidate/harness/hosted-verifier requirement, or any of the
five required gates.

The repository owner and the prepared VM evidence producer remain trusted to
run the recorded commands and capture their observations honestly. Archive
validation detects missing, substituted and inconsistent evidence; it does not
provide remote attestation of the VM or prove an administrator could not
fabricate an entire observation set. The native backend gate joins retained
source-bound test executable bytes to the complete actual stdout/stderr
transcripts and source records. Its source build provenance relies on that
trusted producer, alongside the independently queried exact-source Windows CI
gate. Original release-candidate provenance is authenticated separately through
GitHub attestations.

Promotion downloads the same pinned evidence and candidate and recomputes the
same statement bytes. It verifies the statement attestation against the exact
validation workflow, pinned master ref and digest, and GitHub-hosted runner.
The verified certificate must identify the selected run and attempt; that exact
attempt must also report successful completion. A producer-supplied run field,
a successful different retry, or a statement checksum alone cannot satisfy this
boundary. Deleted evidence or attestations cause verification to fail closed.
This attestation authenticates the hosted derivation and statement bytes; it is
not an attestation from the VM that produced the private observations.

Promotion does not install a toolchain, run product tests, build an executable,
replace an artifact, or create new product provenance. It publishes the exact
candidate handoff files and the verified validation statement. An existing
release for the tag is rejected instead of being overwritten. Private raw
journals, local paths, screenshots and machine identities are never published.
After an authorized publication, bounded readback checks require the exact
public asset set and unchanged downloaded digests. Missing, unexpected or
substituted assets fail closeout without deleting or replacing public assets.

The published item is a **VM-Automated validated release or prerelease**,
according to its approved channel, limited to the
selected Windows VM profile recorded in the statement and release notes. V2
makes a narrower claim than v1: observed product safety, required environment
and explicit owned-resource cleanup, without a whole-session OS process-stasis
guarantee or complete causality for ambient OS activity. Physical-media
performance, physical power loss, VM reset/storage-fault durability, actual IME and Explorer
drag-and-drop, and human visual or comprehensive assistive-technology acceptance
are outside that claim. VM measurements must remain labeled as virtual storage.
The safety policy's historical formal desktop evidence and its validators retain
their old meaning; they are not silently reclassified as the new contract.

## Future Authenticode boundary

Authenticode may be enabled only after the owner approves a public-CA
organization-validation signing service, its disclosure text, and the
credential boundary. Self-signed certificates are not release credentials and
must not be introduced. Signing keys and service tokens must remain outside the
repository and must not be exposed to pull-request workflows.

The signing step, when approved, must run after the validated release build and
before checksums, SBOM attestation, artifact attestation, and publication. The
workflow must then require a successful signature status instead of `NotSigned`.

MSIX or Microsoft Store distribution is a separate future channel with its own
identity, update, and signing review. It is not implied by the GitHub portable
candidate and promotion workflows.
