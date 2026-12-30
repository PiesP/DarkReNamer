# Rename safety model

This document records the stable safety contract for DarkReNamer's maintained
Rust implementation. Compatibility quirks that affect only preview/list
semantics are separate from filesystem mutation authority.

## Assets and trust boundaries

Protected assets are the selected files and directories, unrelated entries in
the same parents, the exact active journal, and the user's ability to recover an
interrupted transaction. Paths selected through the UI, imported text, current
filesystem occupancy, reparse points, parent identities, and concurrent changes
by other processes are untrusted.

Production recovery state uses local NTFS under `LOCALAPPDATA` by default
or the fixed `USERPROFILE/.DarkReNamer/journal` location after explicit
profile enrollment. The runtime retains every directory handle from the drive root through
the journal directory without delete sharing. It reads the owner and DACL from
each retained handle. Ancestors may be owned by the user, SYSTEM, built-in
Administrators, or the exact Windows TrustedInstaller service SID; other
principals may traverse/read but may not replace a child or change its ACL or
owner. The two application-owned directories and all recovery files must be
owned by the current process user; only that user, SYSTEM, and built-in
Administrators may receive read, write, delete, or control rights. Both explicit
and inherited allow ACEs are inspected; unrecognized ACE forms and null DACLs
fail closed. A deny ACE does not make an unsafe allow ACE acceptable. New state
objects receive a protected DACL before creation. The runtime lock must have
one hard link. Pre-existing unsafe state is never repaired and trusted in the
same startup: unsafe recovery roots or lock files stop use of that location, while unsafe active
or candidate journals remain retained, block Apply, and preserve their bytes.
This protects against a different non-admin principal with access through a
permissive profile or state ACL. It does not authenticate historical contents
written while that boundary was absent; previously shared evidence should be
quarantined for separate review. Same-token processes and administrators remain
outside this ACL boundary. Checksums and strict replay validate structure, not
the origin of old journal records.

### Profile enrollment and recovery continuity

`DARKRENAMER_STORAGE=profile` requests one-time enrollment. The app acquires
the original exclusive lock first. A pending original active or candidate
journal prevents enrollment, even for an empty candidate. No old journal
is copied or discarded. Both private folders retain their original locks.
Each new protected `peer.id` stores the opposite lock's volume serial and
128-bit file ID. The app writes and flushes the profile side first. On
interruption retry enrollment only with the original paths and files intact.
Invalid bindings stop startup. The profile location also owns preferences.

On subsequent launches both locks and directory chains remain live together.
An occupied trusted original location takes precedence for recovery. Records
in both locations stop startup before any candidate cleanup. Older binaries
share the original lock but cannot inspect the new location after exit.
Do not downgrade. Keep the same Windows profile and local app data paths.

For an original ancestor with an excessive allow grant, the app may retain
the existing private directories and lock strictly for exclusion, a fixed
peer binding and slot checks. It cannot derive a recovery capability from
that chain. Any original journal or uncertain probe blocks startup. The
drive, owner, ACL structure, private children, lock and new recovery chain
still require full validation. Enrollment cannot prove the history of state
moved or hidden before the first trusted observation. Investigate suspected
tampering before opting in. No permissions are repaired.

The UI may display paths but does not authorize mutation by string alone.
Planning freezes source, entry, and parent identities. The Windows backend
reopens and verifies those identities and performs handle-relative,
no-replacement renames. Unsupported network, device, case-sensitive, elevated,
cross-volume, reparse, directory-move, and overlapping-source environments fail
closed.

Before freezing a directory rename, planning rejects any other requested source,
including an unchanged row, that is the same observed directory or lies below
it. A changed destination also cannot lie below a directory being renamed.
Observed directory identity resolves alternate accepted path spellings without
rewriting the model's source or destination text.

Planning resolves every changed source through one opened parent and source
handle. That result binds the source snapshot, actual directory-entry spelling,
and entry key. Duplicate candidates use the observed parent and file identities;
only no-op rows in a candidate group containing a changed row require the same
name resolution. Ordinary, verbatim, and available short-name aliases share one
source key while distinct hard-link names remain separate. A group containing
only unchanged rows remains inert.

Execution freeze resolves each changed source again before journal creation and
requires its snapshot, actual source spelling, and entry key to match the plan.
An identity-preserving external case or long-name change is therefore stale
source evidence and cannot begin a mutation.

Each primitive retains both parent chains from the local drive root without
delete sharing before checking their frozen identities. Every ancestor and
final parent stays open through the native rename and destination identity
check, so a concurrent parent relocation cannot redirect the confirmed raw
path while a handle-relative mutation succeeds. The chains are released when
the primitive returns, including validation failures. Observation does not
hold these restrictions for the lifetime of a plan. Forward execution,
rollback, and recovery all use this same primitive; historical journal paths
are not rewritten or guessed after a relocation.
Each chain retains at most one handle per component plus the root, within the
supported 32,767 UTF-16-unit path bound. Acquisition conflicts fail before the
sink. This protects ordinary NTFS rename/delete operations that honor Windows
sharing; it does not authenticate same-token code, constrain privileged
filesystem intervention, or extend support to remote/provider paths. Once the
primitive returns, other processes may move the directories again.

Each primitive then opens its source with DELETE access while withholding
delete sharing. The retained mutation handle blocks competing rename and delete
opens through the native sink. Before mutation, the backend reads the actual
leaf from that same handle and requires an exact match with the frozen source
spelling; a mismatch or sharing conflict is `NotApplied`.

Destination collision, source-vacancy, schedule, temporary-name, and recovery
occupancy keys combine a frozen parent identity with one validated leaf name.
New journal Intents therefore store the actual source spelling needed by
rollback and later recovery. Existing journals retain their stored source text;
recovery does not guess or rewrite historical names. Correctness does not depend
on filesystem name tunneling after a rename.

The officially supported OS scope is Windows 11 and later on x64. Windows 10
may run the application, but is not tested or officially supported and is not
a release-acceptance target.

The v0.1 filesystem scope uses a local, non-elevated process operating on
same-parent, non-reparse entries in a case-insensitive NTFS directory.
Filesystems other than NTFS are unsupported
and unvalidated for v0.1. That limitation belongs to the release evidence
contract and the runtime boundary: DarkReNamer queries the filesystem from the
retained final directory handle and fails closed unless it reports NTFS.

Save Names and Save Paths create new files only. Existing destinations,
including hard links, directories and reparse points, are never overwritten;
the user must choose an unused file name. While the save dialog is open, the
application binds the selected folder's shell volume/file identity to a retained
no-reparse local NTFS directory chain. Every ancestor remains open without
delete sharing. Session and revision revalidation still precede writing.

Export bytes are written, flushed and synchronized to a uniquely named sibling
opened exclusively. The same staging handle remains open with no sharing through
the final handle-relative no-replace rename. The final native operation refuses
any later occupant, including one introduced immediately before commit; it does
not reopen a target name for replacement. The stage inherits the selected
folder's new-file permissions, which are also the intended new destination's
permissions. An intentionally shared new export is not given an existing private
file's DACL. Failure cleanup deletes only the retained owned staging handle and
never reopens a possibly substituted temporary name. A cleanup failure reports
that temporary evidence may remain. There is no existing-file replacement,
metadata merge, replacement backup, or target-release interval in this path.

UTF-16LE imports reject an incomplete trailing code unit and retain complete
UTF-16 code units, including unpaired surrogates, for legacy path handling.
Text imports use one bounded result handoff and perform open, opened-handle
regular-file metadata validation, bounded read, and decode on a worker thread.
The single-path import and destination pickers require filesystem Shell results
because completion consumes `SIGDN_FILESYSPATH`. UNC and provider-backed
filesystem paths remain selectable, including filesystem copies that the Shell
materializes from stream-backed items. Items without a returned filesystem path
cannot be consumed. Browsing a virtual container does not authorize a
non-filesystem result. Destination validation and rename authority remain
separate from selection. The selected import location remains unrestricted
within that path contract, so a network/provider can leave synchronous I/O pending
for an unbounded time.
Cancel and close request `CancelSynchronousIo` through the tracked
`JoinHandle`'s native thread handle, created by Rust's Windows `CreateThread`
path with cancellation access. Both requests mark the result discard-only.
The worker checks the shared cancellation flag before open, handle metadata,
and every bounded read, and after I/O before decoding. An observed request stops
new I/O, including retries of interrupted reads. The existing live-window poll
reissues native cancellation while retirement is pending, covering the gap
between a flag check and a native call. A failed native cancellation request
still leaves the result discard-only, and no request promises immediate completion. The UI remains responsive, while the
dialog session and runtime lock remain held until the worker thread reaches
its terminal state and the UI joins it. A successful late read after cancellation
cannot update the model. On completion the UI rechecks the saved session,
revision, close state, and mutation/recovery locks before committing name
proposals or handing bounded paths to admission. No worker borrows `AppState`
or performs UI/model mutation. The wake carries no pointer and a live-window
timer provides a missed-wake fallback. Controlled stage-delay tests exercise
the lifecycle, but do not establish a deadline for any real provider.
If the Win32 message pump itself fails while import I/O is still pending,
normal close processing is unavailable. The process captures the message-loop
error, writes it to standard error where available, and aborts, ending all
threads and releasing the runtime lock together
instead of joining indefinitely on the failed UI thread or dropping the lock
while an import thread still runs. This fatal path does not delete journal
evidence and import has no filesystem mutation authority. A defensive
`AppState` teardown check applies the same process-fatal rule if unexpected
window destruction bypasses the normal close gate while import I/O is live.
The multi-select file picker extracts only the remaining source capacity plus
one overflow witness, and it stops after the aggregate UTF-16 path budget is
exhausted before building additional path values.

Safe v2 retains `SameParent` as the authority for ordinary name changes. A plan
request selects `SameVolumeFilesOnly` only when the current model contains a
destination-parent proposal. That scope accepts regular files only, requires
the separately observed source and destination parents to be on the same local
NTFS volume, and preserves exact parent and file-identity checks before the
no-replace operation. The destination folder must already exist. The runtime
does not create folders, replace an occupied destination, merge directories, or
fall back to copy-and-delete.

Path unification is a proposal-only UI operation until Apply. It operates on all
rows and is unavailable when any row is a directory. After the folder dialog
closes, the application rechecks the owner session, model revision, close state,
recovery and mutation locks, and workers before changing the model atomically.
Cancellation, stale state, an invalid folder, or allocation failure leaves every
row and the revision unchanged. A successful change increments the revision once
and rebuilds path, collision, status, and Apply-readiness previews. Path reset
restores original parents while retaining proposed names; name reset restores
proposed names without changing target folders. Neither operation is filesystem
Undo.

Selected-row diagnostics and Apply details use owned snapshots of synchronized
model or frozen-plan data. Diagnostics do not validate filesystem occupancy or
create a rename plan or journal capability. Modal sessions prevent concurrent
model edits. The final confirmation defaults to Cancel and rechecks the original
session, revision, and plan fingerprint before execution; display expansion and
clipboard operations cannot rewrite the model or frozen plan.
Their app-owned diagnostic formatter compares raw UTF-16 before rendering.
Lone surrogates, literal replacement characters, bidi controls, line/control
characters, brackets and literal ellipses use injective `[U+XXXX]` code-unit
tokens; ordinary text and valid surrogate pairs remain readable. These tokens
are display descriptions, never proposed names or filesystem inputs. Compact
examples allow 56 rendered UTF-16 units per field; expanded examples allow
49,152 per field and still sample only two frozen rows. Escapes and scalar pairs
are indivisible when eliding, including in native infotips. If different raw
values have identical elided representations, their lengths and first differing
code units are disclosed. Expanded text and its diagnostic clipboard copy share
the same explicit elision; four sampled paths, four bounded leaves and labels
fit the existing native details budget. Raw name/path exports, model values,
plans, journals and recovery retain their exact original units.
Clipboard copy fully allocates, fills, and unlocks its data block before opening
or emptying the clipboard, so preparation failures preserve the previous data.

Appearance preferences and repaints are non-authorizing input. Theme,
command-rail density and enabled-state painting, preview emphasis, separators,
tint, and empty-state copy may change presentation only. Preferences are stored
separately from rename journals and cannot alter model revision, plan identity,
Apply confirmation, mutation or recovery locks, or journal capabilities. Load,
write, theme, drawing, and layout failures use safe presentation fallbacks and
do not create filesystem authority. Native System and Forced Colors retain
Windows rendering; app-owned rendering must preserve command identity, keyboard
behavior, and MSAA/UIA metadata.

## Preview resource boundary

Name transformations are bounded before they can update the preview model.
`MAX_PROPOSED_NAME_UTF16_UNITS` owns the per-name UTF-16 limit and shares its
Windows component boundary with `MAX_WINDOWS_LEAF_NAME_UTF16_UNITS`.
`MAX_TOTAL_PROPOSED_NAME_UTF16_UNITS` owns the independent aggregate model
budget. Growing transforms calculate sizes with checked arithmetic, reserve
bounded staging storage fallibly, and commit changed rows only after every
candidate fits. A rejected parameter, size, aggregate budget, or staging
allocation leaves every proposal and the model revision unchanged.
These per-name and aggregate UTF-16 limits bound specific input and model data;
they do not bound total process memory or make every allocation failure a
recoverable UI error. The release `panic = "abort"` behavior and next-launch
journal recovery are described below.

Manual edits and imported names use the same boundary as prefix, suffix,
replacement, extension, parent-folder, digit-padding, and sequence commands.
In-memory proposal Undo/Redo (`Ctrl+Z` / `Ctrl+Y`) stores bounded sparse row
deltas under step, row-delta, and UTF-16 unit caps, replays them atomically
through the same model budgets, and clears on structural list changes or
completed Apply runs; it is proposal-only and never authorizes or reverses
filesystem mutations. Live single-row modal previews evaluate pure one-item
copies without mutating `AppState` or authorizing Apply.
The canonical values and error variants live in
`crates/darknamer-core/src/lib.rs`; Windows command error mapping lives in
`proposal_mutation_error_message`.

## Transaction states

```text
No journal
  -> candidate created
  -> Intent durable
  -> active journal promoted without replacement
  -> Forward Prepared
  -> primitive rename reconciled
  -> Forward Completed or NotApplied
  -> Committed

Any nonterminal active state
  -> reverse-order Rollback Prepared
  -> rollback rename reconciled
  -> Rollback Completed or NotApplied
  -> RolledBack
```

Journal format v2 persists the entry kind and move scope needed to recover an
authorized same-volume file move. Existing format-v1 journals remain readable
as legacy `SameParent` operations; decoding old recovery evidence never grants
it cross-parent authority. Rollback continues to reverse the exact source and
destination paths and their frozen parent identities.

No filesystem mutation may begin before the complete Intent is durable and the
candidate has atomically become the active journal. An append or rename whose
result is uncertain poisons the live capability: no further append, speculative
rollback, cleanup, or new mutation is allowed in that process.

Cancellation is linearized against journal begin. Before begin it produces no
journal or mutation. After begin it is observed only between complete primitive
steps and uses the same durable reverse-order rollback. Cancellation is ignored
from `Prepared` through rename reconciliation and throughout rollback.

The UI's Finalizing progress phase is published after all forward steps and
before the existing final cancellation check. It disables new UI cancellation
requests during commit; it is not a terminal result and grants no mutation
authority. In-flight cancellation requests still use the existing check. The UI
acknowledges a request without promising rollback, and reports only the actual
execution outcome. Rollback and terminal handoff also disable the Cancel control.

## Release panic policy

The root `Cargo.toml` `[profile.release]` is the canonical panic policy. Release
builds use `panic = "abort"`: an unexpected Rust panic terminates the process
instead of unwinding into same-process UI recovery. Expected input, resource,
and I/O failures remain explicit `Result` paths and do not rely on panic
handling.

Worker `catch_unwind` and `Panicked` result branches provide supplemental
diagnostics only in unwind-enabled development and test builds. They are not a
release guarantee. If a release panic occurs after journal creation or
activation, recovery is delegated to the next launch's retained-journal
discovery and reconciliation. The terminated process makes no claim that it
rolled back or cleaned up uncertain journal evidence.

## Startup recovery and corrupt evidence

Startup first holds an exclusive runtime lock, then opens both fixed journal
leaves before taking a recovery action. If active and candidate are observed
together, both handles and their collision provenance are retained; automatic
rollback, cleanup, and candidate discard remain disabled. With only a valid
active stream, startup retains the opened handle and enters recovery lock
without changing any selected file. After the native window is visible, a
warning dialog requires an explicit custom-button confirmation before current
entry identities and occupancy are reconciled and rollback is attempted. The
dialog defaults to Cancel; cancellation, close, an unknown result, or a dialog
failure leaves the retained journal and recovery lock unchanged. Ambiguous
observations never cause a guessed rename.

If bytes cannot be decoded, the UI starts recovery-locked and retains the exact
opened file handle when possible. It reports the path, failure stage, structured
kind, native code, codec frame, and observed size. Diagnostic export copies
valid active, valid candidate, and corrupt evidence from their retained handles
into new files only. An unavailable path is not reopened and an existing
destination is not overwritten.

On Windows, an existing journal is accepted only when its retained file handle
reports exactly one hard link. This prevents recovery append, torn-tail
truncation, and journal disposition from changing an unrelated alias. A file
whose link count cannot be observed is retained as invalid evidence and remains
recovery-locked.

The recovery-export folder is bound while its native folder picker is open.
The application retains the selected local NTFS directory chain and shell
volume/file identity, then creates each fixed evidence leaf relative to that
retained directory handle with exclusive, no-reparse creation. Replacing the
selected path after acceptance therefore cannot redirect evidence into a
different folder.

A physically zero-byte candidate is removed automatically. A candidate that
contains exactly one complete Intent and no torn tail represents a plan that was
never activated and therefore never mutated selected files. With no active or
blocked artifact, the recovery UI may delete that candidate only after explicit
confirmation and an active-leaf recheck. It then rediscovers both fixed leaves
and unlocks Apply only when neither remains.

Otherwise only a strictly clean terminal journal may receive delete disposition.
Candidate and active names seen together, invalid or torn candidate content,
poison, promotion uncertainty, or any cleanup error keep Apply locked.

## Verification expectations

Behavior tests cover chains, swaps, cycles, case-only changes, stale identities,
destination races, hard links, reparse points, journal tears and corruption,
append uncertainty, cancellation, and reverse rollback. Windows child-process
tests terminate after each durable/mutation boundary and restart through the
production recovery path. They assert expected original or committed names,
unchanged sentinel files, no temporary names, and either terminal cleanup or an
explicit recovery lock.

The Safe v2 cross-parent path also has portable planner, schedule, journal,
recovery, model, and deferred-dialog regression coverage and is cross-compiled
for the Windows target. Those checks are not native Windows execution evidence.
Real Windows confirmation, common-dialog, filesystem, recovery, and interaction
results must remain `not-run` until source-bound acceptance evidence is recorded.

Capability-dependent Windows tests may report a structured local skip through
`tests/support/windows_capabilities.rs`. The hosted Windows and prerelease gates
set that module's required mode, so an unavailable case-sensitivity query,
reparse fixture, or journal-root capability is a failing gate rather than a
successful test. Hosted commands retain the capability result in their logs.
Source-inspection tests embed the exact workflow and Rust source inputs selected
at build time. A test binary cross-built on one host therefore inspects those
same inputs when executed elsewhere; it does not depend on a compile-time path,
current directory, executable location, or runtime-selected checkout.

### Unsafe boundary policy

Use the independent [on-demand safety-analysis and unsafe-reduction procedures](DEVELOPMENT.md#on-demand-unsafe-reviews)
for revision-bound assessments and completion records. The contracts and retained
design dispositions below remain the safety authority.

`darknamer-app` denies unsafe code by default, and the non-Windows library raises
that policy to `forbid`. Narrow exceptions are attached only to the native UI
module declaration in `src/lib.rs`, the `private_state`, `windows_backend`, and
`windows_native` declarations in `src/rename/mod.rs`, the Windows-only
`atomic_replace` function in `src/windows/preferences.rs`, and the native
backend integration-test crate.
Code outside those boundaries must remain safe Rust.

`unsafe_source_inventory_stays_within_reviewed_native_boundaries` in
`tests/unsafe_policy.rs` restricts unsafe constructs to explicitly reviewed
locations and construct kinds. Unlisted locations, unsafe implementations,
unsafe traits, unsafe attributes and mutable statics fail the gate. Lexical
counts are diagnostic, not evidence of soundness; reducing allowed unsafe usage
does not require a synchronized count table. Every modified exception, including
additions within an allowed location, still requires native-boundary review and
a local `SAFETY` justification. The Windows Clippy gate keeps
`undocumented_unsafe_blocks` and `unsafe_op_in_unsafe_fn` denied.
`windows/language.rs` is the read-only UI-language boundary. It queries
`GetUserPreferredUILanguages` using the documented size-query contract, bounds
the UTF-16 allocation before the second call, checks success and returned extent,
and consumes only a complete double-NUL list. It does not change thread, process
or user locales. Language selection changes presentation only; exact UTF-16
names, sorting, legacy decoding, model revisions and rename/recovery authority
remain at their existing owners. The independent language preference file uses
the same publication boundary as column and appearance preferences and retains
its own read-failure write prohibition. The persistence owner flushes, syncs and
closes its same-directory temporary file before calling `MoveFileExW` with
replace-existing and write-through flags. Both terminated UTF-16 path buffers
stay alive throughout the call. Transient `ERROR_ACCESS_DENIED` (5) and
`ERROR_SHARING_VIOLATION` (32) failures retry with bounded backoff (up to 210 ms
total) using the same flags; after exhaustion or on any other error, the final
native error is returned before the guard attempts to remove the temporary path
it created.

`rename/private_state.rs` is the reviewed exception for querying token SIDs,
handle security descriptors and ACEs and passing a protected descriptor to
the parent-relative `NtCreateFile` creation boundary. The descriptor and SID
buffers remain live for each synchronous native call; all LocalAlloc outputs
are released once. Unknown security forms fail closed before journal decoding.
Successful descriptor, DACL and ACE outputs are explicitly checked for null;
ACL/ACE dereferences use checked `NonNull` values while the descriptor remains owned.

Admission retains `SynchronousDirectory`, constructed only by opening a directory
with `SYNCHRONIZE`, `FILE_DIRECTORY_FILE`, `FILE_OPEN_REPARSE_POINT` and
`FILE_SYNCHRONOUS_IO_NONALERT` and validating that the opened handle is a
non-reparse directory. Both directory-query APIs require a borrow of that
owner; no safe conversion from an arbitrary `File` exists. The
[synchronous create option](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwcreatefile)
ensures each query finishes using its 64 KiB, 8-byte-aligned batch buffer and
status block before returning. Each batch buffer is zeroed before every syscall
and parsed in safe Rust (`parse_dir_info_batch`), which checks
`info_len <= buffer.len()`, 8-byte entry alignment, header fit, even bounded
`FileNameLength` within the current entry, strictly advancing non-overlapping
`NextEntryOffset` values, and skips `.` and `..` only after validation.
Non-directory, non-reparse file metadata is cached from the batch results;
directories are opened lazily only when recursive enumeration requires them and
retain handle identity verification against the observed metadata. Consequently,
`AdmissionMode::Direct` no longer requires `FILE_READ_DATA` on directory rows;
denials surface later as `AdmissionIssueKind::ReadDirectory` only during
recursive enumeration. Directory-query cancellation and bounded UTF-16
enumeration are unchanged.
`SecurityDescriptor` is constructed only by successful descriptor operations;
its borrow outlives `NtCreateFile`. General `LocalFree` storage for a SID string
is a separate `LocalAllocation`, so allocation lifetime alone cannot stand in
for descriptor identity. Both owners free their allocations exactly once.

SID validation follows the producer's accessible-memory contract before the
semantic [IsValidSid](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-isvalidsid)
check and [GetLengthSid](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-getlengthsid),
which requires a valid SID. The bounded review has these dispositions:

- Token-user SIDs from [GetTokenInformation](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation)
  are checked within the returned buffer: pointer location, header, revision,
  subauthority count and complete extent precede validation and copying.
- [CreateWellKnownSid](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-createwellknownsid)
  must succeed within its caller-owned buffer; the returned size and complete
  SID structure are checked before semantic validation and retention.
- Owner SIDs from [GetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo)
  remain within its successful, owned descriptor output. Null and invalid SIDs
  are rejected before comparison or string conversion; the descriptor stays live.
- ACE SIDs stay within that descriptor's DACL. [IsValidAcl](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-isvalidacl)
  and `GetAce` establish the live ACE extent. Only supported ACE forms are used;
  header, revision, count and the complete SID extent are checked before the SID
  APIs and allow-list comparison. Malformed data fails closed without ACL repair.

The TaskDialog source guard checks identifiers and dynamic-lookup source strings.
It does not measure a compiled executable's PE import table.

The following bounded design dispositions retain existing behavior:

- **CallbackState / CallbackStateLease: retain the current protocol.** A sole
  UI-thread lease rejects nested borrowing; destruction removes publication and
  defers exactly one reclamation until that lease ends. Retirement and color
  sidecars remain disjoint from the leased value. An optional UI-thread run hold
  can defer reclamation further while a tracked worker is retiring: an
  unpublished slot remains unleaseable after either the callback lease or hold
  ends, and is freed exactly once after both end. This keeps the AppState's
  last-dropped runtime lock alive until the worker has actually joined without
  moving a native state pointer to that worker. An Rc-backed owner with
  RefCell::try_borrow_mut could replace borrowing/reclamation internals, but must
  also retain a strong owner before callback dispatch, remove publication before
  destruction, and keep sidecars independently accessible during a value borrow.
  RefCell alone does not keep a destroyed window's allocation alive. A UI-thread
  registry would additionally require explicit registration/removal and generation
  checks for reused HWNDs; an HWND alone is not a lifetime token. Either approach
  needs a separate state-lifetime change covering nested callbacks, modal owners,
  unpublished windows and final sidecar reclamation. The existing lease regression
  cases remain the current contract; COM ownership cleanup does not replace it.
  The modal prompt's caller owns its complete slot, fonts and palette until
  synchronous native window destruction ends the publication and child uses.
  Logical acceptance/cancellation is separate from that retirement. A failed
  close is retried once during owner teardown; if native destruction still
  fails, the process aborts before reclaiming any prompt state or resources.
  It neither returns with a live orphan nor accumulates retained prompt owners.
  This fatal path does not delete recovery evidence. The same-thread CBT-hook
  regression vetoes both destructions in an isolated bounded child process,
  checking publication and live resources without dereferencing freed state.
- **System popup discovery/subclassing: retain current appearance.** The code
  customizes native popup cascade markers using bounded same-thread discovery,
  exact subclass identity/generation checks and resource-specific cleanup. Removing
  it would change visible behavior. Its current appearance benefit is retained;
  any simplification needs a separate maintainer decision, not an unsafe cleanup.
- **TaskDialog dynamic loading: retain the no-direct-import contract.** System32
  loading observes the activation context and holds the module through every call.
  The checked union conversion relies on the exact exported ABI; transmute does
  not improve that proof. Direct import or a loading dependency requires a separate
  compatibility-policy change.
- **Windows text and message operations: retain native semantics.** Windows
  comparison/code-page behavior, exact UTF-16 handling and native messages and
  callbacks have no established behavior-equivalent safe replacement here.
  One-line wrappers hiding unsafe tokens would leave their obligations unchanged.

OLE drop targets use the pinned `windows` bindings' `IDropTarget` implementation
and typed `IDataObject` calls. The generated COM implementation owns interface
layout, QueryInterface and reference counting; this delegation does not prove the
remaining native crossings safe. Each registration retains an owned interface
until its exact HWND is revoked, including partial list/overlay registration.
Every callback holds a local strong reference before provider calls or UI
dispatch, so reentrant revocation cannot reclaim its implementation mid-call.
Main and appearance callbacks borrow state through their active
`CallbackStateLease`, without a reusable raw value pointer. Drop registration
requires a live lease to retain the allocation, while no `AppState` reference
crosses OLE registration or revocation. Its disjoint retirement sidecar is
installed before the first registration and receives each successful HWND
before the next OLE call. Failure or destruction takes and revokes that sidecar,
including second-registration failure and reentrant teardown.
Provider callback arguments remain borrowed, and no application-state lease may
survive a provider call. `#[implement(IDropTarget, Agile = false)]` disables the
macro's default IAgileObject and free-threaded marshaler support. The target
remains confined to its OLE UI apartment; generated interface support must not
authorize cross-thread UI state access.
The generated object stores the window address and owning thread together.
Each callback checks that thread before using the handle or accessing application
state. The interface regression test checks canonical IUnknown identity and
rejects IDataObject, IInspectable, IAgileObject and IMarshal queries. The app
does not use the binding's borrowed dynamic-cast convention.
Successful GetData output immediately enters a non-Copy medium owner, which
checks the TYMED discriminant before union access and calls ReleaseStgMedium
exactly once. Typed COM does not replace that medium contract, bounded UTF-16
extraction, or state/authorization revalidation after provider-controlled work.

The secure text-save and recovery-export-folder event sinks also use
`#[implement(IFileDialogEvents, Agile = false)]`. The binding requires thread-safe
storage because COM can release the last reference from another thread. The two
sinks share only their owned native selection data through mutexes. They check
the creating thread before changing selections or using the owner HWND. No
selection lock survives a COM call or a modal error reporter. A contended or
poisoned selection fails closed.

The dialog registration and local owned interface keep each sink alive through
modal dispatch. The registration is removed before normal local release, and
callback interfaces stay borrowed. Disabling automatic IAgileObject and
IMarshal support removes the unsupported free-threaded contract. Ordinary
COM apartment marshaling still applies.

The ordinary import-file and destination-folder pickers also use the initialized
UI apartment and typed `IFileOpenDialog` bindings. Their shared mechanics own
one dialog through configuration, modal `Show`, result extraction, and release;
only the Shell cancellation HRESULT becomes cancellation. Other creation,
configuration, `Show`, and result failures retain the native error; invalid
path data retains its validation error. All leave the prepared command session
without a selection. The returned
`IShellItem` is live while its `SIGDN_FILESYSPATH` string is copied into exact
`OsString` UTF-16 units; the owned Shell string is freed once. This does not
grant import files destination or export authority: import locations may include
network/provider paths, while the destination is validated after selection,
and secure exports retain their own identity and handle-bound event sinks.

`WinRtGuard` is created only after successful `RoInitialize` and carries a
private `PhantomData<Rc<()>>` marker, preventing safe transfer or sharing across
threads. Its resource-specific destructor balances initialization on the UI
apartment after the WinRT queries finish. The existing module-private OLE guard
remains local to its initialization and UI run scope; broader guard redesign is
deferred because no wrong-thread use was identified in those call sites.

`WorkerCom` likewise exists only after `CoInitializeEx` returns `S_OK` or
`S_FALSE`, and its private `PhantomData<Rc<()>>` prevents transfer or sharing
across threads. Failed STA initialization over an existing explicit MTA creates
no guard and leaves that MTA initialized. Only the factory crosses the worker
thread boundary; its constructed Shell lookup remains local. `SavedDcState`
and `SavedPopupDc` exist only after a nonzero `SaveDC` result and restore that
exact still-live DC state. A failed save creates no guard or `RestoreDC` call.

The native UI exceptions exist where Win32 handle, message, drawing, theme, and
subclass APIs cannot be expressed through the safe bindings. Those call sites
must validate window and object ownership, use owned snapshots instead of live
state references, release application state leases before reentrant Windows
dispatch, and restore borrowed drawing state and locally owned GDI resources.
Subclass state remains alive until confirmed detach or window destruction; an
ambiguous removal leaks the bounded context instead of risking dangling native
refdata. These presentation exceptions do not grant rename or journal authority.

The UI-thread diagnostic clock in `windows.rs` calls
`QueryPerformanceFrequency` and `QueryPerformanceCounter` with live, writable
stack `i64` values for each synchronous call. It retains only positive copied
scalars; an unavailable clock, nonmonotonic event or exhausted revision makes
the diagnostic unavailable. Apply admission, an affirmative confirmation's
return to the exact live owner session, and active-worker cancellation latch
their actual owner-thread ticks without changing authorization or persistence.
Read-only message selectors expose split scalar values with a revision bracket;
the observer must reject a changed frame. Idle-close selector 22 requires no
foreground worker or owned prompt, settled icons, successfully drained required
preference acknowledgments from healthy writers, and no pending close. The
query performs no joins, event draining or persistence work. Observing this
state does not promise how long normal close and its final writes will take.
Selector 34 reads the existing preview synchronization state in O(1); a failed
incremental row update and failed fallback rebuild report unsynchronized even
if a terminal result status was posted. The source-bound observer requires this
native state within its final positive Apply readiness probe.
Selectors 35 and 36 expose the latest Paths-import feedback tick from the same
UI-thread clock. The latch occurs after the existing layout callback returns,
while the matching Paths read worker or its exact accepted admission worker is
still registered, and only if the owned Cancel button is a direct child with
the expected ID, effectively visible and enabled, with a positive rectangle
intersecting the owner client area. `GetParent`, `GetDlgCtrlID`,
`IsWindowVisible`, `IsWindowEnabled`, `GetClientRect`, `GetWindowRect`, and
`ScreenToClient` read copied live HWNDs and write only stack-owned geometry;
they do not cross process ownership. Cancellation, stale or failed reads, and
worker retirement clear the pending diagnostic context. A missing or foreign
child prevents the latch; an unavailable QPC tick or nonmonotonic clock
invalidates the diagnostic without changing product behavior. A fresh process
has a zero tick before its first Paths Open. This timestamp bounds owner-thread
laid-out Cancel control availability, not a transient status text write, UIA
discovery, pixel presentation, or click response.

### Import completion trace

Language-persistence diagnostics use the same copied-scalar message boundary
through selectors 90–107. Each query copies fixed, non-pointer state and does
not flush, submit, drain events or alter write authority. The writer records
original error metadata at the failing Rust operation before handing back the
original error; its immutable first-failure record survives later success and
join. Snapshot revision, executed/requested/saved generations and the observer's
process-creation/HWND checks keep a prior failure distinct from a later command.
Revision exhaustion or an incoherent/foreign frame fails observation closed.
The existing independent writer queues, owned temporary cleanup and retirement
remain authoritative. These diagnostic scalars grant no filesystem, Apply,
journal or recovery capabilities.

`windows/import_trace.rs` owns the fixed latest-Paths-operation frame and its
event/flag/selector definitions. Selectors 40 through 83 expose copied bounded
scalars; the observer brackets them with the trace revision and binds the main
HWND to the captured process lifetime and owner thread. A generation, picker
session and initial/final model revision distinguish successive imports. Invalid
clocks, unsupported or incoherent frames remain unavailable diagnostics; they
cannot change product authorization or recover a failed operation.
Recorded dependency/revision order distinguishes causally successive events
that share one quantized QPC tick. A backwards tick, missing predecessor or
duplicate completion still invalidates the frame. A measured zero-tick interval
retains its clock-resolution allowance and is distinct from a missing event.

The accepted-import start is the UI owner's validated picker-result boundary,
not a native Open-button callback. Worker publication ticks follow successful
bounded-channel sends and are copied only after the matching worker is joined.
The owner records separate accepted read/admission results, model commitment,
native synchronization and actual import-command readiness. Native refresh lies
inside the larger owner handoff; icon settlement is asynchronous. Their elapsed
times are not additive fractions of a whole GUI total. A ready row count,
synchronized list, enabled command and settled icons remain distinct states.

Status rendering still coalesces through its existing timer. The native text
write executes without an AppState lease; subsequent trace recording reacquires
and revalidates the request, revision, control and text. `GetWindowTextW` reads
the exact owned status child into a fixed 256-unit stack buffer and compares
its complete UTF-16 value with the queued localized text. The semantic tick is
the post-readback commitment bound, not a timestamp inside `SetWindowTextW`.
Successful semantic commitment is distinct from effectively visible positive-area
geometry. The pre-write attempt through geometry verification interval bounds
status eligibility. A Cancel tick inside that interval leaves the first state
ordering unknown; clock resolution alone cannot narrow this native-call interval.
A later status committed before `ImportReading` ever reaches its control marks that
transient as coalesced only when no pending or ambiguous earlier write attempt
could have committed it. An unexplained missing eligible event remains unmeasured.
Neither geometry, UI Automation discovery nor paint completion proves pixels.
The existing Cancel-control clock in selectors 35/36 retains its own definition.

Storage is fixed per latest operation. Two bounded worker-publication atomics,
QPC latches and control-state queries add work to the instrumented workload;
the observer retains its separate pre/post query durations. These observations
do not establish that instrumentation is free or a product speedup.

`windows/icon_worker.rs` is the reviewed Shell-icon boundary. Its single tracked
worker initializes and balances COM on that same STA, pumps its own message
queue between Shell calls, and never receives `AppState`, HWND, model pointers,
or file-mutation authority. `SHGetFileInfoW` reads only owned, terminated and
MAX_PATH-bounded representative text; bootstrap supplies a short synthetic
filename and `FILE_ATTRIBUTE_NORMAL` with `SHGFI_USEFILEATTRIBUTES` so the Shell
does not access a file. The returned process-shared system image list is
validated read-only and carried as a scalar borrowed identity, never
destroyed or written. The UI alone attaches that list and applies checked icon
indices to current rows. A short wake gate serializes pointer-free posts against
terminal thread-ID retirement, while its request mutex is never held across a
Shell call. `WM_DESTROY` can revoke requests through a disjoint callback sidecar
without borrowing an already leased `AppState`; the run-scope reclaim hold keeps
the runtime lock alive until the sole JoinHandle is observed finished and joined.
The UI keeps pumping during a blocked provider call; no hard Shell timeout is
claimed.

The four controlled native icon cases use a separate test-owned, populated
two-slot `HIMAGELIST`. Its test-only lookup still initializes and balances COM
on the actual worker thread, then returns that list's borrowed identity and
valid indices through the production request, completion, and ListView paths.
The owner lives outside the popup action, so worker guardians join and all
attached production test windows are destroyed before the list is destroyed,
including error and unwind paths. If the test popup cannot confirm native window
destruction, it aborts before releasing a list still attached to a live window.
Deliberate bootstrap failure, worker quit, and spawn failure remain tested
separately. These controlled cases do not
establish that a real Shell bootstrap succeeds in every environment; the
production Shell lookup and its separate source-bound observations retain that
coverage.

The ordinary-close icon regression installs a test-only subclass on its owned
production popup window. Its guard owns the boxed observation published as
native refdata. The subclass records the tracked worker's joined state at
`WM_DESTROY` and attempts exact detachment at `WM_NCDESTROY`. On an early exit
with a live window, the guard frees the observation only after confirmed
subclass removal; uncertain removal retains at most one inert test context
rather than leave dangling refdata. Once window destruction completes, no
callback can reach the observation.

The native shutdown fixture owns one production popup window and its reclaim
hold while a controlled icon class query, import read, Apply result, and
settings save wait on independent test barriers. Its callback-free Apply timer
is bound to that live HWND and retired by the same emergency finalizer as
production. The fixture invokes the production message-loop-error handler
directly; it does not represent an OS-issued `GetMessageW` error. Each barrier
is released before the tracked icon join and before the window or runtime lock
can be reclaimed.

The ignored refresh-stage diagnostic keeps its original detached ListView
fixture. Its versioned asynchronous-icon JSON measures UI text, issue and
native-row staging only; it has no icon worker and cannot establish Shell
latency, icon settlement, or production responsiveness. Those require the
tracked-worker native cases and source-bound product observations.

The file list is a Unicode report control created with `LVS_OWNERDATA`.
The application keeps the eight cell values and icon together in a rendered
row cache. The UI-thread parent subclass holds one strong reference to the
cache, independent of the application's exclusive callback lease. It accepts
display and search requests only from the registered ListView. The callback
borrows the cache for the duration of the notification, copies at most the
provided text capacity minus one UTF-16 unit and writes a terminator. It lends
no pointer to a row. A search uses the current name and user-locale comparison.
No window message is sent under the callback's cache borrow. Failed registration
returns the reference immediately. Final parent destruction frees the published
reference after confirmed removal. Uncertain removal retains the reference.

The report header owns a pointer-free subclass. For a left double-click it
uses the native header hit test on signed client coordinates. Only a sortable
item body receives an ordinary second button-down. Divider sizing and row
activation keep their native messages. The subclass forwards once without
borrowing application state. The ListView still owns release and cancellation,
and sorting still requires a validated ListView notification and the existing
command guards. The subclass detaches on header destruction.

The ListView handles ordinary divider double-clicks with its native content
measurement. The subclass retains only the column index and copied handles
across default processing. It releases the state lease first, then rechecks
window ownership, the attached header and column visibility before saving
the measured width through the existing column preference writer. The status
column keeps its separate, session-only reset to the measured minimum.

Full refresh verifies the published native count, reserves missing space
fallibly and prepares one replacement row at a time. A shrink publishes the
smaller count before removing rows. Growth populates the cache before
publishing the larger count and rolls back the added tail on failure. All
publication runs under programmatic-update and redraw guards without a
mutable row borrow. `LVSICF_NOSCROLL` keeps a count reset from scrolling to
the independent focus after redraw. Restore selection, focus and both
viewport axes explicitly. Range selection changes also update command state.

On count mismatch, allocation or publication failure, mark the preview
unsynchronized before building the authoritative snapshot. A failed rebuild
retains the previous cache and prevents Apply. The asynchronous worker still
owns icon production. The UI publishes the resolved icon before invalidating
the affected row and treats invalidation failure as loss of synchronization.
Proposal-only edits and affected status peers update the cache before redraw.
No virtual display or search result authorizes a file operation.

The focused native refresh regressions own a live hidden parent and ListView,
publish the ordinary callback lease, and destroy every child before reclaiming
the state. Each case runs in an exact-named bounded child process so WinRT and
OLE lifetime caches cannot couple cases. The mixed-icon case attaches the
existing populated two-slot test image list to its shared-image-list ListView
and uses only validated indices 0 and 1. Its owner is declared before the
window fixture and released only after confirmed child destruction, including
error and unwind paths. Uncertain native teardown aborts the isolated child
before the image list can be freed while attached. Test-only thread-local seams
refuse a selected cache edit, count publication or authoritative rebuild on
that valid HWND; they exercise authoritative fallback, retained preview failure,
Apply blocking, and recovery without forged handles or process-wide hooks.
The test date seam supplies explicit registered time zones and locale names to
synchronous Win32 formatting without changing system settings. UTF-16 output
buffers remain owned through their native calls, and the production date path
continues to use the current user's time zone and locale.

The ignored icon-delay diagnostic in `windows/list_view.rs` installs a subclass
only on its test-owned HWND. Its boxed context remains on the owning UI thread
through synchronous destruction; `WM_NCDESTROY` removes the exact subclass and
records retirement. A guard handles fallible probe-thread creation and retains
the context on uncertain native cleanup. The independent thread receives only
a copied HWND and performs a bounded `WM_NULL` probe; it finishes before the
owner destroys the window. Callback failures are contained before crossing the
native ABI. This historical test injects a fixed delay into its test-only cache
lookup seam, without installing a provider. Its timings are
test-build diagnostics, separate from production executable measurements.

Button and decorative separator painting uses pure bounded rectangles. Interactive
outlines and decorative hairlines stay one physical pixel; focus/pressed insets
use the live control DPI without changing control layout or command metadata.
Adjacent buttons in a catalog group share one boundary owned by the preceding
button. Separate control/divider brushes are constructed in the existing owned
appearance resource set and remain alive through synchronous drawing; partial
allocation failure drops the candidate set and retains the previous resources.
Button drawing saves the borrowed DC, clips pressed text to its original item
bounds, and restores DC attributes on every return. A failed DC save/clip
request delegates drawing without modifying caller state. Decorative separator
slots are cleared with their owning surface brush before the centered line, avoiding stale pixels across theme changes. These changes do
not retain callback pointers or introduce new state leases or mutation authority.

The dark FileList uses the existing per-control theme association and a bounded
postpaint fill below the last native row. It queries only its validated ListView,
checks the native count against the leased model, and consumes synchronous local
rectangle storage. Failed queries skip custom fill. Pure bounds exclude header,
occupied/selected rows and non-client scrollbar chrome; no native input or
selection rendering is replaced. System/Forced Colors skip this custom path
and restore the default association. Theme failure retains the existing native
fallback, with no process-wide hooks, private API ordinals or new production
subclasses. The native blank-body regression routes real ListView custom-draw
notifications through a test-owned parent subclass. Its boxed UI-thread context
and brush remain live through confirmed parent destruction; failed destruction
retains that bounded context instead of leaving dangling callback refdata.
For a selected Dark FileList row, the native selection band can be light or
dark with or without keyboard focus while the control's fixed Dark text color
is white. The existing synchronous custom-draw callback checks authoritative
ListView selection, then samples two fixed points inside the visible intersection
of the current selected subitem and the callback DC clip, including a partial
vertical dirty region or a persisted first column wider than the viewport.
The ListView supplies the live HDC; only copied `COLORREF` values leave the callback.
Invalid, fully clipped, narrow, or nonuniform samples retain native default drawing.
For a uniform valid sample, true sRGB contrast chooses black or white text;
the control still draws its selection background, icons, focus and input. No
DC, bitmap, or theme handle is acquired or retained by this path. Resolved
Light themes, Forced Colors and unknown high-contrast state keep
native text behavior; System mode follows its cached resolved theme. A
source-bound native raster regression checks a fresh, sentinel-cleared bitmap
with one `WM_PRINT` and no fallback copy across active/inactive focus, row
selection transitions, long ellipsized names, a clipped dirty region, and an
oversized first column. The fixture validates observed text contrast, not a
general Win32 paint-order guarantee; static
checks alone do not establish desktop acceptance.

Appearance group boxes use a local UI-thread `Rc` ownership protocol. The parent
owns each group state, and subclass refdata owns one separate strong share.
Each callback acquires an active strong share before dispatch. Short `RefCell`
borrows copy strong palette/font owners before `BeginPaint` or `WM_GETFONT`;
no interior borrow survives a native call. Those owners retain the GDI resources
through nested style refresh or destruction, rather than copying raw handles.
Child `WM_NCDESTROY` marks its exact state retired once and clears its resource
shares. Paint rechecks that retirement after reentrant dispatch and skips further
drawing with a destroyed child or its paint DC. Each `BeginPaint` is paired
with `EndPaint` using its original HWND and PAINTSTRUCT; a nested destruction
does not establish that the HWND remains valid or that native cleanup succeeds.
No subsequent drawing depends on that cleanup. Parent style updates skip
retired state through their owned share and never dereference an independently
freed child allocation. The teardown attempts to remove the exact subclass
before forwarding final destruction and releases its publication share only
after confirmed removal. If removal is uncertain, at most one inert refdata
share per child is retained; its cleared
palette/font shares cannot retain the dialog's drawing resources. Installation
failure releases the unregistered share, while partial parent creation retains
registered shares until child teardown. The global callback protocol and popup
ownership remain unchanged.

Modal input/details prompts keep one caller-owned `CallbackState<PromptState>`
allocation until all synchronous callbacks return. Each state-reading callback
must acquire its exclusive lease; nested color/draw callbacks use native fallback
while it is busy. Font, layout, and appearance refreshes release that lease before
an immediate palette repaint, focus assignment, clipboard work, or destruction.
`WM_NCDESTROY` clears publication without touching a possibly leased value. The
modal loop checks completion and exact publication before waiting for each
message, so it recognizes destruction that did not set the completion flag. The modal owner destroys
any still-published window before dropping state/fonts on every return path.

Editable prompts seed their controls with the original bounded UTF-16 units,
including unpaired surrogates. Accepting an unchanged value therefore preserves
the exact command input instead of feeding lossy display text back into it.

`normalized_final_leaf` keeps the source handle live for the synchronous
`GetFinalPathNameByHandleW` call, passes either a null zero-length output or the
exact checked writable slice, bounds each allocation by
`MAX_NORMALIZED_FINAL_PATH_UTF16_UNITS`, and retries a changed required size
once. It retains only a final component bounded by
`MAX_WINDOWS_LEAF_NAME_UTF16_UNITS`. Native API failures remain typed planning
blockers.

Process-token queries adopt only the real handle returned by a successful
OpenProcessToken into `OwnedHandle`, exactly once. The process pseudo-handle
stays borrowed. Native queries borrow the owner's raw handle until return;
standard ownership replaces the custom CloseHandle guard without changing the
elevation policy. GDI, library, menu and global-memory resources retain their
resource-specific destructors and must not be adopted as `OwnedHandle`.

Prepared clipboard memory has a non-Copy HGLOBAL owner recording its byte
capacity. UTF-16 population checks that capacity and completes allocation,
locking, copying and unlocking before OpenClipboard or EmptyClipboard. Preparation,
session-opening, emptying and publication failures leave the block locally owned
and its destructor centralizes GlobalFree. Only successful SetClipboardData
relinquishes ownership; a later CloseClipboard failure does not reclaim the
system-owned block. Failure after EmptyClipboard cannot restore the prior
clipboard contents. Native allocation/clipboard calls remain necessary for the
movable-memory transfer contract; exact UTF-16 units, including surrogates, are
preserved independently of display text.

Native rename and single-entry directory query buffers use explicit `repr(C)`
records with complete bounded UTF-16 array fields. Compile-time checks compare
their field offsets and alignment with the pinned SDK records and prove backing
capacity for the exact bytes passed to the OS. Appending storage after an SDK
one-element array would still require raw pointer arithmetic and would not make
an extended slice of that Rust field valid. Rename copies into its real array
after rejecting empty, NUL-containing or over-limit leaves; no-replacement flags
and the retained source/parent handles remain unchanged. Directory output is
initialized on every call, validates returned bytes and complete bounded name
lengths, and rejects a next-entry offset in single-entry mode before slicing.
Unpaired surrogates remain exact UTF-16 units. NtSetInformationFile and
NtQueryDirectoryFile are retained because path-based alternatives do not preserve
identity-bound no-replacement operations and retained-directory enumeration.
Each synchronous call borrows live handles and an aligned, sufficiently large
record only until return; cancellation and aggregate admission budgets still
apply independently of buffer representation.

Rust toolchain or Windows binding upgrades, and every release-candidate review,
must re-evaluate whether safe `Default`, RAII ownership, typed COM wrappers, or
typed native APIs can replace any remaining exception before accepting the
current budget.

Those child-process terminations verify recovery after application-process
loss. They do not establish behavior across an operating-system crash, abrupt
VM or hardware power loss, storage write-cache loss, or power-loss durability
of directory-entry updates. Those cases require separate fault-injection or
manual acceptance evidence bound to the tested source SHA and storage setup.

## VM-Automated release validation

Release validation uses automated source checks, Windows backend tests, and
candidate-bound Windows VM observations under a selected
[`config/vm-automated-v1.json`](config/vm-automated-v1.json) or
[`config/vm-automated-v2.json`](config/vm-automated-v2.json) profile. Local and
hosted validation entrypoints default to v2; historical v1 evidence requires an
explicit v1 selection. The v1
strict contract and its historical failures retain their original meaning. V2
is the separate owned-resources contract described below. Human input
and visual review are not required pass conditions and cannot substitute for
missing automated evidence. This changes the release evidence contract; the
filesystem, identity, no-replacement, journal and recovery invariants above
remain mandatory.

Both profiles are frozen before a campaign. Each declares 22 target verdicts: two
core flows, 15 layout cells, and five recovery targets. The recovery-export and
Intent-only-discard targets share the process-crash execution group, so the
predeclared fixed matrix contains 20 primary execution cells. Ten additional
stability executions each run the core UIA flow under a newly created managed
RDP lease. They are independent executions, not retries, and do not claim a new
Windows logon session for each connection.

The 800 by 600, 100% DPI, 150% text cell predeclares the product's native
menu-only layout. Its main window and list must remain visible and bounded;
all 19 command-rail buttons must exist as hidden candidate-owned controls and
match the enabled states of their exact native menu commands. Actual keyboard
menu navigation must reach every enabled command without executing it, with
unchanged complete fixture and journal state afterward. The other layout cells
retain their visible command-rail and keyboard-focus requirements. Missing
rails never select a fallback during a run.

The complete campaign therefore has 30 predeclared first attempts. The plan is
written before VM access. Missing, failed, unavailable, environment-mismatched,
or incompletely cleaned attempts fail validation, and the controller stops
subsequent VM workloads after the first failure. A diagnostic archive may retain
that partial history, but a later retry cannot replace the failed attempt or
fill its missing slots. Passing requires a new campaign with a new complete
execution history.

### Strict v1 runner environment

Preserving a failed execution and cleaning its owned resources are separate
operations. A collected failed UI or recovery result may authorize owned-root
cleanup only after its complete output inventory has been copied outside the
guest roots and checked against the retained byte counts, hashes and bound
result. The observer must be terminal, its process jobs closed, and any changed
desktop settings verifiably restored. Missing or partial output, uncertain
restoration and unresolved owned lifetimes retain the roots. Cleanup permission
does not change the original result, permit another workload, or establish a
passing campaign. The strict runner-environment predicate below still applies.

Product behavior, owned-resource cleanup and the external runner environment
must remain distinguishable in retained evidence. Unknown ownership, incomplete
observations or uncertain restoration cannot establish successful cleanup.
An observed external process difference is not by itself proof of a product
resource leak, but it still fails the strict environment contract. A separate
owned-cleanup proof cannot replace the original execution or environment
receipt. Cleanup after a strict environment rejection requires externally
preserved, integrity-checked failure evidence before any owned-root removal;
it cannot authorize the next campaign slot or reclassify a prior failure.

The completed bounded RuntimeBroker diagnostic does not justify a new process
allowance. Missing preparation-control coverage, failed diagnostic attempts,
best-effort event delivery and unidentified historical lifetimes remain limits
on its conclusions. No change in those conclusions is inferred from a later
successful owned cleanup.

Post-failure owned-root deletion must stay bound to the original root and base
file identities and their retained security descriptors. Native cleanup reads
ownership and ACLs from the held root handle, enumerates through held directory
handles, and opens only single child components relative to those handles.
The enumerated child identity must match the opened object before disposition.
Raw UTF-16 name units must survive enumeration unchanged. Reparse traversal,
root or child replacement, unknown ownership and incomplete observations refuse
cleanup; pathname checks and sharing flags alone are insufficient. These
cleanup capabilities grant deletion only for the verified disposable run tree;
they neither enable privileges nor authorize terminating external OS processes.

Controller cleanup requires complete process and scheduled-task inventories to
show no runner delta after intervention and after resource removal. One initial
same-user, same-session process delta may be waited for only when it is one of:

- The exact `System32\smartscreen.exe -Embedding` broker.
- The exact DesktopSpotlight server invocation of
  `System32\backgroundTaskHost.exe`, authenticated as the
  `MicrosoftWindows.Client.CBS` package's `Global.DesktopSpotlight` application.

Both classes require valid Microsoft Authenticode signatures, canonical system
paths, frozen process lifetimes and command-line arguments, and a SYSTEM
`System32\svchost.exe` parent hosting the running `DcomLaunch` service. This does
not assert that `DcomLaunch` is the parent's only hosted service. The limit is one
initial process across both classes.

DesktopSpotlight also requires the process's native package full name and
application user model ID from the same held handle as its PID, creation time,
image, token owner and session. The controller captures this identity before
slower owner inventory calls. Observations and capture failures persist across
inventory retries; a process disappearing after an incomplete capture cannot
turn cleanup into a zero-delta success. Native creation times retain all 100 ns
FILETIME ticks; matching the CIM inventory normalizes only its microsecond
precision. Process access permits identity queries and waiting, token access
permits queries, and neither boundary grants termination rights or enables a
privilege.

A bounded, explicitly owned Windows PowerShell registration query completes
before the runner baselines. Its child must exit, close its job and streams, and
leave no owned lifetime. Missing CBS registration disables only the
DesktopSpotlight class. The result crosses remoting as one bounded JSON string,
including JSON null for a missing package, so transport annotations cannot enter
the registration record. Independent verification still rejects unexpected data
fields. Classification rechecks that exact registration through
the current user's native package APIs without starting another process. The
package must match the fixed Microsoft identity, system signature status, and
nondevelopment registration. Its protected SystemApps manifest must independently
bind the package identity, DesktopSpotlight application, background tasks and
app service. The manifest read is bounded and hash-bound; its exact ordinary
path and ancestors must have trusted owners and no effective untrusted rights
that can alter or replace the protected objects. The drive root may permit
creation of unrelated directories. This class requires the Windows directory
to be directly below its drive root, so the fixed path inventory includes every
ancestor. The verifier checks the retained bytes and typed access-control entries
independently.

The controller applies a six-minute monotonic deadline to complete process and
scheduled-task polling. DesktopSpotlight additionally requires a signaled exit,
creation and exit times, and an exit code from its original held handle, followed
by successful handle closure. The exit code records an observation; it does not
establish successful OS work or a cause of exit. Both classes require complete
zero-delta inventories before the deadline and after resource removal. A late
poll fails cleanup. A stalled inventory call may delay controller return, but
cannot produce a passing late result. Any identity mismatch, second process,
task delta, incomplete inventory, or timeout fails cleanup. The controller never
terminates either OS process.

The historical [RuntimeBroker identity diagnostic](docs/history/WINDOWS-ACCEPTANCE.md#retired-runtimebroker-producer)
does not participate in this acceptance predicate. It retained target and parent
handles with `PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE` and token handles
with `TOKEN_QUERY`, without enabling privileges or assigning observed OS
processes to a job. Its owned job contained only the collector and its compiler
children. PID and native creation FILETIME bound a lifetime; start/stop events
and current parent PID lookups were auxiliary observations. Event loss or query
failure remained explicit and cannot justify allowing an additional process.

### Owned-resources v2 runner environment

The owned-resources profile keeps ID `vm-automated-v2-owned-resources` but its
current source blob is revision 3, schema `darkrenamer-vm-automated-profile-v3`,
with revision-3 raw process and cleanup records. The canonical statement uses
`darkrenamer-vm-automated-statement-v3` and binds the exact profile ID, revision,
and SHA-256 source blob. Historical revision-2 receipts retain their original
meaning and can be selected only by their exact archived profile SHA in the
read-only low-level cleanup verifier; they cannot satisfy a current campaign or
publication. V1 keeps its v1 schema and strict predicate. Neither a v1 failed
record nor its separately verified cleanup proof can be promoted into current
acceptance. The 30 first-attempt slots, 22 product targets, five gates,
candidate bytes, source binding and authenticated hosted attestation are unchanged.

V2 retains complete raw OS process and task observations. A new, surviving, or
multiple ambient OS processes do not by themselves fail the v2 environment
predicate when owned lifetimes, jobs, roots and protected resources are fully
accounted for and essential input, focus and settings remain intact. This is
not a claim that a process is harmless because of its name, signature, parent
or absence from an owned Job. Directly launched helpers and observable protected
roots/files must be accounted for; uncertain ownership, missing lifetimes or
incomplete inventories fail closed. Unexpected scheduled-task creation,
deletion or definition changes still fail.

Revision 3 permits exactly one pre-name authenticated AntiMalware-Light Defender
session-helper lifetime when CIM withholds both executable path and command line.
The controller binds the trusted desktop first, holds native child and WinDefend
parent lifetime handles and read-only, share-all relative no-reparse image-path
handles before choosing a run UUID or creating roots. It checks native PID,
creation time, owner SID, session, PPL, current-path Microsoft signatures,
service origin, and each held path node's file ID, owner, and complete DACL.
The only untrusted ACE allowed on that chain is the exact built-in Users allow
mask `0x116` with container-inherit flag `0x2` on `C:\ProgramData` itself. It
does not grant `DELETE`, `DELETE_CHILD`, `WRITE_DAC`, or `WRITE_OWNER`; the
pre-existing nonempty Microsoft child cannot be replaced through that parent
grant. Any additional effective untrusted write ACE, including one on a lower
node, fails. Relative no-reparse opens and fresh path identity checks are
required so that the exception cannot be applied to a substituted descendant.
Every accepted inventory reopens the canonical path relative to the trusted
drive root and compares the full held chain; new opaque lifetimes, altered path
or descriptor, missing handle closure, or incomplete phase checks refuse cleanup.
The verifier independently parses retained binary security descriptors and
binds the raw proof to the indexed bundle, source, profile and VM. Ordinary
processes still require their full CIM execution fields. The exception proves
direct nonownership of that pre-existing protected OS lifetime by the later
medium, non-breakaway candidate. Its CIM command line remains **unknown**; the
current-path signature does not attest loaded image bytes, and transient CLI,
IPC or broker-mediated connections are not completely observed.

Owned process or Job survivors, unresolved owned tasks/files/roots, failed
journal or product checks, input/focus interference, setting restoration
failure, missing or inconsistent evidence and incomplete owned-root cleanup
remain blockers. Failure cleanup preserves the original result and cannot
authorize a later slot. V2 verifies observed file safety, product behavior,
required environment and explicit owned-resource cleanup. It does not
guarantee whole-session OS process stasis, complete causality of ambient OS
activity, all broker-mediated escape paths or remote VM hardware attestation.
The trusted VM producer and private raw-evidence boundary remain in force.

The issue-236 original-root reader is a distinct read-only operation. It pins
the failed source, transport, preservation, indexed output and restoration
records before any current VM collection. Its new nonce and content index do not
reopen the closed original protected anchor or change the original task-map
failure. Current held root identities and descriptors, complete ownership and
task inventories, independent content classification, a pre-delete receipt,
guarded removal and post-proof are separate gates. Until those gates are
accepted, both retained roots and the next execution slot remain blocked.
The current content index is a snapshot; held root handles and child identity
checks alone do not establish exclusion of a new named stream before
disposition. A disposable Windows filesystem fixture tests that sharing
boundary, without authorizing removal. There is no maintained-root deletion
entry point or positive next-slot admission. The fixed GUI Apply launch is
refused at the GUI runner and authenticated controller while these proofs are
missing; collection does not alter the original failed result or task-map
rejection.

The exact-set engine extraction preserves the existing fixture native access,
sharing, identity checks, traversal limits and one-attempt close/rollback/commit
state machine. The public fixture facade retains path/authority policy; the
engine is private and no production authority issuer or retained-root entrypoint
is added. This is a source separation, not a proof that the legacy production
Delete path excludes every disallowed change.

The first `NoNamedStreams` guard required a successful
`GetFileInformationByHandleEx(FileStreamInfo)` BOOL to accept an empty directory
inventory. The source-bound hosted Windows diagnostic at `3afbfadb` retained
its failure: the same held ordinary directory returned BOOL false/Win32 38,
while `NtQueryInformationFile(FileStreamInformation)` returned NT success,
`IO_STATUS_BLOCK.Status` success and zero bytes. The held ordinary file returned
an NT-success 38-byte default-stream frame. This narrower observation explains
the earlier strict-BOOL failure; it does not turn a failed Win32 result into a
successful inventory.

`NoNamedStreams` now queries the held handle directly with
`NtQueryInformationFile(FileStreamInformation)`. It accepts an empty directory
only after NT return status and `IO_STATUS_BLOCK.Status` both report success
and `Information` reports zero bytes. A file still requires a default data
stream. It parses only the returned byte count, checks bounded frame offsets,
alignment, names and the 20,000-entry/1 MiB limits, and retries only documented
buffer-overflow or buffer-too-small results without parsing partial data.
Other statuses, status/length inconsistencies and named streams fail closed.
Query failures retain both status words as eight-digit hexadecimal evidence.
The protocol fixtures cover these cases; the Windows owned-root fixture checks
the actual guard against an independent same-handle NT readback on an empty
directory, ordinary file and named-stream controls. Hosted Windows execution
is a source-bound diagnostic, not selected Windows 11 or full retained-root
qualification. Existing fixture ADS refusals do not provide that qualification.

The opt-in `exact-manifest-txf-acquire-child` diagnostic prepares one fresh
private fixture and publishes its barrier after exact-set acquisition, before
Stage. It requires either child refusal followed by confirmed rollback and an
after-release support write, or pre-disposition manifest rejection followed by
confirmed rollback and independent preservation of the original and new child.
It never calls commit or supplies production authority. Same-handle NT status,
actual stream byte count and FileID bindings complement the independent content
and identity observer; a failed legacy BOOL/EOF read is not stream proof. Unknown
closure blocks further support writes, and child-local hard deadlines attempt a nonzero process exit independently
of the controller; unconfirmed native lifetime or closure remains failure. Raw
fixtures and receipts are retained.

This case remains in `Diagnostics`, excluded from push/PR `Current` tooling.
Portable receipt and lifecycle checks do not establish its Windows native
outcome or pass full Gate 1. If a later reviewed execution is admitted, select
only this test ID through the maintained runner under the applicable source,
resource and capture contract; manual CI `All` also runs unrelated diagnostics
and is not a narrow replacement. Original collection/disposition and consuming
launch allowances remain unchanged.

The optional run-scoped fixture layout admits only the exact profile-Temp
batch/case GUID grammar. A new batch freezes source, VM, SID, parent/batch
FileIDs and the bounded authority bytes/hash; controller and child checks reject
stale or mismatched inputs before case creation, and the candidate revalidates
before Stage/Commit inside the existing abort boundary. The original fixture
factory remains separate and still refuses retained-root paths. This authority
is disposable-fixture authority only.

The fixture control plane assumes the maintained central VM lock and trusted,
source-constrained diagnostic actors. Path/identity prechecks do not establish
atomic namespace exclusion against a hostile process running as the same trusted
user or administrator. Do not cite those checks as the missing retained-target
exclusion proof. The legacy fixture inventory, original targets, ownership
contract and full Gate 1/admission requirements remain unchanged. No source-only
or synthetic binding control establishes selected-Windows execution.

### Owned-resource fixed-performance diagnostic

The explicit `performance-sample-v2-owned-r3-` route applies the reviewed
revision-3 owned-resource environment contract to the unchanged fixed sample.
Legacy performance IDs and omitted-profile invocations retain strict V1;
first-clear observations retain their frozen V1 selector. The new route binds
one native product lifetime through its original held process handle to the
observer, postlaunch target, sole-primary Job, executable, source and profile.
Normal product exit and complete Job closure are required. All raw process and
task rows remain evidence; the inherited V2 claim limits above still apply.

Success requires actual 100% registry/UI text-scale proof before work and after
owned runtime cleanup, plus indexed raw closure of the exact managed-desktop
lease. A host cleanup boolean is insufficient. On preserved failure, the trusted
controller validates the frozen input, result, observations, profile and root
bindings and writes an exclusive `owned-performance-predelete.json` receipt
before invoking the guest finalizer. The guest checks that binding before either
owned-root deletion. Missing or inconsistent restoration evidence leaves both
roots untouched. The independent Python verifier recomputes this frozen proof
and separately checks the existing desktop signal, finalizer, post-inventories
and root absence; its post-delete result cannot replace the pre-delete gate.

These checks cannot convert a failed command into a passing sample or recreate
historical closure. The [development command](DEVELOPMENT.md#owned-resource-fixed-performance-sample)
describes the explicit route and reporting limits. It does not establish a
whole-session V1 environment or permit comparison across different contracts.

### Common evidence and promotion bindings

The independent verifier derives all 22 target verdicts from raw observations;
producer summaries, `passed` flags, and legacy `review_required` values are not
verdict inputs. The five required gate records bind separate properties:

Evidence PNG dimensions are checked against the bound observation immediately
after IHDR parsing and before any IDAT inflation. One verifier reader also
accounts decoded pixels across the complete campaign, with a 144 Mi-pixel total
limit sized for the frozen layout profile and one maximum-size recovery image;
repeated layout captures therefore cannot each consume the full
per-image decoder allowance.

| Gate ID | Bound property |
| --- | --- |
| `locked-host-gate` | Authenticated successful exact-source CI jobs on master |
| `windows-backend-source-bound` | Exact-source native test binaries, their complete actual transcripts, and controller cleanup |
| `candidate-package-and-provenance` | Immutable candidate run, artifact, handoff, executable digest, and original GitHub provenance |
| `profile-raw-evidence-verifier` | Frozen profile plus the complete indexed raw-evidence derivation |
| `immutable-promotion-binding` | Exact candidate, private ingress, hosted validation run and attempt, and pinned master source tuple used by promotion |

The product source, clean harness source, and hosted validator checkout
must be the same commit. Candidate bytes are never rebuilt for the VM campaign
or promotion. An older candidate exercised by a newer harness remains a
development diagnostic and cannot satisfy this release contract.

| Previous requirement | Property checked by VM-Automated v1 | Evidence boundary |
| --- | --- | --- |
| Manual import, preview and Apply | Separate UIA and real keyboard flows; safe default Cancel; complete disk and journal invariance after cancellation; exact source-to-destination disk change | Immutable candidate EXE, actual input/focus records and complete checkpoint inventories |
| DPI, Forced Colors and small work areas | Every fixed display cell; actual HWND DPI, monitor/work-area bounds, exposed control geometry and focus reachability; setting restoration | Requested RDP values alone cannot pass a cell |
| Visual and accessibility inspection | Bounded decoded captures, UIA automation IDs, control types, visible/enabled/focusable states, geometry and defined keyboard navigation | No claim of human visual quality or comprehensive assistive-technology acceptance |
| Cancellation, close and process crash | Genuine partial mutation, complete original/restored file identities and contents, safe recovery default and journal locking | Process loss only; no VM reset, storage fault or power-loss claim |
| Recovery export and candidate discard | Export bytes equal the retained interrupted journal; explicitly injected candidate equals its authentic first Intent frame; explicit discard preserves files | Injected Intent is identified as injected, not a naturally observed crash artifact |
| Physical SSD/HDD benchmark matrix | Optional VM storage diagnostics only | Physical-device performance is outside the release claim |
| IME and Explorer drag-and-drop | Existing source/backend regressions where applicable | Actual IME and Explorer interaction are outside this fixed profile |
| Release packaging and publication | Immutable candidate identity, independently verified raw evidence and exact successful hosted validation attempt | Original candidate bytes plus an attested path-free validation statement |

The required backend regressions include a direct no-replacement primitive with
distinct occupied source and destination files. Both files' contents, sizes,
identities and the complete directory inventory must survive refusal. Planner
collision checks alone do not establish this primitive property. The gate keeps
the source-bound native test executables and complete stdout/stderr transcripts;
test names copied into a summary do not establish execution.

Recovery evidence records full `FILE_ID_INFO` identities: a 64-bit volume serial
and 128-bit file ID. The independent journal parser validates frame integrity,
payloads and state transitions, then binds Intent paths and identities to whole
fixture inventories. A pending Prepared operation may be either before or after
its on-disk rename; the observed state must match exactly one valid partial
prefix. Every protected sentinel remains outside the mutation schedule. A
product-supported final torn frame is retained with its raw length,
valid-prefix length, and tail kind. Only the complete valid prefix participates
in replay. Corrupt complete frames, invalid payloads and invalid transitions
fail validation; no bytes are
silently discarded to manufacture a passing trial.

Raw paths, user/VM identities, file identities, journals, images and logs remain
private external evidence. Frozen observer hashes must match trusted source;
the private archive is owner controlled and is not a remotely attested VM
measurement. The archive index, bounds, hashes and cross-bindings can detect
missing, substituted or inconsistent evidence, but they cannot prove that the
producer or VM administrator reported every observation honestly.

The hosted validation and promotion boundary is described in
[`DISTRIBUTION.md`](DISTRIBUTION.md#immutable-release-promotion). An attestation
binds the checked statement and workflow execution; it does not make a
compromised VM or administrator a trustworthy hardware observer. The
owner-authenticated archive ingress still relies on the raw producer to report
actual execution;
raw consistency checking is not remote VM attestation. The hosted workflow
removes its private scratch and extracted archive before it returns success;
only then is the canonical path-free statement attested. Validation does not
authorize publication: tagging and publishing still require owner authorization.

## Historical Windows acceptance

The former manual desktop, physical-media, durability, observer, and diagnostic
procedures are retained in
[Windows acceptance history](docs/history/WINDOWS-ACCEPTANCE.md). They remain
valid for interpreting their source-bound historical artifacts, including every
failure, `not-run`, and `review_required` result. They do not define the current
release gate and are not evidence that any current VM-Automated campaign passed.

The ListView and read-only dialog edits retain native scroll ranges, content,
selection and accessibility. In Dark, their UI-thread subclasses use
`GetScrollBarInfo` and `GetScrollInfo` to recognize an enabled thumb, preserve
the pointer offset and map movement to the live page-adjusted range. Only
a successful thumb capture replaces the native tracking loop. Drag state
stores copied geometry and an HWND, with no application lease retained
between messages. An owner holding a lease may cancel tracking during
refresh or teardown. Tracking is cleared before releasing capture so nested
callbacks need no access to that lease. The ListView accepts pixel deltas
and the multiline edit accepts line deltas. Release only the owned capture
and clear tracking before reentry on release, cancellation or detachment.
Arrows, track clicks, wheel and keyboard input remain native.

While dragging, paint the track and thumb together in a bar-sized buffer.
Exclude the client from the destination DC and restore its GDI state before
release. Native System and Forced Colors bypass custom tracking and painting.

Command rail hover tracking uses a control-local UI-thread subclass with scalar
reference data and the documented `TrackMouseEvent(TME_LEAVE)` contract. It
retains no application-state or heap pointer across native processing. Native
button input and accessibility continue through `DefSubclassProc` exactly once;
signed client coordinates and a live stack `GetClientRect` query clear hot state
on captured movement outside the control. Leave, capture loss/cancel, hide,
disable, and destruction clear hot state, and `WM_NCDESTROY`
removes the exact subclass before forwarding. Failed tracking/state updates
retain native input processing; partial rail construction destroys its owned
children. This callback justifies the explicit reviewed extern
function inventory entry for `command_rail.rs`; it does not authorize other
unsafe boundaries. Standard prompt custom drawing reads the live native
`BS_DEFPUSHBUTTON` style on the callback's bound BUTTON to retain its default
cue when common-control custom-draw flags omit `CDIS_DEFAULT`.
