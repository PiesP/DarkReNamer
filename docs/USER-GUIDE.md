# User guide

[한국어 사용자 안내](USER-GUIDE.ko.md)

This guide covers the native DarkReNamer interface. Menu examples below use
Korean labels with English explanations; choose the interface language under
[Language](#language). For the
supported operating-system and filesystem boundary, read the
[README](../README.md#supported-environment). The
[safety model](../SAFETY.md) remains authoritative for mutation and recovery.

## Language

Open **View > Language · next startup** (Korean: **보기 > 언어 · 다음 실행부터**)
and choose **System language**, **한국어**, **English**, or **日本語**. A manual
choice takes precedence over Windows. System uses the first supported entry in
Windows UI-language preferences, with English as the fallback. Regional number,
date, sorting and legacy text-decoding settings are not changed.

The status first says the choice is being saved. After the durable save succeeds,
it confirms the next-startup change and the menu check follows the saved value.
A failed save reports that the choice may not survive restart; it keeps the
previous acknowledged choice checked. The application stays open, and its
current language, list, proposed names and recovery state remain intact. Close
normally and reopen when you are ready; no list/session restoration is added.

A separate per-user `ui-language-v1` record in the preferences folder preserves existing column and appearance formats.
When no language record exists, a valid old column or appearance record keeps
Korean; a fresh installation uses System. If old records cannot be read and no
valid record establishes the legacy policy, Korean is temporary and automatic
migration is deferred. Choose a language explicitly or restart to retry.
An unreadable or corrupt language record uses System for display and is not
overwritten during that run. Each settings file retains independent write
authority; a problem in one does not disable saving healthy files.

App-owned menus, controls, accessible names, confirmations and recovery guidance
follow the selected language. Windows-owned common-dialog controls and standard
TaskDialog buttons may use the installed Windows language resources. System I/O
messages, provider text, structured diagnostic kinds/native codes and low-level
handle, security or codec reason payloads retain their technical spelling;
the surrounding app-owned explanation and corrective guidance are translated.
Names, exact UTF-16 paths, import/export bytes, sorting, journal data and Apply
or recovery authority are independent of UI language.

## Add and review entries

Start DarkReNamer normally, without administrator elevation. Use **파일 추가...**
(Add files) to add entries within the supported scope. Choose a name
transformation and review both the proposed name and the Status column before
Apply. The final confirmation defaults to Cancel; approve only after checking
the proposed changes.

Double-click the right edge of a column header to fit the column to its
contents and heading. DarkReNamer remembers the fitted width. The Status
column instead resets to its minimum readable width for this session.

Click the **Current name**, **Current full path**, **File size**, **Modified
time** or **Created time** column header to sort in ascending order. Click
the same header again to reverse the order. **Sort the list...** offers the
same choices. Sorting moves each proposed name with its file. Check the row
order before adding sequence numbers or importing proposed names.

Blue emphasis identifies planned names, amber identifies warnings, and red
identifies blocked names. Status text carries the same meaning without relying
on color. Select one row and open **보기 > 선택 항목 진단...** (View > Selected
item details), or right-click a row (or press `Shift+F10` / Apps key) to
open the row context menu for manual rename, item diagnostics, move up/down,
destination folder unification, and list removal. Name-transformation prompts
also show a live single-row preview for the focused or first selected item
before you confirm. The diagnostic is a synchronized model preview; it does not
check live filesystem occupancy or authorize Apply.

In **Selected item details** and the full change examples, use **Tab** and
**Shift+Tab** to move between the read-only text, **Copy all**, and **Close**.
**Ctrl+End** goes to the end of the text. **Esc** closes the details.

## Save names or paths

**파일 > 내보내기 > 변경 후 이름 목록 저장...** and
**파일 > 내보내기 > 현재 경로 목록 저장...**
write a complete UTF-16LE text file with a BOM.
Choose a new, unused file name in a supported local NTFS folder. Existing files
are never overwritten; if another process creates the selected name before the
save completes, the export fails and that file remains unchanged. New files use
the selected folder's normal inherited permissions. To keep an export private,
choose a private folder.

## Text import, cancellation, and close

Use **파일 > 변경 후 이름 목록 가져오기...** to load proposed names in list
order, or **파일 > 경로 목록에서 추가...** to add entries named in a text
file. Selecting the text file is separate from validating the filesystem scope
of entries that will be renamed. The import picker can select provider or
network locations; the supported rename scope remains local NTFS. Import reads
the selected file on a worker thread, and a provider may leave an I/O request
pending without a fixed completion deadline.

A cancellation request does not mean import has finished. Closing the window or
starting another operation may wait until the import worker finishes. A result
read after cancellation is discarded rather than applied to the list. Do not
move, edit, or delete a journal or lock file to clear a waiting state.

File icons load separately from list text. Names and proposals remain usable
while icons are pending; Apply does not wait for icons. If an icon lookup is
pending when you close the window, the window stays open until that lookup
finishes. There is no fixed close deadline for a blocked provider.
The status message `아이콘 정보 조회를 마치는 중입니다. 완료되면 창이 닫힙니다.`
means that the app is finishing an icon lookup before closing.

## Set or reset a target folder

Use **편집 > 대상 폴더 > 모든 파일의 대상 폴더 지정...** (Edit > Target folder
> Set the target folder for all files) to propose moving regular files to an
existing directory on the same local NTFS volume. This command is unavailable
when any row is a directory. Review the rebuilt path, collision, Status, and
Apply-readiness previews after choosing the folder.

**편집 > 대상 폴더 > 대상 폴더 미리보기 초기화** resets destination parents to the
original parents while keeping proposed names. **편집 > 변경 후 이름 초기화** and
the **이름 초기화** command-rail button reset proposed names while keeping
destination parents. **편집 > 변경안 실행 취소** (`Ctrl+Z`, Undo proposal) and
**편집 > 변경안 다시 실행** (`Ctrl+Y`, Redo proposal) step backward and forward
through bounded in-memory proposal edits (up to 12 steps); structural list
changes (add, remove, clear, move, sort) and completed Apply runs clear that
proposal history. These reset and proposal Undo/Redo commands change in-memory
proposals only; none of them reverses a filesystem operation that has already
completed.

## Apply a proposal

Choose **변경 적용** (Apply) after reviewing every row. DarkReNamer reopens and
revalidates sources, parents, identities, names, destinations, and the selected
scope before it shows the final confirmation. The confirmation separates
rename-only, move-only, and combined changes and states that existing
destinations are not overwritten.

Confirmation examples and selected-row diagnostics show lone UTF-16 surrogates,
literal replacement characters, bidi/control characters, brackets and literal
ellipses as `[U+XXXX]`. For example, a lone `D800` unit appears as `[U+D800]`,
while a filename containing those literal brackets appears as
`[U+005B]U+D800[U+005D]`. This describes the original name; it is not text to
enter as a replacement. Ordinary Korean, Japanese, RTL text and valid surrogate
pairs remain readable. Long fields use an explicit ellipsis without splitting
an escape token. When elision hides a difference, the diagnostic also states
the raw UTF-16 lengths and first differing code unit. **예시 전체 정보 · 복사**
shows up to two frozen examples; exceptionally long escaped paths are explicitly
elided in both the details window and its copy. Name/path exports retain the
original UTF-16 units rather than this diagnostic notation.

Cancelling the confirmation leaves files unchanged. Cancellation after
execution begins is observed only between complete primitive steps and may
start journaled rollback. The progress window reports the outcome that actually
occurred; acknowledging a cancellation request does not promise that rollback
has already completed.

## Appearance

The **보기** (View) menu provides System, Light, and Dark appearance modes.
System is the default and follows the Windows app color setting when it can be
queried. Forced Colors, or an unavailable high-contrast query, takes precedence
over the stored appearance and disables custom colors.

DarkReNamer applies its Light and Dark palettes to the main workbench, command
buttons and Tooltips, list headers and information tips, status surfaces, the
menu, input prompts, the final Apply confirmation and the advanced appearance
window. The confirmation keeps its actions below a scrollable read-only preview.
Show details expands the plan information. Closing the full examples returns
to a fresh confirmation with Cancel focused. Native System and Forced Colors
surfaces, file dialogs and other Windows TaskDialogs use Windows rendering.

App-owned fonts combine the Windows text-size preference with monitor DPI. If
the preference cannot be queried, DarkReNamer keeps the normal system font
size. Windows-owned TaskDialogs retain the operating system's text-sizing
behavior.

The file list, Apply preview and read-only details use Windows scrolling and
accessibility. In Dark, the app tracks thumb drags and paints each scrollbar
using the control's own geometry. The control still scrolls the content and
handles arrows, track clicks, keyboard and wheel input. Native System and
Forced Colors keep Windows rendering. The advanced appearance window
separately requests a dark native theme for its scrolling body and falls back
to system rendering when unavailable. Native focus and selection are retained.

## Advanced appearance settings

Open **View > Appearance settings...** to adjust command density, proposed
name emphasis, group separators, cell tint, and safety guidance in an empty
list. Changes appear immediately as a preview. **Restore defaults** resets the
preview. **Save** applies it and requests storage. **Cancel** or **Esc** restores
the previous appearance. These buttons stay in the footer when the settings
need to scroll.

Appearance settings affect presentation only. They cannot change proposed
names, model revisions, Apply authorization, journal capabilities, mutation or
recovery locks, or recovery data.

Column and appearance preferences are stored under
`%LOCALAPPDATA%\DarkReNamer` by default. After [profile enrollment](../README.md#use-a-separate-recovery-folder)
the preferences folder is `%USERPROFILE%\.DarkReNamer`. The portable executable does not need a
configuration sidecar, but preferences remain associated with the current
Windows user when the executable is moved or replaced. If a setting cannot
be read at startup, the app uses safe defaults and leaves that file untouched
for the session. If saving fails, your changes still apply to the current
window. The status bar reports save failures.

## Recovery after interruption

If the recovery safety check rejects a folder owner or access rule, the
message names the affected folder component. For an excessive grant,
it shows the security identifier (SID) and access mask. This can be a parent
of the journal directory. Ask an administrator to review that entry. Keep
existing journals and locks in place. Do not remove an unfamiliar SID or
redirect the recovery folder to bypass this check. Redact account identifiers
and private paths before sharing diagnostics.

Profile enrollment leaves existing settings and journals in place. Keep both
folders and their original lock and binding files together. A conflict between
the two locations stops startup before cleanup. If the original location has
an unsafe ancestor, existing records there require separate review.

If DarkReNamer finds a retained journal at startup, it can open in recovery
lock before changing any selected file. With one valid active journal, the
recovery window defaults to Cancel and requires an explicit confirmation before
reconciling current identities and attempting reverse-order rollback.

Keep Apply locked and preserve the journal evidence when the application reports
both active and candidate journals, corrupt or torn content, an uncertain
promotion, or another ambiguous state. Do not rename, move, edit, or delete the
journal or lock files to force the workbench to unlock. Report the displayed
diagnostic rather than bypassing the lock.

Diagnostic export copies retained journal evidence to new files without
overwriting an existing destination. Store exported evidence privately: it can
contain local paths and filesystem identity data. Report the failure in this
repository with the displayed stage, structured kind, native code, codec frame,
and observed size. Do not send it to the original DarkNamer maintainers.

For the full journal state machine, cleanup rules, and corrupt-evidence policy,
read [Startup recovery and corrupt evidence](../SAFETY.md#startup-recovery-and-corrupt-evidence).

## Known limitations

- Native System, Forced Colors, file dialogs, and other Windows TaskDialogs
  follow Windows and may not match the app-owned Light or Dark palette.
  See [Appearance](#appearance) for scrollbar behavior in Dark.
- The model preview cannot certify the current filesystem; Apply always performs
  a fresh validation.
- Proposal reset is not filesystem Undo.
- The supported scope excludes cross-volume and directory moves, destination
  creation, replacement, folder merging, non-NTFS filesystems, network or device
  paths, case-sensitive directories, elevated execution, and reparse traversal.
- Automated checks do not establish human visual quality, comprehensive
  accessibility, actual IME or Explorer interaction, or physical-device and
  power-loss behavior.
